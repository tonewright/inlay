// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Inspect triangle primitives, attributes and position morphs in document order.
//!
//! Each primitive has its own vertex indices. Add [Primitive::base] to a local
//! index to address the concatenated mesh positions.

use crate::model::format::{UNSIGNED_BYTE, UNSIGNED_SHORT, UNSIGNED_INT, FLOAT, mode};
use serde_json::Value;

use crate::{Accessor, Chunk, ReadError, Limits, Parsed, model::document::number};

/// A triangle primitive with resolved positions, indices and position morphs.
pub struct Primitive<'a> {
    /// First vertex in the concatenated mesh positions.
    pub base: usize,
    /// Vertex count from the `POSITION` accessor.
    pub count: usize,
    /// Mesh-local `POSITION` values.
    pub position: Accessor<'a>,
    /// Primitive-local indices. Unindexed primitives use vertex order.
    pub indices: Option<Accessor<'a>>,
    /// Number of triangle corners, always a multiple of three.
    pub corners: usize,
    /// Index into the document’s materials array, if present.
    pub material: Option<usize>,
    /// Each morph target that moves `POSITION`.
    pub targets: Vec<Target<'a>>,
    source: &'a Value,
    attributes: &'a Value,
    document: &'a Value,
    bin: Chunk<'a>,
    limits: Limits,
}

/// Position deltas for one morph target.
pub struct Target<'a> {
    /// Index in the original target array.
    pub place: usize,
    /// Optional accessor name.
    pub name: Option<&'a str>,
    /// POSITION deltas.
    pub moved: Accessor<'a>,
}

fn malformed(why: &str) -> ReadError {
    ReadError::Malformed(why.to_string())
}

impl<'a> Primitive<'a> {
    fn of(document: &'a Value, bin: Chunk<'a>, primitive: &'a Value, base: usize, limits: Limits, unordered: bool) -> Result<Primitive<'a>, ReadError> {
        if primitive.get("mode").is_some_and(|v| v != mode::TRIANGLES) {
            return Err(ReadError::Unsupported("expected TRIANGLES primitive mode".into()));
        }
        let attributes = &primitive["attributes"];
        let check = |fields: &Value| {
            let map = fields.as_object().ok_or_else(|| malformed("missing attribute object"))?;
            let n = document["accessors"].as_array().map_or(0, Vec::len);
            if map.is_empty() || map.values().any(|id| id.as_u64().is_none_or(|id| id >= n as u64)) {
                return Err(malformed("invalid attribute reference"));
            }
            Ok(())
        };
        check(attributes)?;
        let accessor = |at: &Value| Accessor::of(document, bin, number(at, "accessor")?).map(|a| a.limited(limits));
        let position = accessor(&attributes["POSITION"])?;
        position.check_position_format()?;
        let count = position.count();
        let empty = unordered && primitive.get("indices").and_then(Value::as_u64).and_then(|i| usize::try_from(i).ok()).is_some_and(|id| {
            let a = &document["accessors"][id];
            a["count"] == 0 && a["type"] == "SCALAR"
                && matches!(a["componentType"].as_u64(), Some(UNSIGNED_BYTE | UNSIGNED_SHORT | UNSIGNED_INT))
        });
        let indices = if empty { None } else { primitive.get("indices").map(accessor).transpose()? };
        if indices.as_ref().is_some_and(|i| !i.integral() || i.normalized() || i.width() != 1) {
            return Err(malformed("expected unsigned integer indices"));
        }
        let corners = if empty { 0 } else { indices.as_ref().map_or(count, Accessor::count) };
        if !corners.is_multiple_of(3) {
            return Err(malformed("triangle corner count must be a multiple of 3"));
        }
        let entries = crate::model::document::array(primitive, "targets")?;
        let mut targets = Vec::with_capacity(entries.len());
        for (k, target) in entries.iter().enumerate() {
            check(target)?;
            if let Some(at) = target.get("POSITION") {
                let moved = Accessor::from_document(document, bin, number(at, "target POSITION")?, unordered)?.limited(limits);
                if moved.count() != count || moved.width() != 3 || moved.component_type() != FLOAT {
                    return Err(malformed("a morph target does not span its primitive"));
                }
                let name = target["POSITION"].as_u64().and_then(|at| document["accessors"][at as usize]["name"].as_str());
                targets.push(Target { place: k, name, moved });
            }
        }
        let material = primitive.get("material").map(|m| number(m, "material")).transpose()?;
        Ok(Primitive { base, count, position, indices, corners, material, targets, source: primitive, attributes, document, bin, limits })
    }

    /// Resolve an optional attribute. Its count must match the vertex count.
    pub fn attribute(&self, name: &str) -> Result<Option<Accessor<'a>>, ReadError> {
        let Some(at) = self.attributes.get(name).and_then(Value::as_u64) else { return Ok(None) };
        let found = Accessor::of(self.document, self.bin, at as usize)?.limited(self.limits);
        match found.count() == self.count {
            true => Ok(Some(found)),
            false => Err(malformed("an attribute does not span its primitive")),
        }
    }

    /// Count consecutive skin pairs. See [crate::influence_set_count] for naming rules.
    pub fn influence_set_count(&self) -> Result<usize, ReadError> {
        crate::model::document::influence_sets_at(self.attributes, || "/attributes".into())
    }

    /// Read up to `most` numbered sets, starting at zero. Stop at the first missing set.
    /// For example, `sets("TEXCOORD_", 2)` reads up to two texture coordinate sets.
    pub fn sets(&self, prefix: &str, most: usize) -> Result<Vec<Accessor<'a>>, ReadError> {
        let mut out = Vec::new();
        use std::fmt::Write;
        let mut key = String::with_capacity(prefix.len() + 4);
        key.push_str(prefix);
        while out.len() < most {
            key.truncate(prefix.len());
            write!(key, "{}", out.len()).unwrap();
            let Some(set) = self.attribute(&key)? else { break };
            out.push(set);
        }
        Ok(out)
    }

    /// Iterate over custom attribute names beginning with `_` and their accessor indices.
    pub fn custom(&self) -> impl Iterator<Item = (&'a str, usize)> + 'a {
        self.attributes.as_object().into_iter().flatten().filter(|(name, _)| name.starts_with('_')).filter_map(|(name, at)| Some((name.as_str(), at.as_u64()? as usize)))
    }

    /// Iterate over all semantics and accessor indices in the base or one morph target.
    pub fn attributes(&self, target: Option<usize>) -> Result<impl Iterator<Item = (&'a str, usize)> + 'a, ReadError> {
        let map = target.map_or(self.attributes, |i| &self.source["targets"][i])
            .as_object().ok_or_else(|| malformed("missing attribute object"))?;
        Ok(map.iter().map(|(name, id)| (name.as_str(), id.as_u64().unwrap() as usize)))
    }

    fn check_counts(&self) -> Result<(),ReadError> {
        // Public counts can change after resolution. Only a legacy empty index
        // stream may suppress all corners on a nonempty primitive.
        let corners = match (self.source.get("indices"),&self.indices) {
            (None,None) => self.position.count(),
            (Some(_),Some(a)) => a.count(),
            (Some(id),None) if self.document["accessors"][number(id,"indices")?]["count"] == 0 => 0,
            _ => return Err(malformed("inconsistent triangle indices")),
        };
        if !corners.is_multiple_of(3) || self.corners != corners || self.count != self.position.count() {
            return Err(malformed("inconsistent triangle counts"));
        }
        Ok(())
    }

    /// Visit complete triangles in winding order, adding `base` to each vertex.
    /// Returns the triangle count. Unindexed primitives use vertex order.
    /// Uses fixed scratch space. Invalid indices, overflow, the validation limit
    /// or a callback error stop traversal. Discard partial results on error.
    ///
    /// ```
    /// # fn collect(p:&inlay::triangles::Primitive<'_>) -> Result<(),inlay::ReadError> {
    /// let mut faces = Vec::new();
    /// p.visit_triangles(0, |face| { faces.push(face); Ok(()) })?;
    /// # Ok(()) }
    /// ```
    pub fn visit_triangles(&self, base:u32, mut visit:impl FnMut([u32;3])->Result<(),ReadError>) -> Result<usize,ReadError> {
        const TRIANGLES_PER_BLOCK:usize = 512;
        self.limits.check_work(self.corners)?;
        self.check_counts()?;
        let overflow = || crate::invalid("/indices","rebased vertex exceeds u32");
        if let Some(a) = &self.indices {
            crate::read::geometry::read_index_blocks::<{3*TRIANGLES_PER_BLOCK}>(a,self.count,"/indices", |ids| {
                for &[x,y,z] in ids.as_chunks::<3>().0 {
                    if x.max(y).max(z) > u32::MAX-base { return Err(overflow()); }
                    visit([base+x,base+y,base+z])?;
                }
                Ok(())
            })?;
        } else if self.corners > 0 {
            let last = u32::try_from(self.corners-1).map_err(|_| overflow())?;
            base.checked_add(last).ok_or_else(overflow)?;
            for i in (0..last).step_by(3) { visit([base+i,base+i+1,base+i+2])?; }
        }
        Ok(self.corners/3)
    }

    /// Each corner's vertex in winding order, including implicit unindexed triangles.
    pub fn corner_vertices(&self) -> Result<Vec<u32>, ReadError> {
        self.check_counts()?;
        let mut out = Vec::new();
        if let Some(a) = &self.indices {
            crate::read::geometry::indices(a, self.count, "/indices", Some(&mut out))?;
        } else {
            crate::budget(self.corners, 4, self.position.decode_limit())?;
            out.extend(0..u32::try_from(self.corners).map_err(|_| malformed("too many vertices"))?);
        }
        Ok(out)
    }
}

/// Every primitive of `mesh`, each checked, in order.
pub fn primitives<'a>(document: &'a Value, bin: impl Into<Chunk<'a>>, mesh: &'a Value) -> Result<Vec<Primitive<'a>>, ReadError> {
    resolve(document, bin.into(), mesh, Limits::default(), false)
}

/// Read legacy triangle meshes whose sparse POSITION morphs have unordered IDs.
/// Also accepts an explicitly empty index stream as zero corners.
/// Duplicate and out-of-range morph IDs still fail. Sparse callbacks retain stored order.
/// Use [primitives] for standard glTF input.
pub fn legacy_primitives<'a>(document: &'a Value, bin: impl Into<Chunk<'a>>, mesh: &'a Value) -> Result<Vec<Primitive<'a>>, ReadError> {
    resolve(document, bin.into(), mesh, Limits::default(), true)
}

impl Parsed<'_> {
    /// Resolve a mesh's triangle primitives in file order using this reader's allocation limits.
    pub fn triangles(&self, mesh: usize) -> Result<Vec<Primitive<'_>>, ReadError> {
        resolve(self.document(), self.bin(), &self.document()["meshes"][mesh], self.limits(), false)
    }
}

fn resolve<'a>(document: &'a Value, bin: Chunk<'a>, mesh: &'a Value, limits: Limits, unordered: bool) -> Result<Vec<Primitive<'a>>, ReadError> {
    let entries = crate::model::document::array(mesh, "primitives")?;
    if entries.is_empty() { return Err(malformed("missing mesh primitives")); }
    let mut base = 0;
    let mut out = Vec::with_capacity(entries.len());
    for primitive in entries {
        let found = Primitive::of(document, bin, primitive, base, limits, unordered)?;
        base = base.checked_add(found.count).ok_or_else(|| malformed("vertex count overflow"))?;
        out.push(found);
    }
    Ok(out)
}
