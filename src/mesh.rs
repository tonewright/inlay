// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{Bin,ReadError,invalid};
use serde_json::{Value,json};

impl<'a> Bin<'a> {
    /// Append a mesh-local builder and shift its core accessor references in one operation.
    /// On error both `self` and `mesh` are unchanged. The incoming builder is consumed.
    /// Rejects mesh and primitive extensions. Materials and extras remain caller-owned.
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
/// Use [Bin::append_mesh] to check incoming references against the local table.
pub fn rebase(mesh: &mut Value, base: usize) -> Result<(), ReadError> {
    apply(shifts(mesh,base,None)?);
    Ok(())
}

fn apply(plan: Vec<(&mut Value,u64)>) {
    for (field,id) in plan { *field = json!(id); }
}

fn shifts<'a>(mesh: &'a mut Value, base: usize, local: Option<usize>) -> Result<Vec<(&'a mut Value,u64)>, ReadError> {
    let bad = || invalid("/meshes/primitives", "invalid accessor reference or offset");
    let mut changes = Vec::new();
    let mut record = |v: &'a mut Value| -> Result<(),ReadError> {
        let id = v.as_u64().ok_or_else(bad)?;
        if local.is_some_and(|len| id >= len as u64) {return Err(bad());}
        let new = id.checked_add(base as u64).filter(|&n|n<=u32::MAX as u64).ok_or_else(bad)?;
        changes.push((v,new));
        Ok(())
    };
    if local.is_some() && mesh.get("extensions").is_some() {return Err(ReadError::Unsupported("mesh extensions".into()));}
    let primitives = mesh.get_mut("primitives").and_then(Value::as_array_mut).ok_or_else(bad)?;
    if local.is_some() && primitives.is_empty() {return Err(bad());}
    for primitive in primitives {
        if primitive.get("attributes").is_none() {return Err(bad());}
        for (key,field) in primitive.as_object_mut().ok_or_else(bad)? {
            match key.as_str() {
                "attributes" => {
                    let attrs = field.as_object_mut().ok_or_else(bad)?;
                    if local.is_some() && attrs.is_empty() {return Err(bad());}
                    for v in attrs.values_mut() { record(v)?; }
                }
                "indices" => record(field)?,
                "targets" => for target in field.as_array_mut().ok_or_else(bad)? {
                    for v in target.as_object_mut().ok_or_else(bad)?.values_mut() { record(v)?; }
                },
                "extensions" if local.is_some() => return Err(ReadError::Unsupported("primitive extensions".into())),
                _ => (),
            }
        }
    }
    Ok(changes)
}
