// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! A mesh's primitives as every reader joins them into one object: each of triangles, its vertices numbered on from
//! the primitive before, every attribute and morph target it names spanning its vertices, its corners whole triangles
//! of unsigned integers.

use serde_json::Value;

use crate::{Accessor, Chunk, ReadError, Limits, Parsed, accessor::number};

/// One primitive of a mesh, its accessors checked against its vertices.
pub struct Primitive<'a> {
    /// Where its vertices start among the mesh's, the primitives before it laid end to end.
    pub base: usize,
    /// How many vertices it holds: its `POSITION`'s count.
    pub count: usize,
    /// POSITION accessor in file space.
    pub position: Accessor<'a>,
    /// Its corners' vertices; none where every vertex is a corner in order.
    pub indices: Option<Accessor<'a>>,
    /// How many corners it holds, whole triangles.
    pub corners: usize,
    /// The material it names, by its index in the file.
    pub material: Option<usize>,
    /// Each morph target that moves `POSITION`.
    pub targets: Vec<Target<'a>>,
    source: &'a Value,
    attributes: &'a Value,
    document: &'a Value,
    bin: Chunk<'a>,
    limits: Limits,
}

/// A morph target of a primitive: its place among the primitive's targets, the name its accessor has, and where it moves
/// each vertex to from its `POSITION`.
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
        if primitive.get("mode").is_some_and(|v| v != 4) {
            return Err(ReadError::Unsupported("a primitive that is not triangles".into()));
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
        if position.width() != 3 || position.component_type() != 5126 { return Err(malformed("expected float POSITION VEC3")); }
        let count = position.count();
        let empty = unordered && primitive.get("indices").and_then(Value::as_u64).is_some_and(|id| {
            let a = &document["accessors"][id as usize];
            a["count"] == 0 && a["type"] == "SCALAR" && matches!(a["componentType"].as_u64(), Some(5121|5123|5125))
        });
        let indices = if empty { None } else { primitive.get("indices").map(accessor).transpose()? };
        if indices.as_ref().is_some_and(|i| !i.integral() || i.normalized() || i.width() != 1) {
            return Err(malformed("indices that are not unsigned integers"));
        }
        let corners = if empty { 0 } else { indices.as_ref().map_or(count, Accessor::count) };
        if !corners.is_multiple_of(3) {
            return Err(malformed("indices that are not whole triangles"));
        }
        let entries = crate::scene::array(primitive, "targets")?;
        let mut targets = Vec::with_capacity(entries.len());
        for (k, target) in entries.iter().enumerate() {
            check(target)?;
            if let Some(at) = target.get("POSITION") {
                let moved = Accessor::from_document(document, bin, number(at, "target POSITION")?, unordered)?.limited(limits);
                if moved.count() != count || moved.width() != 3 || moved.component_type() != 5126 {
                    return Err(malformed("a morph target does not span its primitive"));
                }
                let name = target["POSITION"].as_u64().and_then(|at| document["accessors"][at as usize]["name"].as_str());
                targets.push(Target { place: k, name, moved });
            }
        }
        let material = primitive.get("material").map(|m| number(m, "material")).transpose()?;
        Ok(Primitive { base, count, position, indices, corners, material, targets, source: primitive, attributes, document, bin, limits })
    }

    /// The attribute `name`, where the primitive has it; one that does not span its vertices is malformed.
    pub fn attribute(&self, name: &str) -> Result<Option<Accessor<'a>>, ReadError> {
        let Some(at) = self.attributes.get(name).and_then(Value::as_u64) else { return Ok(None) };
        let found = Accessor::of(self.document, self.bin, at as usize)?.limited(self.limits);
        match found.count() == self.count {
            true => Ok(Some(found)),
            false => Err(malformed("an attribute does not span its primitive")),
        }
    }

    /// The numbered attributes `<prefix>0`, `<prefix>1`, and on while the next is there, `most` at most.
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

    /// The names of the attributes glTF has no word for, those starting `_`, with each one's accessor in
    /// the file.
    pub fn custom(&self) -> impl Iterator<Item = (&'a str, usize)> + 'a {
        self.attributes.as_object().into_iter().flatten().filter(|(name, _)| name.starts_with('_')).filter_map(|(name, at)| Some((name.as_str(), at.as_u64()? as usize)))
    }

    /// Iterate over all semantics and accessor indices in the base or one morph target.
    pub fn attributes(&self, target: Option<usize>) -> Result<impl Iterator<Item = (&'a str, usize)> + 'a, ReadError> {
        let map = target.map_or(self.attributes, |i| &self.source["targets"][i])
            .as_object().ok_or_else(|| malformed("missing attribute object"))?;
        Ok(map.iter().map(|(name, id)| (name.as_str(), id.as_u64().unwrap() as usize)))
    }

    /// Each corner's vertex in winding order, including implicit unindexed triangles.
    pub fn corner_vertices(&self) -> Result<Vec<u32>, ReadError> {
        let mut out = Vec::new();
        if let Some(a) = &self.indices {
            crate::geometry::indices(a, self.count, "indices", Some(&mut out))?;
        } else {
            crate::budget(self.corners, 4, self.position.limit)?;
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
        resolve(self.document(), self.bin(), &self.document()["meshes"][mesh], self.limits, false)
    }
}

fn resolve<'a>(document: &'a Value, bin: Chunk<'a>, mesh: &'a Value, limits: Limits, unordered: bool) -> Result<Vec<Primitive<'a>>, ReadError> {
    let entries = crate::scene::array(mesh, "primitives")?;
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
