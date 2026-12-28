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

impl Parsed<'_> {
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
        let spans = self.skin_spans(mesh,primitive,skin,sets)?;
        let unchanged = spans.iter().zip(sets).all(|((j, width, w), set)| {
            if !matches::<WEIGHTS_BYTES>(self, w, bytemuck::cast_slice(&set.weights)) { return false; }
            if *width == JOINTS_U16_BYTES {
                return matches::<JOINTS_U16_BYTES>(self, j, bytemuck::cast_slice(&set.joints));
            }
            self.bin().at(j.bytes.clone()).is_some_and(|bytes| bytes.chunks(j.stride).zip(&set.joints)
                .all(|(record, row)| record[..4] == row.map(|id| id as u8)))
        });
        if unchanged { return Ok(()); }
        self.original = None;
        Self::apply(self.bin.to_mut(), spans, sets);
        Ok(())
    }

    /// Check a complete replacement and patch the destination GLB directly.
    /// Preserves the source, including the original JSON spelling, on a borrowed file.
    pub fn influences_to_bytes(&self, mesh:usize, primitive:usize, skin:usize, sets:&[InfluenceSet]) -> Result<Vec<u8>> {
        let spans = self.skin_spans(mesh,primitive,skin,sets)?;
        let mut bytes=self.to_bytes()?;
        let start=crate::json_chunk(&bytes)?.end + crate::glb::CHUNK_HEADER;
        Self::apply(&mut bytes[start..],spans,sets);
        Ok(bytes)
    }

    fn skin_spans(&self, mesh:usize, primitive:usize, skin:usize, sets:&[InfluenceSet]) -> Result<Vec<(Span,usize,Span)>> {
        let doc = self.document();
        editable(doc, Some(mesh))?;
        if self.instances(mesh).any(|node| doc["nodes"][node]["skin"] != skin) {
            return Err(invalid("/nodes", "mesh instance uses another skin"));
        }
        let palette = self.skin_joints(skin)?.len();
        let n = self.attribute(mesh, primitive, "POSITION")?.count();
        let attrs = doc["meshes"][mesh]["primitives"][primitive]["attributes"].as_object()
            .ok_or_else(|| invalid("/attributes", "missing attributes"))?;
        if sets.is_empty() || attrs.keys().filter(|k| k.starts_with("JOINTS_") || k.starts_with("WEIGHTS_")).count() != sets.len()*2 {
            return Err(invalid("/attributes", "expected every JOINTS and WEIGHTS pair"));
        }
        let mut spans = Vec::with_capacity(sets.len());
        let storage = (sets.len() > 1).then(|| crate::lane::Exclusive::new(doc, self.bin().len())).transpose()?;
        let check = |span: &Span, width| match &storage {
            Some(index) => index.check(span, width, "skin", doc),
            None => span.exclusive(width, "skin", doc, self.bin().len()),
        };
        for (i, set) in sets.iter().enumerate() {
            let at = |key| attrs.get(&format!("{key}_{i}")).ok_or_else(|| invalid("/attributes", "missing skin set"));
            let (j, width) = lane(self, at("JOINTS")?, n, true)?;
            let (w, _) = lane(self, at("WEIGHTS")?, n, false)?;
            check(&j, width)?;
            check(&w, WEIGHTS_BYTES)?;
            if set.joints.len() != n || set.weights.len() != n {
                return Err(invalid("/attributes", "skin edit count differs from POSITION"));
            }
            let limit = if width == JOINTS_U8_BYTES { palette.min(u8::MAX as usize + 1) } else { palette };
            if set.joints.as_flattened().iter().copied().max().is_some_and(|id| id as usize >= limit) {
                return Err(invalid(format!("JOINTS_{i}"), "joint exceeds palette or storage width"));
            }
            if !set.weights.as_flattened().iter().fold(true, |valid, v| valid & (0.0..=1.0).contains(v)) {
                return Err(invalid(format!("WEIGHTS_{i}"), "expected weights in [0,1]"));
            }
            spans.push((j, width, w));
        }
        Ok(spans)
    }

    fn apply(bin:&mut [u8],spans:Vec<(Span,usize,Span)>,sets:&[InfluenceSet]) {
        for ((j, width, w), set) in spans.into_iter().zip(sets) {
            if width == JOINTS_U8_BYTES && j.stride == width {
                for (dst, &id) in bin[j.bytes].iter_mut().zip(set.joints.as_flattened()) { *dst = id as u8; }
            } else if width == JOINTS_U8_BYTES {
                for (dst, row) in bin[j.bytes].chunks_mut(j.stride).zip(&set.joints) {
                    dst[..4].copy_from_slice(&row.map(|id| id as u8));
                }
            } else {
                store::<JOINTS_U16_BYTES>(bin, &j, bytemuck::cast_slice(&set.joints));
            }
            store::<WEIGHTS_BYTES>(bin, &w, bytemuck::cast_slice(&set.weights));
        }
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
        let start=self.bin().len();
        let bad=|| invalid("/buffers","expected aligned embedded storage for joints");
        let view=doc["bufferViews"].as_array().ok_or_else(bad)?.len();
        let link=doc["accessors"].as_array().ok_or_else(bad)?.len();
        if !doc["buffers"].as_array().is_some_and(|b| b.len()==1 && b[0].get("uri").is_none())
            || doc["buffers"][0]["byteLength"].as_u64().is_none_or(|n| !crate::glb::matches_bin_length(n, start))
            || !start.is_multiple_of(4) || start as u64 + count as u64 * JOINTS_U16_BYTES as u64 > u32::MAX as u64 {return Err(bad());}
        budget(count,JOINTS_U16_BYTES,self.limits.decoded_bytes)?;
        let mut part=Bin::default();
        let raw=self.bin().at(span.bytes).ok_or_else(bad)?;
        part.view_u16(count*4,Some(crate::bin::ARRAY_BUFFER),|out|{
            for (dst,src) in out.chunks_exact_mut(4).zip(raw.chunks(span.stride)) {
                for (d,b) in dst.iter_mut().zip(src) {*d=u16::from(*b);}
            }
        })?;
        let mut v=part.views.pop().ok_or_else(bad)?;
        v["byteOffset"]=json!(start);
        let mut a=doc["accessors"][span.accessor].clone();
        a["bufferView"]=json!(view);
        a["byteOffset"]=json!(0);
        a["componentType"]=json!(UNSIGNED_SHORT);
        self.bin.append(part.into_pieces());
        let d=self.document_mut();
        d["buffers"][0]["byteLength"]=json!(start + count * JOINTS_U16_BYTES);
        d["bufferViews"].as_array_mut().unwrap().push(v);
        d["accessors"].as_array_mut().unwrap().push(a);
        d["meshes"][mesh]["primitives"][primitive]["attributes"][key]=json!(link);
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
            let start = self.bin().len();
            let bad = || invalid("/buffers", "expected aligned embedded storage for inverse binds");
            let view = doc["bufferViews"].as_array().ok_or_else(bad)?.len();
            let id = doc["accessors"].as_array().ok_or_else(bad)?.len();
            if !doc["buffers"].as_array().is_some_and(|b| b.len() == 1 && b[0].get("uri").is_none())
                || doc["buffers"][0]["byteLength"].as_u64().is_none_or(|n| !crate::glb::matches_bin_length(n, start))
                || !start.is_multiple_of(4) || start as u64 + count as u64 * F32_MAT4_BYTES as u64 > u32::MAX as u64 {
                return Err(bad());
            }
            let mut part = Bin::default();
            part.inverse_binds(&binds)?;
            let mut v = part.views.pop().unwrap();
            let mut a = part.accessors.pop().unwrap();
            v["byteOffset"] = json!(start);
            a["bufferView"] = json!(view);
            self.bin.append(part.into_pieces());
            let doc = self.document_mut();
            doc["bufferViews"].as_array_mut().unwrap().push(v);
            doc["accessors"].as_array_mut().unwrap().push(a);
            doc["buffers"][0]["byteLength"] = json!(start + count * F32_MAT4_BYTES);
            doc["skins"][skin][key] = json!(id);
        }
        self.document_mut()["skins"][skin]["joints"].as_array_mut().unwrap()
            .extend(additions.iter().map(|(id, _)| json!(id)));
        Ok(())
    }
}
