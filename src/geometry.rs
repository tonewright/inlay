// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Typed geometry access without any scene naming or fitting policy.

use crate::{Accessor, Parsed, ReadError, DEFAULT_DECODE_BYTES, budget, invalid};
use crate::accessor::number;

type Result<T> = std::result::Result<T, ReadError>;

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
        && matches!(j.component_type(), 5121|5123) && !j.normalized()
        && (w.component_type() == 5126 || (matches!(w.component_type(), 5121|5123) && w.normalized()))
}

pub(crate) fn indices(a: &Accessor<'_>, vertices: usize, path: &str, mut output: Option<&mut Vec<u32>>) -> Result<()> {
    if a.width() != 1 || !a.integral() || a.normalized() {
        return Err(invalid(path, "invalid index format"));
    }
    budget(a.count(), 4, if output.is_some() { a.limit } else { DEFAULT_DECODE_BYTES })?;
    if let Some(out) = &mut output { out.reserve_exact(a.count()); }
    let restart = match a.component_type() { 5121 => 255, 5123 => 65535, _ => u32::MAX };
    let mut ids = [0; 1024];
    for start in (0..a.count()).step_by(ids.len()) {
        let end = (start + ids.len()).min(a.count());
        let block = &mut ids[..end - start];
        a.index_range(start..end, block)?;
        if let Some(i) = block.iter().position(|&id| id as usize >= vertices || id == restart) {
            return Err(invalid(path, format!("invalid vertex index at corner {}", start + i)));
        }
        if let Some(out) = &mut output { out.extend_from_slice(block); }
    }
    Ok(())
}

pub(crate) fn influences(j: &Accessor<'_>, w: &Accessor<'_>, n: usize, palette: usize,
    path: &str, mut output: Option<&mut InfluenceSet>) -> Result<()> {
    if !check_joints(j, w, n) { return Err(invalid(path, "invalid joint or weight layout")); }
    budget(n, 24, if output.is_some() { j.limit } else { DEFAULT_DECODE_BYTES })?;
    if let Some(out) = &mut output {
        out.joints.reserve_exact(n);
        out.weights.reserve_exact(n);
    }
    let mut ids = [[0; 4]; 256];
    let mut weights = [[0.; 4]; 256];
    for start in (0..n).step_by(ids.len()) {
        let end = (start + ids.len()).min(n);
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
        if let Some(out) = &mut output {
            out.joints.extend(ids.iter().map(|v| v.map(|j| j as u16)));
            out.weights.extend_from_slice(weights);
        }
    }
    Ok(())
}

pub(crate) fn check_bind(a: &Accessor<'_>, n: usize, skin: usize) -> Result<()> {
    if a.component_type() != 5126 || a.width() != 16 || a.count() < n {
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
        if p.get("mode").is_some_and(|v| v != 4) {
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

    /// Column-major inverse bind matrices, one per joint. None means implicit identities.
    pub fn inverse_bind_matrices(&self, skin: usize) -> Result<Option<Vec<[f32; 16]>>> {
        let value = &self.document["skins"][skin];
        let n = value["joints"].as_array().filter(|v| !v.is_empty()).ok_or_else(||
            invalid(format!("/skins/{skin}/joints"), "missing joints"))?.len();
        let Some(id) = value.get("inverseBindMatrices") else { return Ok(None) };
        let a = self.accessor(number(id, "inverseBindMatrices")?)?;
        check_bind(&a, n, skin)?;
        budget(n, 64, self.limits.decoded_bytes)?;
        let mut values = vec![[0.; 16]; n];
        a.floats(0..n, &mut values)?;
        if !values.iter().flatten().all(|v| v.is_finite()) { return Err(invalid("/skins", "nonfinite inverse bind matrices")); }
        Ok(Some(values))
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
        if a.count() != self.attribute(mesh, primitive, "POSITION")?.count() || a.component_type() != 5126 || a.width() != 3 {
            return Err(invalid(format!("/meshes/{mesh}/primitives/{primitive}/targets/{target}"), "invalid morph data"));
        }
        a.check_finite()?;
        Ok(a)
    }
}
