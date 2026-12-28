// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Checked edits to existing skin storage.
use crate::format::{UNSIGNED_BYTE, UNSIGNED_SHORT, FLOAT, F32_MAT4_BYTES,
    JOINTS_U8_BYTES, JOINTS_U16_BYTES, WEIGHTS_BYTES, JOINT_CAPACITY};
use serde_json::{Value, json};
use crate::{Bin, InfluenceSet, Parsed, ReadError, budget, invalid};
use crate::accessor::{byte_field, laid, number};
use crate::lane::{Span, editable};

type Result<T> = std::result::Result<T, ReadError>;
const IDENTITY: [f32; 16] = [1.,0.,0.,0., 0.,1.,0.,0., 0.,0.,1.,0., 0.,0.,0.,1.];

fn lane(file: &Parsed<'_>, index: &Value, n: usize, joint: bool) -> Result<(Span, usize)> {
    let accessor = number(index, "skin attribute")?;
    let a = &file.document()["accessors"][accessor];
    let size = match (joint, a["componentType"].as_u64()) {
        (true, Some(UNSIGNED_BYTE)) => JOINTS_U8_BYTES,
        (true, Some(UNSIGNED_SHORT)) => JOINTS_U16_BYTES,
        (false, Some(FLOAT)) => WEIGHTS_BYTES,
        _ => return Err(ReadError::Unsupported("expected unsigned joints and float weights".into())),
    };
    if a["type"] != "VEC4" || a.get("normalized").is_some_and(|x| x != false)
        || ["sparse", "extensions", "min", "max"].iter().any(|key| a.get(key).is_some()) {
        return Err(ReadError::Unsupported("expected unbounded dense skin VEC4".into()));
    }
    let count = number(&a["count"], "skin attribute count")?;
    let view = number(&a["bufferView"], "skin attribute view")?;
    let offset = byte_field(a, "byteOffset")?;
    let bin = file.bin().len();
    let (bytes, stride) = laid(file.document(), bin, view, offset, count, size)?;
    if count != n || n == 0 || !bytes.start.is_multiple_of(4) || !offset.is_multiple_of(4) || !stride.is_multiple_of(4) {
        return Err(invalid("/accessors", "wrong skin attribute count or alignment"));
    }
    let span = Span { accessor, view, bytes, stride, count };
    Ok((span, size))
}

fn store<const W: usize>(bin: &mut [u8], span: &Span, rows: &[[u8; W]]) {
    let dst = &mut bin[span.bytes.clone()];
    if span.stride == W {
        dst.copy_from_slice(rows.as_flattened());
    } else {
        for (record, row) in dst.chunks_mut(span.stride).zip(rows) { record[..W].copy_from_slice(row); }
    }
}

fn matches<const W: usize>(file: &Parsed<'_>, span: &Span, rows: &[[u8; W]]) -> bool {
    let Some(bytes) = file.bin().at(span.bytes.clone()) else { return false };
    if span.stride == W { return bytes == rows.as_flattened(); }
    bytes.chunks(span.stride).zip(rows).all(|(record, row)| record[..W] == row[..])
}

/// Storage policy for a complete mesh edit. Neither option narrows existing lanes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JointPolicy {
    /// Reject palette slots that do not fit the existing attribute.
    Preserve,
    /// Append independent u16 streams for byte sets that overflow.
    Widen,
}

struct Patch<'a> {
    joints: Span,
    width: usize,
    weights: Span,
    rows: &'a InfluenceSet,
    promoted: bool,
}

#[derive(Default)]
struct Plan<'a> {
    patches: Vec<Patch<'a>>,
    promoted: Bin<'static>,
    links: Vec<(usize, usize)>,
}

fn promote(part:&mut Bin<'static>, source:&Value, count:usize, fill:impl FnOnce(&mut [u16])) -> Result<()> {
    let view = part.view_u16(count*4, Some(crate::bin::ARRAY_BUFFER), fill)?;
    let id = part.accessor(view,crate::Component::U16,crate::Dimensions::Vec4,count,0)?;
    let mut a = source.clone();
    a["bufferView"] = json!(view);
    a["byteOffset"] = json!(0);
    a["componentType"] = json!(UNSIGNED_SHORT);
    part.accessors[id] = a;
    Ok(())
}

impl Plan<'_> {
    fn install(&mut self, file:&mut Parsed<'_>, mesh:usize) -> Result<()> {
        if self.links.is_empty() { return Ok(()); }
        let base = file.append_streams(std::mem::take(&mut self.promoted))?;
        let primitives = &mut file.document_mut()["meshes"][mesh]["primitives"];
        for (i,(primitive,set)) in self.links.iter().enumerate() {
            primitives[*primitive]["attributes"][format!("JOINTS_{set}")] = json!(base+i);
        }
        Ok(())
    }

    fn unchanged(&self, file:&Parsed<'_>) -> bool {
        self.patches.iter().all(|p| {
            let set = p.rows;
            if p.promoted || !matches::<WEIGHTS_BYTES>(file, &p.weights, bytemuck::cast_slice(&set.weights)) { return false; }
            if p.width == JOINTS_U16_BYTES {
                return matches::<JOINTS_U16_BYTES>(file, &p.joints, bytemuck::cast_slice(&set.joints));
            }
            file.bin().at(p.joints.bytes.clone()).is_some_and(|bytes| bytes.chunks(p.joints.stride).zip(&set.joints)
                .all(|(record, row)| record[..4] == row.map(|id| id as u8)))
        })
    }

    fn apply(self, bin:&mut [u8]) {
        for Patch { joints:j, width, weights:w, rows:set, promoted } in self.patches {
            store::<WEIGHTS_BYTES>(bin, &w, bytemuck::cast_slice(&set.weights));
            if promoted { continue; }
            if width == JOINTS_U8_BYTES && j.stride == width {
                for (dst, &id) in bin[j.bytes].iter_mut().zip(set.joints.as_flattened()) { *dst = id as u8; }
            } else if width == JOINTS_U8_BYTES {
                for (dst, row) in bin[j.bytes].chunks_mut(j.stride).zip(&set.joints) {
                    dst[..4].copy_from_slice(&row.map(|id| id as u8));
                }
            } else {
                store::<JOINTS_U16_BYTES>(bin, &j, bytemuck::cast_slice(&set.joints));
            }
        }
    }

    fn commit(mut self, file:&mut Parsed<'_>, mesh:usize) -> Result<()> {
        if self.unchanged(file) { return Ok(()); }
        self.install(file,mesh)?;
        file.original = None;
        self.apply(file.bin.to_mut());
        Ok(())
    }

    fn output(mut self, file:&Parsed<'_>, mesh:usize) -> Result<Vec<u8>> {
        let mut bytes = if self.links.is_empty() { file.to_bytes()? } else {
            let mut copy = file.borrowed();
            self.install(&mut copy,mesh)?;
            copy.to_bytes()?
        };
        let start = crate::json_chunk(&bytes)?.end + crate::glb::CHUNK_HEADER;
        self.apply(&mut bytes[start..]);
        Ok(bytes)
    }
}

enum Selection<'a,T> {
    Inspect,
    One(usize, &'a [InfluenceSet]),
    Mesh(&'a [T], JointPolicy),
}

impl Parsed<'_> {
    fn skin_plan<'a,T:AsRef<[InfluenceSet]>>(&self, mesh:usize, skin:usize, selection:Selection<'a,T>) -> Result<Plan<'a>> {
        let doc = self.document();
        editable(doc, Some(mesh))?;
        if self.instances(mesh).any(|node| doc["nodes"][node]["skin"] != skin) {
            return Err(invalid("/nodes", "mesh instance uses another skin"));
        }
        let palette = self.skin_joints(skin)?.len();
        let primitives = crate::scene::array(&doc["meshes"][mesh],"primitives")?;
        if primitives.is_empty() || matches!(selection,Selection::Mesh(sets,_) if sets.len()!=primitives.len()) {
            return Err(invalid("/meshes/primitives","expected one entry per primitive"));
        }
        let (first,last) = match selection {
            Selection::One(i,_) if i >= primitives.len() => return Err(invalid("/meshes/primitives","missing primitive")),
            Selection::One(i,_) => (i,i+1),
            _ => (0,primitives.len()),
        };
        let mut plan = Plan::default();
        let mut storage = None;
        let mut key = String::new();
        for (primitive,p) in primitives.iter().enumerate().take(last).skip(first) {
            let sets = match selection {
                Selection::One(_,sets) => Some(sets),
                Selection::Mesh(all,_) => Some(all[primitive].as_ref()),
                Selection::Inspect => None,
            };
            let n = self.attribute(mesh,primitive,"POSITION")?.count();
            let attrs = p["attributes"].as_object().ok_or_else(|| invalid("/attributes","missing attributes"))?;
            let lanes = attrs.keys().filter(|k| k.starts_with("JOINTS_") || k.starts_with("WEIGHTS_")).count();
            if lanes == 0 || !lanes.is_multiple_of(2) || sets.is_some_and(|s| s.len() != lanes/2) {
                return Err(invalid("/attributes","expected every JOINTS and WEIGHTS pair"));
            }
            if primitive==first && sets.is_some() { plan.patches.reserve_exact((last-first).max(lanes/2)); }
            if storage.is_none() && (last-first > 1 || lanes > 2) {
                storage = Some(crate::lane::Exclusive::new(doc,self.bin().len())?);
            }
            let check = |span:&Span,width| match &storage {
                Some(index) => index.check(span,width,"skin",doc),
                None => span.exclusive(width,"skin",doc,self.bin().len()),
            };
            for i in 0..lanes/2 {
                let mut at = |prefix| {
                    use std::fmt::Write;
                    key.clear();
                    write!(&mut key,"{prefix}_{i}").unwrap();
                    attrs.get(&key).ok_or_else(|| invalid("/attributes","missing skin set"))
                };
                let (j,width) = lane(self,at("JOINTS")?,n,true)?;
                let (w,_) = lane(self,at("WEIGHTS")?,n,false)?;
                check(&j,width)?;
                check(&w,WEIGHTS_BYTES)?;
                let Some(rows) = sets.map(|s| &s[i]) else { continue };
                if rows.joints.len()!=n || rows.weights.len()!=n {
                    return Err(invalid("/attributes","skin edit count differs from POSITION"));
                }
                let max = rows.joints.as_flattened().iter().copied().max().unwrap();
                let promoted = width == JOINTS_U8_BYTES && max > u16::from(u8::MAX);
                if max as usize >= palette || promoted && !matches!(selection,Selection::Mesh(_,JointPolicy::Widen)) {
                    return Err(invalid(format!("JOINTS_{i}"),"joint exceeds palette or storage width"));
                }
                if !rows.weights.as_flattened().iter().fold(true, |valid,v| valid & (0.0..=1.0).contains(v)) {
                    return Err(invalid(format!("WEIGHTS_{i}"),"expected weights in [0,1]"));
                }
                if promoted {
                    budget(n,JOINTS_U16_BYTES,self.limits.decoded_bytes.saturating_sub(plan.promoted.byte_length()))?;
                    promote(&mut plan.promoted,&doc["accessors"][j.accessor],n,|out| out.copy_from_slice(rows.joints.as_flattened()))?;
                    plan.links.push((primitive,i));
                }
                plan.patches.push(Patch { joints:j,width,weights:w,rows,promoted });
            }
        }
        Ok(plan)
    }

    /// Check every primitive for editable dense skin storage, aliases and a common skin.
    /// No row values are decoded. The writers repeat these checks and validate new values.
    pub fn check_skin_edit(&self, mesh:usize, skin:usize) -> Result<()> {
        self.skin_plan::<&[InfluenceSet]>(mesh,skin,Selection::Inspect).map(drop)
    }

    /// Replace all influence sets in primitive order, with the same checks as [Self::replace_influences].
    /// Each entry supplies sets in JOINTS_n order. Failure leaves JSON and BIN unchanged.
    /// [JointPolicy::Widen] appends new joint streams only when required.
    ///
    /// ```
    /// # fn edit(file:&mut inlay::Parsed<'_>, sets:&[Vec<inlay::InfluenceSet>]) -> Result<(),inlay::ReadError> {
    /// file.check_skin_edit(0,0)?;
    /// file.replace_mesh_influences(0,0,sets,inlay::JointPolicy::Preserve)
    /// # }
    /// ```
    pub fn replace_mesh_influences(&mut self, mesh:usize, skin:usize, sets:&[impl AsRef<[InfluenceSet]>], policy:JointPolicy) -> Result<()> {
        self.skin_plan(mesh,skin,Selection::Mesh(sets,policy))?.commit(self,mesh)
    }

    /// Write [Self::replace_mesh_influences] directly to a new GLB, leaving the source unchanged.
    /// Copies the original BIN once. Widening also stages promoted sets and clones the JSON tree.
    pub fn mesh_influences_to_bytes(&self, mesh:usize, skin:usize, sets:&[impl AsRef<[InfluenceSet]>], policy:JointPolicy) -> Result<Vec<u8>> {
        self.skin_plan(mesh,skin,Selection::Mesh(sets,policy))?.output(self,mesh)
    }

    /// Replace a primitive's complete set of skin attributes in palette order.
    /// Supports dense byte or short joints and float weights, packed or interleaved.
    /// Rejects aliases, mismatched instances, out-of-range values and lossy narrowing
    /// before writing. The caller chooses influence order and normalization.
    /// Clones borrowed BIN storage once, preserving unrelated bytes.
    ///
    /// ```
    /// # fn change(file: &mut inlay::Parsed<'_>) -> Result<(), inlay::ReadError> {
    /// let mut set = file.influence_set(0, 0, 0, file.skin_joints(0)?.len())?;
    /// set.joints[0] = [0; 4];
    /// set.weights[0] = [1., 0., 0., 0.];
    /// file.replace_influences(0, 0, 0, &[set])?;
    /// # Ok(()) }
    /// ```
    pub fn replace_influences(&mut self, mesh: usize, primitive: usize, skin: usize, sets: &[InfluenceSet]) -> Result<()> {
        self.skin_plan::<&[InfluenceSet]>(mesh,skin,Selection::One(primitive,sets))?.commit(self,mesh)
    }

    /// Check a complete replacement and patch the destination GLB directly.
    /// Preserves the source, including the original JSON spelling, on a borrowed file.
    pub fn influences_to_bytes(&self, mesh:usize, primitive:usize, skin:usize, sets:&[InfluenceSet]) -> Result<Vec<u8>> {
        self.skin_plan::<&[InfluenceSet]>(mesh,skin,Selection::One(primitive,sets))?.output(self,mesh)
    }

    /// Promote a dense byte JOINTS set to u16 by appending an independent stream.
    /// Leaves the previous bytes, other attributes and accessor numbering intact.
    /// Returns false for an existing u16 stream. No promotion happens implicitly.
    pub fn widen_joints(&mut self, mesh:usize, primitive:usize, set:usize) -> Result<bool> {
        let doc=self.document();
        editable(doc,Some(mesh))?;
        let key=format!("JOINTS_{set}");
        let at=&doc["meshes"][mesh]["primitives"][primitive]["attributes"][&key];
        let count=self.attribute(mesh,primitive,"POSITION")?.count();
        let (span,width)=lane(self,at,count,true)?;
        span.exclusive(width, "skin", self.document(), self.bin().len())?;
        if width==JOINTS_U16_BYTES {return Ok(false);}
        budget(count,JOINTS_U16_BYTES,self.limits.decoded_bytes)?;
        let mut part=Bin::default();
        let raw=self.bin().at(span.bytes).ok_or_else(|| invalid("/buffers","missing joint bytes"))?;
        promote(&mut part,&doc["accessors"][span.accessor],count,|out| {
            for (dst,src) in out.chunks_exact_mut(4).zip(raw.chunks(span.stride)) {
                for (d,b) in dst.iter_mut().zip(src) { *d=u16::from(*b); }
            }
        })?;
        let link=self.append_streams(part)?;
        self.document_mut()["meshes"][mesh]["primitives"][primitive]["attributes"][key]=json!(link);
        Ok(true)
    }

    /// Append unique node indices and their column-major inverse bind matrices to one skin.
    /// Existing implicit binds remain identities. All-identity implicit palettes stay implicit.
    /// Otherwise appends a new MAT4 stream without modifying shared bind accessors.
    /// Invalid nodes, duplicate joints, nonfinite matrices or excess output fail before mutation.
    pub fn append_joints(&mut self, skin: usize, additions: &[(usize, [f32; 16])]) -> Result<()> {
        let doc = self.document();
        editable(doc, None)?;
        if doc["skins"][skin].get("extensions").is_some() {
            return Err(ReadError::Unsupported("extended skin".into()));
        }
        let old = self.skin_joints(skin)?;
        if additions.is_empty() { return Ok(()); }
        let count = old.len().saturating_add(additions.len());
        if count > JOINT_CAPACITY { return Err(invalid("/skins", "joint index exceeds u16")); }
        let nodes = doc["nodes"].as_array().map_or(0, Vec::len);
        let mut seen = std::collections::HashSet::with_capacity(count);
        if old.iter().any(|&id| !seen.insert(id)) || additions.iter().any(|(id, m)|
            *id >= nodes || !seen.insert(*id) || !m.iter().all(|v| v.is_finite())) {
            return Err(invalid("/skins", "duplicate or invalid joint or inverse bind matrix"));
        }
        if let Some(root) = doc["skins"][skin].get("skeleton") {
            let root = number(root, "skeleton")?;
            let tree = crate::node_parents(doc["nodes"].as_array().unwrap())?;
            for &id in &seen {
                let mut node = Some(id);
                for _ in 0..tree.len() {
                    if node == Some(root) { break; }
                    node = node.and_then(|i| tree[i]);
                    if node.is_none() { break; }
                }
                if node != Some(root) { return Err(invalid("/skins/skeleton", "joint outside skeleton")); }
            }
        }
        let key = "inverseBindMatrices";
        if doc["skins"][skin].get(key).is_some() || additions.iter().any(|(_, m)| *m != IDENTITY) {
            budget(count, F32_MAT4_BYTES, self.limits.decoded_bytes)?;
            let mut binds = self.inverse_bind_matrices(skin)?.unwrap_or_else(|| vec![IDENTITY; old.len()]);
            binds.extend(additions.iter().map(|(_, m)| *m));
            let mut part = Bin::default();
            part.inverse_binds(&binds)?;
            let id = self.append_streams(part)?;
            self.document_mut()["skins"][skin][key] = json!(id);
        }
        self.document_mut()["skins"][skin]["joints"].as_array_mut().unwrap()
            .extend(additions.iter().map(|(id, _)| json!(id)));
        Ok(())
    }
}
