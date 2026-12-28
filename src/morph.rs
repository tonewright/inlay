// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Append sparse position targets without changing existing accessor numbers.

use crate::format::{FLOAT, F32_VEC3_BYTES};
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
        let (count, targets) = self.morph_shape(mesh, name, weight)?;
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
        self.append_rows((mesh,count,targets),name,weight,&moved,MorphIndices::U32,Some((low,high)))
    }

    /// Append ordered, unique, nonzero vertex deltas without a dense temporary.
    /// Omitted rows are zero. An empty set leaves the document unchanged.
    /// The same edit restrictions as [Self::append_position_morph] apply.
    pub fn append_sparse_morph(&mut self, mesh:usize, name:&str, weight:f32,
        moved:&[(u32,[f32;3])], encoding:MorphIndices) -> Result<usize,ReadError> {
        if moved.iter().any(|(_,v)| *v==[0.;3]) {return Err(invalid("/sparse","expected nonzero displacement"));}
        let (count, targets) = self.morph_shape(mesh, name, weight)?;
        self.append_rows((mesh,count,targets),name,weight,moved,encoding,None)
    }

    fn morph_shape(&self, mesh: usize, name: &str, weight: f32) -> Result<(usize, usize), ReadError> {
        let doc = self.document();
        let m = &doc["meshes"][mesh];
        let problem = |s: &str| invalid(format!("/meshes/{mesh}"), s);
        if name.trim().is_empty() || !weight.is_finite() { return Err(problem("expected a name and a finite weight")); }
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
        if names.len() != targets || names.contains(&name) || m.get("extras").is_some_and(|e| !e.is_object()) {
            return Err(problem("missing target names, invalid extras or duplicate key"));
        }
        if let Some(w) = m.get("weights") && !w.as_array().is_some_and(|w| w.len() == targets &&
            w.iter().all(|v| v.as_f64().is_some_and(|x|(x as f32).is_finite()))) {
            return Err(problem("invalid morph weights"));
        }
        Ok((count, targets))
    }

    fn append_rows(&mut self, (mesh,count,targets):(usize,usize,usize), name:&str, weight:f32, moved:&[(u32,[f32;3])],
        encoding:MorphIndices, limits:Option<([f32;3],[f32;3])>) -> Result<usize,ReadError> {
        let doc = self.document();
        let problem = |s: &str| invalid(format!("/meshes/{mesh}"), s);
        if moved.is_empty() { return Ok(0); }
        let start = self.bin().len();
        let view = doc["bufferViews"].as_array().ok_or_else(|| problem("missing views"))?.len();
        let accessor = doc["accessors"].as_array().ok_or_else(|| problem("missing accessors"))?.len();
        if !doc["buffers"].as_array().is_some_and(|b| b.len() == 1 && b[0].is_object() && b[0].get("uri").is_none())
            || doc["buffers"][0]["byteLength"].as_u64().is_none_or(|n| !crate::glb::matches_bin_length(n, start))
            || !start.is_multiple_of(4) {
            return Err(problem("expected one aligned embedded buffer with room for morph data"));
        }
        let width = encoding.width(moved.last().unwrap().0);
        let size = (moved.len() as u64 * width + 3) & !3;
        if start as u64 + size + F32_VEC3_BYTES as u64 * moved.len() as u64 > u32::MAX as u64 { return Err(problem("morph too large")); }
        let mut part = Bin::default();
        let computed = part.encode_morph(count, moved, encoding)?;
        let (min,max) = limits.unwrap_or(computed);
        let mut a = part.accessors.pop().expect("one newly built accessor");
        a["sparse"]["indices"]["bufferView"] = json!(view);
        a["sparse"]["values"]["bufferView"] = json!(view+1);
        a["min"] = json!(min);
        a["max"] = json!(max);
        for v in &mut part.views {
            v["byteOffset"] = json!(start + v["byteOffset"].as_u64().unwrap() as usize);
        }
        let views = std::mem::take(&mut part.views);
        self.bin.append(part.into_pieces());
        let length = self.bin().len();
        let doc = self.document_mut();
        doc["buffers"][0]["byteLength"] = json!(length);
        doc["bufferViews"].as_array_mut().unwrap().extend(views);
        doc["accessors"].as_array_mut().unwrap().push(a);
        let m = &mut doc["meshes"][mesh];
        if m["primitives"][0].get("targets").is_none() { m["primitives"][0]["targets"] = json!([]); }
        if m.get("weights").is_none() { m["weights"] = json!(vec![0.0; targets]); }
        if m["extras"].get("targetNames").is_none() { m["extras"]["targetNames"] = json!([]); }
        m["primitives"][0]["targets"].as_array_mut().unwrap().push(json!({"POSITION": accessor }));
        m["weights"].as_array_mut().unwrap().push(json!(weight));
        m["extras"]["targetNames"].as_array_mut().unwrap().push(json!(name));
        Ok(moved.len())
    }
}
