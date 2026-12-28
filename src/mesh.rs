// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use serde_json::{Value,json};
use crate::{Accessor, Bin, Parsed, ReadError, invalid, scene::{array, index}};

/// Checked references for copying one mesh into a mesh-local [Bin].
/// Borrows the source JSON and view bytes. No vertex or index arrays are expanded.
pub struct MeshCopy<'a> {
    mesh: &'a Value,
    accessors: Vec<&'a Value>,
    ids: HashMap<usize, usize>,
    views: Vec<(&'a Value, &'a [u8])>,
    view_ids: HashMap<usize, usize>,
    length: usize,
}

impl Parsed<'_> {
    /// Preflight a mesh without cloning JSON or joining binary pieces.
    /// Check core accessor layouts, sparse order and view ranges. Reject extensions
    /// on copied objects. Materials, custom metadata references and scene nodes
    /// remain the caller's responsibility. This does not validate vertex values.
    ///
    /// ```
    /// # fn copy(file: &inlay::Parsed<'_>) -> Result<(), inlay::ReadError> {
    /// let plan = file.mesh_copy(0)?;
    /// let (mut mesh, part) = plan.into_parts()?;
    /// let mut bin = inlay::Bin::default();
    /// bin.append_mesh(&mut mesh, part)?;
    /// # Ok(()) }
    /// ```
    pub fn mesh_copy(&self, mesh: usize) -> Result<MeshCopy<'_>, ReadError> {
        let doc = self.document();
        let mesh = array(doc, "meshes")?.get(mesh).ok_or_else(|| invalid("/meshes", "missing mesh"))?;
        let parts = array(mesh, "primitives")?;
        if parts.is_empty() || mesh.get("extensions").is_some() {
            return Err(invalid("/meshes", "expected nonempty core mesh"));
        }
        let mut plan = MeshCopy { mesh, accessors: Vec::new(), ids: HashMap::new(),
            views: Vec::new(), view_ids: HashMap::new(), length: 0 };
        let table = array(doc, "accessors")?;
        let views = array(doc, "bufferViews")?;
        let bytes = self.bin();
        let mut add = |v: &Value| -> Result<(), ReadError> {
            let at = index(v, table.len(), "/accessors")?;
            let std::collections::hash_map::Entry::Vacant(slot) = plan.ids.entry(at) else { return Ok(()) };
            slot.insert(plan.accessors.len());
            let a = &table[at];
            if crate::layout::extended(a) { return Err(ReadError::Unsupported(format!("extended accessor {at}"))); }
            Accessor::of(doc, bytes, at)?;
            crate::validate::validate_layout(doc, a, "/accessors")?;
            plan.accessors.push(a);
            for field in [a, &a["sparse"]["indices"], &a["sparse"]["values"]] {
                let Some(v) = field.get("bufferView") else { continue };
                let id = index(v, views.len(), "/bufferViews")?;
                if let std::collections::hash_map::Entry::Vacant(slot) = plan.view_ids.entry(id) {
                    if views[id].get("extensions").is_some() {
                        return Err(ReadError::Unsupported(format!("extended view {id}")));
                    }
                    let data = crate::bin::view_data(doc, bytes, id)
                        .ok_or_else(|| invalid("/bufferViews", "cannot copy view"))?;
                    slot.insert(plan.views.len());
                    plan.length = plan.length.saturating_add(data.len().next_multiple_of(4));
                    plan.views.push((&views[id], data));
                }
            }
            Ok(())
        };
        fn fields(map: &Value) -> Result<&serde_json::Map<String, Value>, ReadError> {
            map.as_object().filter(|m| !m.is_empty())
            .ok_or_else(|| invalid("/attributes", "expected nonempty attributes"))
        }
        for p in parts {
            if p.get("extensions").is_some() { return Err(ReadError::Unsupported("extended primitive".into())); }
            for v in fields(&p["attributes"])?.values() { add(v)?; }
            if let Some(v) = p.get("indices") { add(v)?; }
            for target in array(p, "targets")? {
                for v in fields(target)?.values() { add(v)?; }
            }
        }
        crate::glb::length(0, plan.length).map_err(|e| invalid("/buffers", e.to_string()))?;
        Ok(plan)
    }
}

impl<'a> MeshCopy<'a> {
    /// Padded BIN bytes for this mesh, counting each referenced view once.
    pub fn byte_length(&self) -> usize { self.length }

    /// Clone the selected JSON and borrow each source view once. Shared accessor
    /// IDs remain shared. Returns an error if a rebased ID or length exceeds GLB limits.
    pub fn into_parts(self) -> Result<(Value, Bin<'a>), ReadError> {
        let mut mesh = self.mesh.clone();
        let mut bin = Bin::default();
        for (src, bytes) in self.views {
            let id = bin.raw(bytes)?;
            bin.attached[id] = true;
            for k in ["name", "extras", "byteStride", "target"] {
                if let Some(v) = src.get(k) { bin.views[id][k] = v.clone(); }
            }
        }
        for src in self.accessors {
            let mut a = src.clone();
            for path in ["/bufferView", "/sparse/indices/bufferView", "/sparse/values/bufferView"] {
                if let Some(v) = a.pointer_mut(path) {
                    *v = json!(self.view_ids[&(v.as_u64().unwrap() as usize)]);
                }
            }
            bin.accessors.push(a);
        }
        for (field, id) in crate::bin::shifts(&mut mesh, 0, None)? {
            *field = json!(self.ids[&(id as usize)]);
        }
        Ok((mesh, bin))
    }
}
