// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Core accessor references and logical counts. Neither walk reads the BIN.

use crate::{Result, invalid, model::document::{array,index}};
use serde_json::Value;

/// One core reference to an accessor. Semantics include custom attribute names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccessorRole<'a> {
    /// Vertex attribute or morph delta.
    Attribute {
        /// True for a target attribute.
        morph: bool,
        /// Attribute key as stored in the primitive.
        semantic: &'a str,
    },
    /// Index stream with the primitive mode (defaults to triangles).
    Indices(u64),
    /// Inverse bind matrices.
    Bind,
    /// Animation sampler input or output.
    Animation,
}

/// Visit every core reference, including repeated uses, without decoding rows.
/// Reject malformed tables, invalid IDs and extended primitives. Extension-defined
/// references are outside the walk. The first callback error stops traversal.
///
/// ```
/// let doc = serde_json::json!({"accessors":[{}],"skins":[{"inverseBindMatrices":0}]});
/// inlay::accessor_uses(&doc, |id, role| {
///     assert_eq!((id, role), (0, inlay::AccessorRole::Bind));
///     Ok(())
/// })?;
/// # Ok::<(), inlay::ReadError>(())
/// ```
pub fn accessor_uses<'a>(doc: &'a Value, mut visit: impl FnMut(usize, AccessorRole<'a>) -> Result<()>) -> Result<()> {
    let count = array(doc, "accessors")?.len();
    let mut mark = |v: &Value, role| visit(index(v, count, "/accessors")?, role);
    for m in array(doc, "meshes")? {
        for p in array(m, "primitives")? {
            if p.get("extensions").is_some() { return Err(invalid("/primitives","extended geometry")); }
            if let Some(v) = p.get("indices") {
                mark(v, AccessorRole::Indices(u64::from(super::scene::primitive_mode(p)?)))?;
            }
            for (i, block) in std::iter::once(&p["attributes"]).chain(array(p,"targets")?).enumerate() {
                for (key, v) in block.as_object().ok_or_else(|| invalid("/attributes","expected object"))? {
                    mark(v, AccessorRole::Attribute { morph: i != 0, semantic: key })?;
                }
            }
        }
    }
    for (i, a) in array(doc, "animations")?.iter().enumerate() {
        for s in crate::model::Clip::new(i, a).samplers()? {
            for k in ["input","output"] { mark(&s[k], AccessorRole::Animation)?; }
        }
    }
    for s in array(doc, "skins")? {
        if let Some(id) = s.get("inverseBindMatrices") { mark(id, AccessorRole::Bind)?; }
    }
    Ok(())
}

/// Logical geometry for one primitive of one mesh instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrimitiveCounts {
    /// POSITION rows.
    pub vertices: u64,
    /// Index count or, for unindexed primitives, vertex count.
    pub corners: u64,
    /// Base attribute streams, including POSITION.
    pub attributes: u64,
    /// Morph target slots.
    pub targets: u64,
}

/// Visit each primitive once per referencing node, including nodes outside the active scene.
/// Counts an explicitly empty index stream as zero corners for legacy input.
/// Checks mesh IDs, POSITION and index counts. Does not validate geometry or read the BIN.
/// Stop at the first error. Use checked arithmetic in the callback to bound materialization.
///
/// ```
/// # fn total(doc: &serde_json::Value) -> Result<u64, inlay::ReadError> {
/// let mut corners = 0u64;
/// inlay::instance_counts(doc, |p| {
///     corners = corners.saturating_add(p.corners);
///     Ok(())
/// })?;
/// # Ok(corners) }
/// ```
pub fn instance_counts(doc: &Value, mut visit: impl FnMut(PrimitiveCounts) -> Result<()>) -> Result<()> {
    let meshes = array(doc, "meshes")?;
    let accessors = array(doc, "accessors")?;
    let count = |id: &Value| accessors[index(id, accessors.len(), "/accessors")?]["count"].as_u64()
        .filter(|&n| n <= u32::MAX as u64).ok_or_else(|| invalid("/accessors", "expected u32 count"));
    for (i, node) in array(doc, "nodes")?.iter().enumerate() {
        let Some(id) = node.get("mesh") else { continue };
        let mesh = &meshes[index(id, meshes.len(), format_args!("/nodes/{i}/mesh"))?];
        let parts = array(mesh, "primitives")?;
        if parts.is_empty() { return Err(invalid("/meshes", "missing primitives")); }
        for p in parts {
            let attrs = p["attributes"].as_object().ok_or_else(|| invalid("/attributes", "expected object"))?;
            let vertices = count(&p["attributes"]["POSITION"])?;
            if vertices == 0 { return Err(invalid("/accessors", "empty POSITION")); }
            visit(PrimitiveCounts {
                vertices,
                corners: p.get("indices").map(count).transpose()?.unwrap_or(vertices),
                attributes: attrs.len() as u64,
                targets: array(p, "targets")?.len() as u64,
            })?;
        }
    }
    Ok(())
}
