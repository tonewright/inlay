// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Append sparse position targets without changing existing accessor numbers.

use crate::format::FLOAT;
use std::collections::HashSet;
use serde_json::json;
use crate::{Parsed, Bin, ReadError, invalid};

/// Index storage for a new morph. Existing accessors are never re-encoded.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum MorphIndices {
    /// Preserve the original encoder and stable output hashes.
    #[default]
    U32,
    /// Use one, two or four bytes per stored index.
    Compact,
}

impl MorphIndices {
    pub(crate) fn width(self, last: u32) -> u64 {
        match self {
            Self::Compact if last <= u8::MAX as u32 => 1,
            Self::Compact if last <= u16::MAX as u32 => 2,
            _ => 4,
        }
    }
}

impl Parsed<'_> {
    /// Append a named position morph to a single-primitive mesh and return its number of moved vertices.
    ///
    /// Supply one finite mesh-local delta per vertex and a signed default weight. Zero displacements are
    /// omitted. An entirely zero input returns zero without changing the model. Existing targets must
    /// have names, and the new name must be unique within the mesh. This operation refuses animation
    /// tracks, per-node weight overrides and unsupported extensions that would need remapping.
    pub fn append_position_morph(&mut self, mesh: usize, name: &str, weight: f32, deltas: &[[f32; 3]]) -> Result<usize, ReadError> {
        self.append_position_rows(mesh, name, weight, deltas.iter().copied())
    }

    /// Stream one displacement per vertex. Only nonzero rows are staged. Bounds include
    /// signed zeros in their original order so the default dense encoding stays byte-identical.
    pub fn append_position_rows(&mut self, mesh: usize, name: &str, weight: f32,
        deltas: impl ExactSizeIterator<Item = [f32; 3]>) -> Result<usize, ReadError> {
        let (count, mut names) = self.morph_shape(mesh)?;
        let mut batch = Batch { targets: names.len(), start: self.bin().len(), ..Batch::default() };
        check_name(&mut names, name, weight)?;
        batch.rows(count, name, weight, deltas)?;
        let moved = batch.counts[0];
        self.commit_morphs(mesh, batch)?;
        Ok(moved)
    }

    /// Append several named targets in order, scanning existing storage once.
    /// Each tuple supplies a name, weight and one displacement per vertex.
    /// Return the number of moved vertices per input. Skip empty targets.
    /// The restrictions of [Self::append_position_rows] apply to the entire batch.
    /// Any error leaves JSON and BIN unchanged.
    ///
    /// ```
    /// # fn add(file: &mut inlay::Parsed<'_>) -> Result<(), inlay::ReadError> {
    /// let rows = [[0.; 3], [0., 0.1, 0.], [0.; 3]];
    /// file.append_position_batch(0, [("lift", 0., rows.into_iter())])?;
    /// # Ok(()) }
    /// ```
    pub fn append_position_batch<'n, I: ExactSizeIterator<Item = [f32; 3]>>(&mut self, mesh: usize,
        inputs: impl IntoIterator<Item = (&'n str, f32, I)>) -> Result<Vec<usize>, ReadError> {
        let (count, mut names) = self.morph_shape(mesh)?;
        let mut batch = Batch { targets: names.len(), start: self.bin().len(), ..Batch::default() };
        for (name, weight, rows) in inputs {
            check_name(&mut names, name, weight)?;
            batch.rows(count, name, weight, rows)?;
        }
        self.commit_morphs(mesh, batch)
    }

    /// Append ordered, unique, nonzero vertex deltas without a dense temporary.
    /// Omitted rows are zero. An empty set leaves the document unchanged.
    /// The same edit restrictions as [Self::append_position_morph] apply.
    pub fn append_sparse_morph(&mut self, mesh:usize, name:&str, weight:f32,
        moved:&[(u32,[f32;3])], encoding:MorphIndices) -> Result<usize,ReadError> {
        self.append_sparse_morphs(mesh, [(name, weight, moved)], encoding)?;
        Ok(moved.len())
    }

    /// Append sparse targets atomically. Each tuple contains a name, default weight
    /// and sorted nonzero deltas. Return one moved count per input, skipping empty
    /// targets in the document. Errors from [Self::append_sparse_morph] apply.
    ///
    /// ```
    /// # fn add(file: &mut inlay::Parsed<'_>) -> Result<(), inlay::ReadError> {
    /// let rows = [(0, [0.1, 0., 0.])];
    /// file.append_sparse_morphs(0, [("lift", 0., &rows[..])], inlay::MorphIndices::Compact)?;
    /// # Ok(()) }
    /// ```
    pub fn append_sparse_morphs<'n>(&mut self, mesh: usize,
        inputs: impl IntoIterator<Item = (&'n str, f32, &'n [(u32, [f32; 3])])>,
        encoding: MorphIndices) -> Result<Vec<usize>, ReadError> {
        let (count, mut names) = self.morph_shape(mesh)?;
        let mut batch = Batch { targets: names.len(), start: self.bin().len(), ..Batch::default() };
        for (name, weight, moved) in inputs {
            check_name(&mut names, name, weight)?;
            if moved.iter().any(|(_,v)| *v==[0.;3]) {return Err(invalid("/sparse","expected nonzero displacement"));}
            batch.push(count, name, weight, moved, encoding, None)?;
        }
        self.commit_morphs(mesh, batch)
    }

    fn morph_shape(&self, mesh: usize) -> Result<(usize, HashSet<&str>), ReadError> {
        let doc = self.document();
        let m = &doc["meshes"][mesh];
        let problem = |s: &str| invalid(format!("/meshes/{mesh}"), s);
        if m["primitives"].as_array().is_none_or(|p| p.len() != 1) {
            return Err(problem("expected a single primitive"));
        }
        if m["primitives"][0].get("extensions").is_some()
            || doc["bufferViews"].as_array().is_some_and(|views| views.iter().any(|v| v.get("extensions").is_some()))
            || doc.get("animations").is_some_and(|a| a.as_array().is_none_or(|v| !v.is_empty()))
            || self.instances(mesh).any(|i| doc["nodes"][i].get("weights").is_some())
            || ["extensionsUsed", "extensionsRequired"].iter().any(|k| doc.get(k).is_some_and(|a| a.as_array().is_none_or(|v| !v.is_empty()))) {
            return Err(ReadError::Unsupported("morph remapping for animations, node weights or extensions".into()));
        }
        let position = self.attribute(mesh, 0, "POSITION")?;
        if position.component_type() != FLOAT || position.width() != 3 {
            return Err(problem("expected float32 VEC3 positions"));
        }
        let count = position.count();
        let targets = m["primitives"][0].get("targets").map(|v| v.as_array().map(Vec::len)
            .ok_or_else(|| problem("invalid targets"))).transpose()?.unwrap_or(0);
        for target in 0..targets {
            let fields = m["primitives"][0]["targets"][target].as_object()
                .filter(|fields| !fields.is_empty()).ok_or_else(|| problem("empty target"))?;
            for id in fields.values() {
                let id = crate::accessor::number(id, "target accessor")?;
                if doc["accessors"][id]["count"] != count {
                    return Err(problem("wrong existing morph vertex count"));
                }
            }
        }
        let names = self.target_names(mesh)?.unwrap_or_default();
        if names.len() != targets || m.get("extras").is_some_and(|e| !e.is_object()) {
            return Err(problem("missing target names, invalid extras or duplicate key"));
        }
        if let Some(w) = m.get("weights") && !w.as_array().is_some_and(|w| w.len() == targets &&
            w.iter().all(|v| v.as_f64().is_some_and(|x|(x as f32).is_finite()))) {
            return Err(problem("invalid morph weights"));
        }
        let names: HashSet<_> = names.into_iter().collect();
        if names.len() != targets { return Err(problem("duplicate target names")); }
        Ok((count, names))
    }

    fn commit_morphs(&mut self, mesh:usize, batch: Batch<'_>) -> Result<Vec<usize>, ReadError> {
        let Batch { mut part, entries, counts, targets, .. } = batch;
        if entries.is_empty() { return Ok(counts); }
        let doc = self.document();
        let problem = |s: &str| invalid(format!("/meshes/{mesh}"), s);
        let start = self.bin().len();
        let view = doc["bufferViews"].as_array().ok_or_else(|| problem("missing views"))?.len();
        let accessor = doc["accessors"].as_array().ok_or_else(|| problem("missing accessors"))?.len();
        if !doc["buffers"].as_array().is_some_and(|b| b.len() == 1 && b[0].is_object() && b[0].get("uri").is_none())
            || doc["buffers"][0]["byteLength"].as_u64().is_none_or(|n| !crate::glb::matches_bin_length(n, start))
            || !start.is_multiple_of(4) {
            return Err(problem("expected one aligned embedded buffer with room for morph data"));
        }
        crate::glb::length(0, start.saturating_add(part.byte_length())).map_err(|_| problem("morph too large"))?;
        for (i, a) in part.accessors.iter_mut().enumerate() {
            a["sparse"]["indices"]["bufferView"] = json!(view + 2*i);
            a["sparse"]["values"]["bufferView"] = json!(view + 2*i + 1);
        }
        for v in &mut part.views {
            v["byteOffset"] = json!(start + v["byteOffset"].as_u64().unwrap() as usize);
        }
        let views = std::mem::take(&mut part.views);
        let accessors = std::mem::take(&mut part.accessors);
        self.bin.append(part.into_pieces());
        let length = self.bin().len();
        let doc = self.document_mut();
        doc["buffers"][0]["byteLength"] = json!(length);
        doc["bufferViews"].as_array_mut().unwrap().extend(views);
        doc["accessors"].as_array_mut().unwrap().extend(accessors);
        let m = &mut doc["meshes"][mesh];
        if m["primitives"][0].get("targets").is_none() { m["primitives"][0]["targets"] = json!([]); }
        if m.get("weights").is_none() { m["weights"] = json!(vec![0.0; targets]); }
        if m["extras"].get("targetNames").is_none() { m["extras"]["targetNames"] = json!([]); }
        for (i, (name, weight)) in entries.into_iter().enumerate() {
            m["primitives"][0]["targets"].as_array_mut().unwrap().push(json!({"POSITION": accessor + i }));
            m["weights"].as_array_mut().unwrap().push(json!(weight));
            m["extras"]["targetNames"].as_array_mut().unwrap().push(json!(name));
        }
        Ok(counts)
    }
}

fn check_name<'a>(names: &mut HashSet<&'a str>, name: &'a str, weight: f32) -> Result<(), ReadError> {
    if name.trim().is_empty() || !weight.is_finite() || !names.insert(name) {
        return Err(invalid("/meshes", "expected unique target name and finite weight"));
    }
    Ok(())
}

#[derive(Default)]
struct Batch<'n> {
    part: Bin<'static>,
    targets: usize,
    start: usize,
    entries: Vec<(&'n str, f32)>,
    counts: Vec<usize>,
}

impl<'n> Batch<'n> {
    fn push(&mut self, count: usize, name: &'n str, weight: f32, moved: &[(u32,[f32;3])],
        encoding: MorphIndices, limits: Option<([f32;3],[f32;3])>) -> Result<(),ReadError> {
        self.counts.push(moved.len());
        if moved.is_empty() { return Ok(()); }
        let width = encoding.width(moved.last().unwrap().0) as usize;
        let indices = moved.len().saturating_mul(width).saturating_add(3) & !3;
        let end = self.start.saturating_add(self.part.byte_length()).saturating_add(indices)
            .saturating_add(moved.len().saturating_mul(crate::format::F32_VEC3_BYTES));
        crate::glb::length(0, end).map_err(|_| invalid("/buffers", "morph too large"))?;
        let computed = self.part.encode_morph(count, moved, encoding)?;
        let (min,max) = limits.unwrap_or(computed);
        let a = self.part.accessors.last_mut().expect("newly encoded target");
        a["min"] = json!(min);
        a["max"] = json!(max);
        self.entries.push((name, weight));
        Ok(())
    }

    fn rows(&mut self, count: usize, name: &'n str, weight: f32,
        deltas: impl ExactSizeIterator<Item = [f32; 3]>) -> Result<(), ReadError> {
        let wrong_count = || invalid("/meshes", "wrong morph vertex count");
        if count != deltas.len() || count == 0 || count > u32::MAX as usize { return Err(wrong_count()); }
        let mut moved = Vec::new();
        let mut low = [f32::INFINITY; 3];
        let mut high = [f32::NEG_INFINITY; 3];
        let mut seen = 0;
        for delta in deltas {
            if seen >= count { return Err(wrong_count()); }
            for k in 0..3 {
                if !delta[k].is_finite() { return Err(invalid("/sparse", "nonfinite delta")); }
                low[k] = low[k].min(delta[k]);
                high[k] = high[k].max(delta[k]);
            }
            if delta != [0.; 3] { moved.push((seen as u32, delta)); }
            seen += 1;
        }
        if seen != count { return Err(wrong_count()); }
        self.push(count, name, weight, &moved, MorphIndices::U32, Some((low,high)))
    }
}
