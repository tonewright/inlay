// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Read mesh attributes, triangle indices and skin influences.

use crate::format::{UNSIGNED_BYTE, UNSIGNED_SHORT, FLOAT, F32_MAT4_BYTES, JOINTS_U16_BYTES, WEIGHTS_BYTES, mode};
use crate::{Accessor, Parsed, ReadError, DEFAULT_DECODE_BYTES, budget, invalid};
use crate::accessor::number;

type Result<T> = std::result::Result<T, ReadError>;

pub(crate) const XYZ_BLOCK_ROWS: usize = 512;
pub(crate) const PAIR_BLOCK_ROWS: usize = 256;

/// One four-lane JOINTS_n and WEIGHTS_n pair. Each joint indexes the selected skin's palette.
#[derive(Debug, PartialEq)]
pub struct InfluenceSet {
    /// Ordered joint palette indices, including lanes with zero weight.
    pub joints: Vec<[u16; 4]>,
    /// Floating point weights. Normalized integer components are decoded without reordering.
    pub weights: Vec<[f32; 4]>,
}

pub(crate) fn check_joints(j: &Accessor<'_>, w: &Accessor<'_>, count: usize) -> bool {
    j.width() == 4 && w.width() == 4 && j.count() == count && w.count() == count
        && matches!(j.component_type(), UNSIGNED_BYTE | UNSIGNED_SHORT) && !j.normalized()
        && (w.component_type() == FLOAT || (matches!(w.component_type(), UNSIGNED_BYTE | UNSIGNED_SHORT) && w.normalized()))
}

pub(crate) fn indices(a: &Accessor<'_>, vertices: usize, path: &str, mut output: Option<&mut Vec<u32>>) -> Result<()> {
    if a.width() != 1 || !a.integral() || a.normalized() {
        return Err(invalid(path, "invalid index format"));
    }
    budget(a.count(), 4, if output.is_some() { a.limit } else { DEFAULT_DECODE_BYTES })?;
    if let Some(out) = &mut output { out.reserve_exact(a.count()); }
    index_blocks(a, vertices, path, |block| {
        if let Some(out) = &mut output { out.extend_from_slice(block); }
        Ok(())
    })
}

pub(crate) fn index_blocks(a: &Accessor<'_>, vertices: usize, path:&str, mut visit:impl FnMut(&[u32])->Result<()>) -> Result<()> {
    if a.width()!=1 || !a.integral() || a.normalized() { return Err(invalid(path,"invalid index format")); }
    // glTF reserves the largest index of each component type for primitive restart.
    let restart = match a.component_type() {
        UNSIGNED_BYTE => u8::MAX as u32,
        UNSIGNED_SHORT => u16::MAX as u32,
        _ => u32::MAX,
    };
    let limit = vertices.min(restart as usize) as u32;
    let mut ids = [0; 1024];
    for start in (0..a.count()).step_by(ids.len()) {
        let end = start.saturating_add(ids.len()).min(a.count());
        let block = &mut ids[..end - start];
        a.index_range(start..end, block)?;
        // Reduce the common valid case without branching per corner. Locate errors only on failure.
        if block.iter().fold(0, |bad, &id| bad | u32::from(id >= limit)) != 0
            && let Some(i) = block.iter().position(|&id| id >= limit) {
            return Err(invalid(path, format!("invalid vertex index at corner {}", start + i)));
        }
        visit(block)?;
    }
    Ok(())
}

pub(crate) fn influences(j: &Accessor<'_>, w: &Accessor<'_>, n: usize, palette: usize,
    path: &str, mut output: Option<&mut InfluenceSet>) -> Result<()> {
    if !check_joints(j, w, n) { return Err(invalid(path, "invalid joint or weight layout")); }
    budget(n, JOINTS_U16_BYTES + WEIGHTS_BYTES, if output.is_some() { j.limit } else { DEFAULT_DECODE_BYTES })?;
    if let Some(out) = &mut output {
        out.joints.reserve_exact(n);
        out.weights.reserve_exact(n);
    }
    influence_blocks(j,w,n,palette,path, |_,ids,weights| {
        if let Some(out) = &mut output {
            out.joints.extend(ids.iter().map(|v| v.map(|j| j as u16)));
            out.weights.extend_from_slice(weights);
        }
        Ok(())
    })
}

pub(crate) fn influence_blocks(j:&Accessor<'_>, w:&Accessor<'_>, n:usize, palette:usize, path:&str,
    mut visit:impl FnMut(usize,&[[u32;4]],&[[f32;4]])->Result<()>) -> Result<()> {
    let mut ids = [[0; 4]; PAIR_BLOCK_ROWS];
    let mut weights = [[0.; 4]; PAIR_BLOCK_ROWS];
    for start in (0..n).step_by(ids.len()) {
        let end = start.saturating_add(ids.len()).min(n);
        let ids = &mut ids[..end - start];
        let weights = &mut weights[..end - start];
        j.integers(start..end, ids)?;
        w.floats(start..end, weights)?;
        if let Some(i) = ids.iter().position(|v| v.iter().any(|&id| id as usize >= palette)) {
            return Err(invalid(path, format!("invalid joint at vertex {}", start + i)));
        }
        if let Some(i) = weights.iter().position(|row| row.iter().any(|v| !(0.0..=1.0).contains(v))) {
            return Err(invalid(path, format!("invalid weights at vertex {}", start + i)));
        }
        visit(start,ids,weights)?;
    }
    Ok(())
}

pub(crate) fn check_bind(a: &Accessor<'_>, n: usize, skin: usize) -> Result<()> {
    if !a.covers_joints(n) {
        return Err(invalid(format!("/skins/{skin}/inverseBindMatrices"), "invalid bind matrices"));
    }
    Ok(())
}

impl Parsed<'_> {
    /// Resolve a unique mesh name. Missing, empty and ambiguous names are errors.
    pub fn mesh_index(&self, name: &str) -> Result<usize> {
        let mut matches = self.document["meshes"].as_array().into_iter().flatten().enumerate()
            .filter(|(_, m)| m["name"].as_str() == Some(name));
        let (i, _) = matches.next().ok_or_else(|| invalid("/meshes", format!("missing piece {name:?}")))?;
        if name.trim().is_empty() || matches.next().is_some() {
            return Err(invalid("/meshes", format!("ambiguous piece {name:?}")));
        }
        Ok(i)
    }

    /// Node indices instancing a mesh. The caller chooses whether to allow multiple instances.
    pub fn instances(&self, mesh: usize) -> impl Iterator<Item = usize> + '_ {
        self.document["nodes"].as_array().into_iter().flatten().enumerate()
            .filter_map(move |(i, n)| (n["mesh"].as_u64() == Some(mesh as u64)).then_some(i))
    }

    /// Read unsigned indices for an indexed TRIANGLES primitive. Reject incomplete or out-of-range triangles.
    pub fn triangle_indices(&self, mesh: usize, primitive: usize) -> Result<Vec<u32>> {
        let p = &self.document["meshes"][mesh]["primitives"][primitive];
        let path = format!("/meshes/{mesh}/primitives/{primitive}");
        if p.get("mode").is_some_and(|v| v != mode::TRIANGLES) {
            return Err(invalid(path, "expected TRIANGLES mode"));
        }
        let a = self.accessor(number(&p["indices"], "primitive indices")?)?;
        if !a.count().is_multiple_of(3) { return Err(invalid(path, "invalid triangle count")); }
        let n = self.attribute(mesh, primitive, "POSITION")?.count();
        let mut out = Vec::new();
        indices(&a, n, &format!("{path}/indices"), Some(&mut out))?;
        Ok(out)
    }

    /// Decode a paired skin attribute set. Check the joint range against the caller's palette length.
    /// Callers choose the weight-sum tolerance and how to combine multiple sets.
    pub fn influence_set(&self, mesh: usize, primitive: usize, set: usize, palette_len: usize) -> Result<InfluenceSet> {
        let j = self.attribute(mesh, primitive, &format!("JOINTS_{set}"))?;
        let w = self.attribute(mesh, primitive, &format!("WEIGHTS_{set}"))?;
        let n = self.attribute(mesh, primitive, "POSITION")?.count();
        let path = format!("/meshes/{mesh}/primitives/{primitive}/attributes");
        let mut out = InfluenceSet { joints: Vec::new(), weights: Vec::new() };
        influences(&j, &w, n, palette_len, &path, Some(&mut out))?;
        Ok(out)
    }

    /// Visit checked index blocks in file order. A block can split a triangle.
    /// Returns the corner count. Discard partial results if a later block fails.
    pub fn visit_indices(&self, mesh:usize, primitive:usize, visit:impl FnMut(&[u32])->Result<()>) -> Result<usize> {
        let p = &self.document["meshes"][mesh]["primitives"][primitive];
        let path = format!("/meshes/{mesh}/primitives/{primitive}/indices");
        let a = self.accessor(number(&p["indices"], "primitive indices")?)?;
        if p.get("mode").is_some_and(|v| v != mode::TRIANGLES) || !a.count().is_multiple_of(3) {
            return Err(invalid(path,"expected complete triangles"));
        }
        self.check_work(a.count())?;
        index_blocks(&a,self.attribute(mesh,primitive,"POSITION")?.count(),&path,visit)?;
        Ok(a.count())
    }

    /// Check indexed triangles without collecting the corners. Return the number of triangles.
    pub fn check_triangles(&self, mesh:usize, primitive:usize) -> Result<usize> {
        self.visit_indices(mesh,primitive, |_| Ok(())).map(|n| n/3)
    }

    fn check_work(&self, n:usize) -> Result<()> {
        let limit=self.limits.validation_elements;
        if n>limit {return Err(ReadError::ValidationLimit {limit});}
        Ok(())
    }

    /// Visit checked four-lane sets with the first vertex number of each block.
    /// Joint slots are decoded as unsigned integers. Discard partial results on error.
    pub fn visit_influences(&self, mesh:usize, primitive:usize, set:usize, palette:usize,
        visit:impl FnMut(usize,&[[u32;4]],&[[f32;4]])->Result<()>) -> Result<()> {
        let j=self.attribute(mesh,primitive,&format!("JOINTS_{set}"))?;
        let w=self.attribute(mesh,primitive,&format!("WEIGHTS_{set}"))?;
        let n=self.attribute(mesh,primitive,"POSITION")?.count();
        let path=format!("/meshes/{mesh}/primitives/{primitive}/attributes");
        if !check_joints(&j,&w,n) {return Err(invalid(path,"invalid joint or weight layout"));}
        self.check_work(n)?;
        influence_blocks(&j,&w,n,palette,&path,visit)
    }

    /// Visit finite POSITION rows with their starting vertex. Discard partial results on error.
    pub fn visit_positions(&self, mesh:usize, primitive:usize,
        visit:impl FnMut(usize,&[[f32;3]])->Result<()>) -> Result<usize> {
        let a=self.attribute(mesh,primitive,"POSITION")?;
        if a.component_type()!=FLOAT || a.width()!=3 {return Err(invalid("/POSITION","expected float VEC3"));}
        self.check_work(a.count())?;
        a.position_blocks(visit)
    }

    /// Column-major inverse bind matrices, one per joint. None means implicit identities.
    pub fn inverse_bind_matrices(&self, skin: usize) -> Result<Option<Vec<[f32; 16]>>> {
        let value = &self.document["skins"][skin];
        let n = value["joints"].as_array().filter(|v| !v.is_empty()).ok_or_else(||
            invalid(format!("/skins/{skin}/joints"), "missing joints"))?.len();
        let Some(id) = value.get("inverseBindMatrices") else { return Ok(None) };
        let a = self.accessor(number(id, "inverseBindMatrices")?)?;
        a.bind_matrices(n).map(Some)
    }

    /// The optional targetNames array, checked against every primitive's target count.
    pub fn target_names(&self, mesh: usize) -> Result<Option<Vec<&str>>> {
        let m = &self.document["meshes"][mesh];
        let primitives = m["primitives"].as_array().filter(|p| !p.is_empty())
            .ok_or_else(|| invalid(format!("/meshes/{mesh}"), "missing primitives"))?;
        let Some(names) = m["extras"].get("targetNames") else { return Ok(None) };
        let bad = || invalid(format!("/meshes/{mesh}/extras/targetNames"), "invalid target names or count");
        let names = names.as_array().ok_or_else(bad)?;
        for p in primitives {
            let n = p.get("targets").map(|v| v.as_array().map(Vec::len).ok_or_else(bad)).transpose()?.unwrap_or(0);
            if n != names.len() { return Err(bad()); }
        }
        names.iter().map(|v| v.as_str().ok_or_else(bad)).collect::<Result<_>>().map(Some)
    }

    /// Resolve position deltas without expanding sparse data. The caller chooses the primitive and target index.
    ///
    /// ```
    /// # use inlay::{Parsed, ReadError};
    /// fn moved(file: &Parsed<'_>) -> Result<Option<Vec<u32>>, ReadError> {
    ///     let deltas = file.morph_positions(0, 0, 0)?;
    ///     Ok(deltas.moved(|id, xyz| (xyz != [0.; 3]).then_some(id)))
    /// }
    /// ```
    pub fn morph_positions(&self, mesh: usize, primitive: usize, target: usize) -> Result<Accessor<'_>> {
        let attr = &self.document["meshes"][mesh]["primitives"][primitive]["targets"][target]["POSITION"];
        let a = self.accessor(number(attr, "target POSITION")?)?;
        if a.count() != self.attribute(mesh, primitive, "POSITION")?.count() || a.component_type() != FLOAT || a.width() != 3 {
            return Err(invalid(format!("/meshes/{mesh}/primitives/{primitive}/targets/{target}"), "invalid morph data"));
        }
        a.check_finite()?;
        Ok(a)
    }
}

impl Accessor<'_> {
    fn covers_joints(&self, n:usize) -> bool {
        self.component_type()==FLOAT && self.width()==16 && self.count()>=n
    }

    /// Decode the first matrix per joint. Rejects short, nonfinite or non-float MAT4 streams.
    pub fn bind_matrices(&self, joints:usize) -> Result<Vec<[f32;16]>> {
        if !self.covers_joints(joints) {
            return Err(invalid("/inverseBindMatrices","invalid bind matrices"));
        }
        budget(joints,F32_MAT4_BYTES,self.limit)?;
        let mut values=vec![[0.;16];joints];
        self.floats(0..joints,&mut values)?;
        if !values.as_flattened().iter().all(|v|v.is_finite()) {return Err(invalid("/inverseBindMatrices","nonfinite matrix"));}
        Ok(values)
    }

    pub(crate) fn position_blocks(&self,mut visit:impl FnMut(usize,&[[f32;3]])->Result<()>) -> Result<usize> {
        let a=self;
        let mut rows=[[0.;3]; XYZ_BLOCK_ROWS];
        for start in (0..a.count()).step_by(rows.len()) {
            let end=start.saturating_add(rows.len()).min(a.count());
            let part=&mut rows[..end-start];
            a.floats(start..end,part)?;
            if !part.as_flattened().iter().all(|v|v.is_finite()) {return Err(invalid("/POSITION","nonfinite position"));}
            visit(start,part)?;
        }
        Ok(a.count())
    }

}
