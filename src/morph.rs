// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Append sparse position targets without changing existing accessor numbers.

use serde_json::json;
use crate::{Parsed, Bin, ReadError, bounds, invalid};

impl Parsed<'_> {
    /// Append a named position morph to a single-primitive mesh and return its number of moved vertices.
    ///
    /// Supply one finite mesh-local delta per vertex and a signed default weight. Zero displacements are
    /// omitted. An entirely zero input returns zero without changing the model. Existing targets must
    /// have names, and the new name must be unique within the mesh. This operation refuses animation
    /// tracks, per-node weight overrides and unsupported extensions that would need remapping.
    pub fn append_position_morph(&mut self, mesh: usize, name: &str, weight: f32, deltas: &[[f32; 3]]) -> Result<usize, ReadError> {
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
        if position.component_type() != 5126 || position.width() != 3 {
            return Err(problem("expected float32 VEC3 positions"));
        }
        let count = position.count();
        if count != deltas.len() { return Err(problem("wrong morph vertex count")); }
        let (min, max) = bounds(deltas)?;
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
        let moved: Vec<_> = deltas.iter().enumerate().filter(|(_, p)| **p != [0.; 3])
            .map(|(i, &p)|(i as u32, p)).collect();
        if moved.is_empty() { return Ok(0); }
        let start = self.bin().len();
        let view = doc["bufferViews"].as_array().ok_or_else(|| problem("missing views"))?.len();
        let accessor = doc["accessors"].as_array().ok_or_else(|| problem("missing accessors"))?.len();
        if !doc["buffers"].as_array().is_some_and(|b| b.len() == 1 && b[0].is_object() && b[0].get("uri").is_none())
            || doc["buffers"][0]["byteLength"].as_u64().is_none_or(|n| n > start as u64 || start as u64 - n > 3)
            || !start.is_multiple_of(4) || start as u64 + moved.len() as u64 * 16 > u32::MAX as u64 {
            return Err(problem("expected one aligned embedded buffer with room for morph data"));
        }
        let mut part = Bin::default();
        part.morph(count, &moved)?;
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
