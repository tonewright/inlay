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
            if a.get("extensions").is_some() || a.get("sparse").is_some_and(|s|
                s.get("extensions").is_some() || s["indices"].get("extensions").is_some()
                || s["values"].get("extensions").is_some()) {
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
