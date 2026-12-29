// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Coordinate named morph slots across a mesh and its instances.

use std::collections::{BTreeMap, HashMap, HashSet, btree_map::Entry};
use serde_json::{Value, json};
use crate::{Parsed, ReadError, invalid, model::document::{array, index}};

/// Ordered selection of existing named slots for one mesh.
pub struct MorphRemap<'a> {
    /// Index into the document's meshes.
    pub mesh: usize,
    /// Original slot paired with its new name, in output order.
    pub keep: &'a [(usize, &'a str)],
}

fn check_weights(item: &Value, count: usize, reorder: bool, path: impl ToString) -> Result<(), ReadError> {
    if let Some(weights) = item.get("weights") && !weights.as_array().is_some_and(|w|
        w.len() == count && w.iter().all(|v| v.as_f64().is_some_and(|x| (x as f32).is_finite()))) {
        return Err(invalid(path.to_string(), "invalid mesh or instance weights"));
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
        self.remap(edits, AnimationPolicy::Reject)
    }

    /// Remap targets and their animated weights in one transaction.
    /// Like [Self::remap_morph_targets], also selecting each key's values and cubic
    /// tangents in the new order. Checks all core channels of affected animations.
    /// Appends scalar float streams and preserves shared source accessors.
    /// Removing all slots removes the corresponding channels. Rejects an empty
    /// animation, extended tracks or a staged output over the decode limit.
    ///
    /// ```
    /// # fn edit(file:&mut inlay::Parsed<'_>) -> Result<(),inlay::ReadError> {
    /// file.remap_animated_morph_targets(&[inlay::MorphRemap { mesh:0, keep:&[(1,"Open")] }])
    /// # }
    /// ```
    pub fn remap_animated_morph_targets(&mut self, edits:&[MorphRemap<'_>]) -> Result<(),ReadError> {
        self.remap(edits, AnimationPolicy::Remap)
    }

    fn remap(&mut self, edits:&[MorphRemap<'_>], policy: AnimationPolicy) -> Result<(),ReadError> {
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
            check_weights(m, old.len(), reorder, format_args!("/meshes/{mesh}/weights"))?;
            if reorder && array(m, "primitives")?.iter().any(|p| p.get("extensions").is_some()) {
                return Err(ReadError::Unsupported("extended primitive".into()));
            }
            structural |= reorder;
            changed |= reorder || old.iter().copied().ne(keep.iter().map(|p| p.1));
            plans[mesh] = Some(SlotPlan { count: old.len(), reorder, keep });
        }
        let nodes = array(doc, "nodes")?;
        let mut overrides = Vec::new();
        for (i, node) in nodes.iter().enumerate() {
            let Some(id) = node.get("mesh") else { continue };
            if let Some(SlotPlan { count, reorder, keep }) = plans[index(id, plans.len(), format_args!("/nodes/{i}/mesh"))?] {
                check_weights(node, count, reorder, format_args!("/nodes/{i}/weights"))?;
                if reorder && node.get("weights").is_some() { overrides.push((i, keep)); }
            }
        }
        if structural {
            super::lane::editable(doc, None)?;
            Tracks::plan(self, &plans, policy)?.commit(self)?;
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
            if plans[mesh].is_some_and(|plan| plan.reorder) {
                for p in m["primitives"].as_array_mut().unwrap() { select(p, "targets", keep); }
                select(m, "weights", keep);
            }
        }
        for (i, keep) in overrides { select(&mut doc["nodes"][i], "weights", keep); }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct SlotPlan<'a> {
    count: usize,
    reorder: bool,
    keep: &'a [(usize, &'a str)],
}

#[derive(Clone, Copy)]
enum AnimationPolicy { Reject, Remap }

// Slot names do not affect the binary output. Intern the source width and permutation
// once per mesh, then reuse a stream across clips and equivalent mesh selections.
#[derive(Default)]
struct Outputs {
    orders: HashMap<(usize, Vec<usize>), usize>,
    by_mesh: HashMap<usize, usize>,
    by_source_and_order: BTreeMap<(usize, usize), usize>,
    streams: crate::Bin<'static>,
}

impl Outputs {
    fn resolve(&mut self, file: &Parsed<'_>, source: usize, mesh: usize, plan: SlotPlan<'_>)
        -> Result<usize, ReadError> {
        let order = *self.by_mesh.entry(mesh).or_insert_with(|| {
            let slots = plan.keep.iter().map(|p| p.0).collect();
            let next = self.orders.len();
            *self.orders.entry((plan.count, slots)).or_insert(next)
        });
        let slot = match self.by_source_and_order.entry((source, order)) {
            Entry::Occupied(e) => return Ok(*e.get()),
            Entry::Vacant(e) => e,
        };
        // checked_channels establishes the input width for values and both cubic tangents.
        let accessor = file.accessor(source)?;
        let n = accessor.count() / plan.count * plan.keep.len();
        let remaining = file.limits().decoded_bytes.saturating_sub(self.streams.byte_length());
        crate::budget(n, size_of::<f32>(), remaining)?;
        let values = accessor.values()?;
        let view = self.streams.view_f32(n, None, |out| {
            for (dst, row) in out.chunks_exact_mut(plan.keep.len()).zip(values.chunks_exact(plan.count)) {
                for (v, &(id, _)) in dst.iter_mut().zip(plan.keep) { *v = row[id]; }
            }
        })?;
        let id = self.streams.accessor(view, crate::Component::F32, crate::Dimensions::Scalar, n, 0)?;
        Ok(*slot.insert(array(file.document(), "accessors")?.len() + id))
    }
}

#[derive(Default)]
struct Tracks {
    streams: crate::Bin<'static>,
    animations: Vec<(usize, Value)>,
}

impl Tracks {
    fn plan(file: &Parsed<'_>, plans: &[Option<SlotPlan<'_>>], policy: AnimationPolicy)
        -> Result<Self, ReadError> {
        let doc = file.document();
        let nodes = array(doc, "nodes")?;
        let mut animations = Vec::new();
        let mut checks = crate::read::AnimationChecks::new(file.limits().validation_elements);
        let mut outputs = Outputs::default();
        for (i,animation) in array(doc,"animations")?.iter().enumerate() {
            let clip = crate::model::Clip::new(i, animation);
            let channels = clip.channels()?;
            let mut selected = Vec::new();
            for (j,channel) in channels.iter().enumerate() {
                let target = &channel["target"];
                if target.get("extensions").is_some() {
                    return Err(ReadError::Unsupported("extended animation target".into()));
                }
                if target["path"]!="weights" { continue; }
                let node = clip.node(j, target, nodes.len())?;
                let mesh = index(&nodes[node]["mesh"], plans.len(), format_args!("/nodes/{node}/mesh"))?;
                if let Some(plan) = plans[mesh].filter(|p| p.reorder) {
                    if matches!(policy, AnimationPolicy::Reject) { return Err(ReadError::Unsupported("animated morph target".into())); }
                    selected.push((j, mesh, plan));
                }
            }
            if selected.is_empty() { continue; }
            let checked = file.checked_channels(i,&mut checks)?;
            let mut copy = animation.clone();
            let mut changes = BTreeMap::new();
            let mut removed = HashSet::new();
            // Only reuse a sampler slot when no untouched channel still needs it.
            let mut uses = vec![0; clip.samplers()?.len()];
            for c in &checked { uses[c.sampler]+=1; }
            for &(j, _, _) in &selected { uses[checked[j].sampler]-=1; }
            for (j, mesh, plan) in selected {
                let channel = &checked[j];
                let sampler = channel.sampler;
                let source = &animation["samplers"][sampler];
                if [animation,&channels[j],source].iter().any(|v| v.get("extensions").is_some())
                    || [channel.input,channel.output].iter().any(|&id| crate::model::layout::extended(&doc["accessors"][id])) {
                    return Err(ReadError::Unsupported("extended weight track".into()));
                }
                if plan.keep.is_empty() {
                    removed.insert(j);
                    continue;
                }
                let output = outputs.resolve(file, channel.output, mesh, plan)?;
                let id = *changes.entry((sampler,output)).or_insert_with(|| {
                    let id = if uses[sampler]==0 {
                        uses[sampler]=1;
                        sampler
                    } else {
                        let table = copy["samplers"].as_array_mut().unwrap();
                        table.push(source.clone());
                        table.len()-1
                    };
                    copy["samplers"][id]["output"] = json!(output);
                    id
                });
                copy["channels"][j]["sampler"] = json!(id);
            }
            if removed.len()==channels.len() {
                return Err(ReadError::Unsupported("removing the last channel of an animation".into()));
            }
            if !removed.is_empty() {
                let table = copy["channels"].as_array_mut().unwrap();
                let mut original = 0;
                table.retain(|_| {
                    let keep = !removed.contains(&original);
                    original += 1;
                    keep
                });
            }
            animations.push((i, copy));
        }
        Ok(Self { streams: outputs.streams, animations })
    }

    fn commit(self, file:&mut Parsed<'_>) -> Result<(),ReadError> {
        if self.streams.byte_length()!=0 { file.append_streams(self.streams)?; }
        for (id,animation) in self.animations { file.document_mut()["animations"][id]=animation; }
        Ok(())
    }
}
