// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Batch edits of stored float rows. The caller owns transforms and updates to JSON bounds.

use crate::{format::FLOAT, lane::View};
use serde_json::Value;
use crate::{Accessor, ReadError, invalid, accessor::{byte_field, number, laid}, scene::array};

type Result<T> = std::result::Result<T, ReadError>;

/// One checked batch over an immutable document. Its storage index lives only as long as the batch.
pub struct RowEditor<'a> {
    doc: &'a Value,
    source: &'a [u8],
    bytes: Vec<u8>,
    views: Vec<View>,
    conflicts: Vec<bool>,
    edited: Vec<bool>,
}

/// Copy a BIN once and edit its stored rows. Reserve at least `capacity` bytes for later framing.
/// The original bytes stay untouched on failure. Propagate every callback error with `?`.
/// Reject overlapping storage and conflicting uses. The same geometry semantic or bind
/// can be shared across primitives or skins. Update affected JSON bounds before framing.
///
/// ```
/// # fn demo(doc: &serde_json::Value, bin: &[u8]) -> Result<Vec<u8>, inlay::ReadError> {
/// inlay::edit_rows(doc, bin, bin.len(), |rows| {
///     rows.transform::<3>(0, |[x,y,z]| [-x,y,z])
/// })
/// # }
/// ```
pub fn edit_rows(doc: &Value, source: &[u8], capacity: usize,
    edit: impl FnOnce(&mut RowEditor<'_>) -> Result<()>) -> Result<Vec<u8>> {
    for k in ["extensionsUsed", "extensionsRequired"] {
        if array(doc, k)?.iter().any(|e| e != "KHR_materials_unlit") {
            return Err(ReadError::Unsupported("editing extended geometry".into()));
        }
    }
    let views = crate::lane::Storage::new(doc, source.len())?.views;
    let accessors = array(doc, "accessors")?;
    let mut roles = vec![None; accessors.len()];
    let mut conflicts = vec![false; accessors.len()];
    crate::accessor_uses(doc, |id, role| {
        if let Some(old) = roles[id].replace(role) {
            conflicts[id] |= old != role || role == crate::AccessorRole::Animation;
        }
        Ok(())
    })?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(capacity.max(source.len())).map_err(|_| invalid("/buffers","allocation failed"))?;
    bytes.extend_from_slice(source);
    let mut editor = RowEditor { doc, source, views, bytes, conflicts, edited: vec![false;accessors.len()] };
    edit(&mut editor)?;
    Ok(editor.bytes)
}

impl RowEditor<'_> {
    fn check(&mut self, id:usize, shape:&str, size:usize) -> Result<()> {
        let doc = self.doc;
        let a = &doc["accessors"][id];
        let bad = || invalid(format!("/accessors/{id}"),"wrong shape, shared or previously edited storage");
        if a["type"] != shape || a.get("extensions").is_some() || self.conflicts.get(id) != Some(&false)
            || std::mem::replace(&mut self.edited[id], true) { return Err(bad()); }
        if let Some(v) = a.get("bufferView") {
            let at = number(v, "bufferView")?;
            let view = &self.views[at];
            if view.shared || view.sparse > 0 { return Err(bad()); }
            if view.rows().nth(1).is_some() {
                let range = |obj:&Value,width| laid(doc,self.source.len(),at,byte_field(obj,"byteOffset")?,
                    number(&obj["count"],"count")?,width);
                let (r,stride)=range(a,size)?;
                for j in view.rows() {
                    if j == id { continue; }
                    let b = &doc["accessors"][j];
                    let width = crate::accessor::element_size(b)?;
                    let (other,step)=range(b,width)?;
                    if other.end<=r.start || r.end<=other.start {continue;}
                    let x=byte_field(a,"byteOffset")? % stride;
                    let y=byte_field(b,"byteOffset")? % step;
                    if step!=stride || x+size>stride || y+width>stride || (y<x+size && x<y+width) { return Err(bad()); }
                }
            }
        }
        if let Some(s) = a.get("sparse") {
            let at = number(&s["values"]["bufferView"], "bufferView")?;
            let view = &self.views[at];
            if view.shared || view.sparse != 1 || view.rows().next().is_some() { return Err(bad()); }
        }
        Ok(())
    }

    /// Transform stored float32 VEC3, VEC4 or MAT4 rows, including sparse overrides.
    /// The callback must be pure and map zero to zero when there is an implicit base.
    /// Reject mismatched shapes, aliases, nonfinite results and implicit nonzero outputs.
    pub fn transform<const N: usize>(&mut self, id:usize, map: impl Fn([f32;N])->[f32;N]) -> Result<()> {
        let shape = match N {3=>"VEC3",4=>"VEC4",16=>"MAT4",_=>return Err(invalid("/accessors","unsupported width"))};
        self.check(id, shape, N*4)?;
        let acc = Accessor::of(self.doc, self.source, id)?;
        let a = &self.doc["accessors"][id];
        if acc.component_type()!=FLOAT || acc.normalized() { return Err(invalid("/accessors","expected float32")); }
        crate::validate::validate_layout(self.doc,a,"/accessors")?;
        let mut visit = |field:&Value, n| -> Result<()> {
            let (r,stride) = laid(self.doc, self.bytes.len(), number(&field["bufferView"],"bufferView")?,
                byte_field(field,"byteOffset")?,n,N*4)?;
            for item in self.bytes[r].chunks_mut(stride) {
                let row = bytemuck::pod_read_unaligned::<[f32;N]>(&item[..N*4]);
                if !row.iter().all(|x| x.is_finite()) { return Err(invalid("/accessors","nonfinite input")); }
                let out = map(row);
                if !out.iter().all(|x| x.is_finite()) { return Err(invalid("/accessors","nonfinite transform")); }
                item[..N*4].copy_from_slice(bytemuck::bytes_of(&out));
            }
            Ok(())
        };
        if acc.has_base() { visit(a,acc.count())?; }
        else if a["sparse"]["count"] != acc.count() && map([0.;N]) != [0.;N] { return Err(invalid("/accessors","transform changes implicit zeros")); }
        if let Some(s) = a.get("sparse") { visit(&s["values"],number(&s["count"],"sparse count")?)?; }
        Ok(())
    }

    /// Reverse each complete triangle in a dense unsigned index accessor.
    /// Sparse and implicit indices require rebuilding and are refused.
    pub fn reverse_triangles(&mut self, id:usize, vertices:usize) -> Result<()> {
        let acc = Accessor::of(self.doc, self.source, id)?;
        let size = crate::accessor::size_of(acc.component_type())?;
        self.check(id, "SCALAR", size)?;
        crate::validate::validate_layout(self.doc,&self.doc["accessors"][id],"/accessors")?;
        if acc.is_sparse() || !acc.has_base() || acc.stride()!=size || !acc.count().is_multiple_of(3) {
            return Err(ReadError::Unsupported("expected packed dense triangle indices".into()));
        }
        crate::geometry::indices(&acc,vertices,"/indices",None)?;
        let a = &self.doc["accessors"][id];
        let (r,_) = laid(self.doc,self.bytes.len(),number(&a["bufferView"],"bufferView")?,
            byte_field(a,"byteOffset")?,acc.count(),size)?;
        for tri in self.bytes[r].chunks_exact_mut(3*size) {
            let (b,c) = tri[size..].split_at_mut(size);
            b.swap_with_slice(c);
        }
        Ok(())
    }
}
