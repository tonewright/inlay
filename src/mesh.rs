// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{Bin,ReadError,invalid};
use serde_json::{Value,json};

impl<'a> Bin<'a> {
    /// Append a mesh-local builder and shift its core accessor references in one operation.
    /// On error both `self` and `mesh` are unchanged. The incoming builder is consumed.
    /// Rejects mesh, primitive and accessor extensions and copies of extended views.
    /// Reference error paths are relative to the supplied mesh. Materials and extras stay caller-owned.
    /// Checks local accessor IDs and storage limits, leaving geometry validation to [crate::Parsed::validate].
    ///
    /// ```
    /// use inlay::{Bin,Dimensions};
    /// let mut part = Bin::default();
    /// let pos = part.floats(Dimensions::Vec3, 3, |_| {})?;
    /// let mut mesh = serde_json::json!({"primitives":[{"attributes":{"POSITION":pos}}]});
    /// let mut model = Bin::default();
    /// model.append_mesh(&mut mesh, part)?;
    /// assert_eq!(model.accessors().len(), 1);
    /// # Ok::<(), inlay::ReadError>(())
    /// ```
    pub fn append_mesh(&mut self, mesh: &mut Value, part: Bin<'a>) -> Result<(),ReadError> {
        if part.omitted_view_extensions {
            return Err(ReadError::Unsupported("copied buffer view extensions".into()));
        }
        for (id,a) in part.accessors().iter().enumerate() {
            if extended(a) {
                return Err(ReadError::Unsupported(format!("extended accessor {id}")));
            }
        }
        let plan = shifts(mesh, self.accessors.len(), Some(part.accessors.len()))?;
        self.append(part)?;
        apply(plan);
        Ok(())
    }
}

/// Shift core accessor references in a mesh. Invalid indices leave the mesh unchanged.
/// Error paths are relative to the mesh. Use [Bin::append_mesh] to check IDs against the local table.
pub fn rebase(mesh: &mut Value, base: usize) -> Result<(), ReadError> {
    apply(shifts(mesh,base,None)?);
    Ok(())
}

type Plan<'a> = Vec<(&'a mut Value, u64)>;

fn apply(plan: Plan<'_>) {
    for (field, id) in plan { *field = json!(id); }
}

fn pointer_token(s: &str) -> String {
    s.replace('~', "~0").replace('/', "~1")
}

fn shifts<'a>(mesh: &'a mut Value, base: usize, local: Option<usize>) -> Result<Plan<'a>, ReadError> {
    let checked = local.is_some();
    let mut changes = Vec::new();
    if checked && mesh.get("extensions").is_some() {
        return Err(ReadError::Unsupported("mesh extensions".into()));
    }
    let primitives = mesh.get_mut("primitives").and_then(Value::as_array_mut)
        .filter(|p| !checked || !p.is_empty())
        .ok_or_else(|| invalid("/primitives", "expected mesh primitives"))?;
    for (i, primitive) in primitives.iter_mut().enumerate() {
        if checked && primitive.get("extensions").is_some() {
            return Err(ReadError::Unsupported(format!("/primitives/{i}/extensions")));
        }
        let mut record = |v: &'a mut Value, target: Option<usize>, name: Option<&str>| {
            let path = || match (target, name) {
                (Some(t), Some(k)) => format!("/primitives/{i}/targets/{t}/{}", pointer_token(k)),
                (None, Some(k)) => format!("/primitives/{i}/attributes/{}", pointer_token(k)),
                _ => format!("/primitives/{i}/indices"),
            };
            let id = v.as_u64().ok_or_else(|| invalid(path(), "expected an unsigned accessor ID"))?;
            if local.is_some_and(|len| id >= len as u64) {
                return Err(invalid(path(), "accessor outside the incoming table"));
            }
            let new = id.checked_add(base as u64).filter(|&n| n <= u32::MAX as u64)
                .ok_or_else(|| invalid(path(), "rebased accessor ID exceeds u32"))?;
            changes.push((v, new));
            Ok(())
        };
        let attrs = || invalid(format!("/primitives/{i}/attributes"), "expected attribute map");
        let fields = primitive.as_object_mut().ok_or_else(attrs)?;
        if !fields.contains_key("attributes") { return Err(attrs()); }
        for (key, field) in fields {
            match key.as_str() {
                "attributes" => {
                    let map = field.as_object_mut().filter(|m| !checked || !m.is_empty()).ok_or_else(attrs)?;
                    for (name, value) in map { record(value, None, Some(name))?; }
                }
                "indices" => record(field, None, None)?,
                "targets" => {
                    let targets = field.as_array_mut().ok_or_else(||
                        invalid(format!("/primitives/{i}/targets"), "expected morph array"))?;
                    for (t, target) in targets.iter_mut().enumerate() {
                        let map = target.as_object_mut().filter(|m| !checked || !m.is_empty())
                            .ok_or_else(|| invalid(format!("/primitives/{i}/targets/{t}"), "expected target attributes"))?;
                        for (name, value) in map { record(value, Some(t), Some(name))?; }
                    }
                }
                _ => (),
            }
        }
    }
    Ok(changes)
}

fn extended(a: &Value) -> bool {
    a.get("extensions").is_some() || a.get("sparse").is_some_and(|s|
                s.get("extensions").is_some() || s["indices"].get("extensions").is_some()
                || s["values"].get("extensions").is_some())
}

use std::collections::HashMap;
use crate::{Accessor, Parsed, scene::{array, index}};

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
            if extended(a) { return Err(ReadError::Unsupported(format!("extended accessor {at}"))); }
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
        for (field, id) in shifts(&mut mesh, 0, None)? {
            *field = json!(self.ids[&(id as usize)]);
        }
        Ok((mesh, bin))
    }
}
