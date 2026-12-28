// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Coordinate named morph slots across a mesh and its instances.

use std::collections::HashSet;
use serde_json::{Value, json};
use crate::{Parsed, ReadError, invalid, scene::{array, index}};

/// Ordered selection of existing named slots for one mesh.
pub struct MorphRemap<'a> {
    /// Index into the document's meshes.
    pub mesh: usize,
    /// Original slot paired with its new name, in output order.
    pub keep: &'a [(usize, &'a str)],
}

fn check_weights(item: &Value, count: usize, reorder: bool) -> Result<(), ReadError> {
    if let Some(weights) = item.get("weights") && !weights.as_array().is_some_and(|w|
        w.len() == count && w.iter().all(|v| v.as_f64().is_some_and(|x| (x as f32).is_finite()))) {
        return Err(invalid("/weights", "invalid mesh or instance weights"));
    }
    if reorder && item.get("extensions").is_some() {
        return Err(ReadError::Unsupported("extended mesh or instance".into()));
    }
    Ok(())
}

fn select(item: &mut Value, key: &str, keep: &[(usize, &str)]) {
    if let Some(values) = item.get_mut(key).and_then(Value::as_array_mut) {
        if keep.is_empty() { item.as_object_mut().unwrap().remove(key); }
        else { *values = keep.iter().map(|&(i, _)| values[i].take()).collect(); }
    }
}

impl Parsed<'_> {
    /// Remap named targets across distinct meshes in one transaction.
    /// Each pair gives an original slot and its new name. Reorder all primitives,
    /// mesh weights and node overrides together. An empty slice removes these
    /// fields. Accessors and BIN bytes stay in place, including unused storage.
    ///
    /// Reject mismatched counts, duplicate slots or names, and blank names.
    /// Structural changes reject extensions and weight animation on affected nodes.
    /// A rename alone preserves animation. Errors leave the source untouched.
    /// This checks slot structure, not the contents of referenced accessors.
    ///
    /// ```
    /// # fn edit(file: &mut inlay::Parsed<'_>) -> Result<(), inlay::ReadError> {
    /// file.remap_morph_targets(&[inlay::MorphRemap { mesh: 0, keep: &[(1, "Left"), (0, "Right")] }])?;
    /// # Ok(()) }
    /// ```
    pub fn remap_morph_targets(&mut self, edits: &[MorphRemap<'_>]) -> Result<(), ReadError> {
        if edits.is_empty() { return Ok(()); }
        let doc = self.document();
        let meshes = array(doc, "meshes")?;
        let mut plans = vec![None; meshes.len()];
        let mut structural = false;
        let mut changed = false;
        for &MorphRemap { mesh, keep } in edits {
            if mesh >= plans.len() || plans[mesh].is_some() {
                return Err(invalid("/meshes", "missing or repeated mesh"));
            }
            let bad = |reason| invalid(format!("/meshes/{mesh}"), reason);
            let old = self.target_names(mesh)?.ok_or_else(|| bad("missing target names"))?;
            let mut slots = vec![false; old.len()];
            let mut names = HashSet::new();
            for &(id, name) in keep {
                if id >= old.len() || slots[id] || name.trim().is_empty() || !names.insert(name) {
                    return Err(bad("expected distinct slots and nonempty unique names"));
                }
                slots[id] = true;
            }
            let reorder = keep.is_empty() || keep.iter().map(|p| p.0).ne(0..old.len());
            let m = &doc["meshes"][mesh];
            for p in array(m, "primitives")? {
                for target in array(p, "targets")? {
                    if target.as_object().is_none_or(|t| t.is_empty() || t.values().any(|v| v.as_u64().is_none())) {
                        return Err(bad("invalid morph target map"));
                    }
                }
            }
            check_weights(m, old.len(), reorder)?;
            if reorder && array(m, "primitives")?.iter().any(|p| p.get("extensions").is_some()) {
                return Err(ReadError::Unsupported("extended primitive".into()));
            }
            structural |= reorder;
            changed |= reorder || old.iter().copied().ne(keep.iter().map(|p| p.1));
            plans[mesh] = Some((old.len(), reorder, keep));
        }
        let nodes = array(doc, "nodes")?;
        let mut overrides = Vec::new();
        for (i, node) in nodes.iter().enumerate() {
            let Some(id) = node.get("mesh") else { continue };
            if let Some((count, reorder, keep)) = plans[index(id, plans.len(), "/nodes/mesh")?] {
                check_weights(node, count, reorder)?;
                if reorder && node.get("weights").is_some() { overrides.push((i, keep)); }
            }
        }
        if structural {
            crate::lane::editable(doc, None)?;
            for animation in array(doc, "animations")? {
                for channel in array(animation, "channels")? {
                    let target = &channel["target"];
                    if target.get("extensions").is_some() {
                        return Err(ReadError::Unsupported("extended animation target".into()));
                    }
                    if target["path"] == "weights" {
                        let node = index(&target["node"], nodes.len(), "/animations/channels/target/node")?;
                        let mesh = index(&nodes[node]["mesh"], plans.len(), "/nodes/mesh")?;
                        if matches!(plans[mesh], Some((_, true, _))) {
                            return Err(ReadError::Unsupported("animated morph target".into()));
                        }
                    }
                }
            }
        }
        if !changed { return Ok(()); }
        let doc = self.document_mut();
        for &MorphRemap { mesh, keep } in edits {
            let m = &mut doc["meshes"][mesh];
            if keep.is_empty() {
                m["extras"].as_object_mut().unwrap().remove("targetNames");
            } else {
                m["extras"]["targetNames"] = json!(keep.iter().map(|p| p.1).collect::<Vec<_>>());
            }
            if matches!(plans[mesh], Some((_, true, _))) {
                for p in m["primitives"].as_array_mut().unwrap() { select(p, "targets", keep); }
                select(m, "weights", keep);
            }
        }
        for (i, keep) in overrides { select(&mut doc["nodes"][i], "weights", keep); }
        Ok(())
    }
}
