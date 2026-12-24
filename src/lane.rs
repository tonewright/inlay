// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Exclusive storage checks for dense attribute edits.

use std::ops::Range;
use serde_json::Value;
use crate::{ReadError, accessor::{number, byte_field}};
type Result<T> = std::result::Result<T, ReadError>;

pub(crate) struct Span {
    pub(crate) accessor: usize,
    pub(crate) view: usize,
    pub(crate) bytes: Range<usize>,
    pub(crate) stride: usize,
    pub(crate) count: usize,
}

fn items(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

fn refers(v: &Value, id: usize) -> bool {
    v.as_u64() == Some(id as u64)
}

fn references(doc: &Value, id: usize) -> usize {
    let count = |map: &Value| map.as_object().into_iter().flat_map(|m| m.values()).filter(|v| refers(v, id)).count();
    let mut uses = 0;
    for m in items(&doc["meshes"]) {
        for p in items(&m["primitives"]) {
            uses += count(&p["attributes"]) + usize::from(refers(&p["indices"], id));
            uses += items(&p["targets"]).map(count).sum::<usize>();
        }
    }
    uses += items(&doc["skins"]).filter(|s| refers(&s["inverseBindMatrices"], id)).count();
    for a in items(&doc["animations"]) {
        for s in items(&a["samplers"]) {
            uses += usize::from(refers(&s["input"], id)) + usize::from(refers(&s["output"], id));
        }
    }
    uses
}

impl Span {
    pub(crate) fn exclusive(&self, size: usize, subject: &str, doc: &Value, bin: usize) -> Result<()> {
        let alias = || ReadError::Unsupported(format!("shared {subject} storage"));
        if references(doc, self.accessor) != 1 || items(&doc["images"]).any(|i| refers(&i["bufferView"], self.view)) {
            return Err(alias());
        }
        for (i, v) in items(&doc["bufferViews"]).enumerate() {
            if i == self.view { continue; }
            let len = number(&v["byteLength"], "view length")?;
            let (other, _) = crate::accessor::span(doc, bin, i, 0, len)?;
            if other.start < self.bytes.end && other.end > self.bytes.start { return Err(alias()); }
        }
        for (i, a) in items(&doc["accessors"]).enumerate() {
            if ["indices", "values"].iter().any(|k| refers(&a["sparse"][*k]["bufferView"], self.view)) {
                return Err(alias());
            }
            if i == self.accessor || !refers(&a["bufferView"], self.view) { continue; }
            // Disjoint lanes in a single interleaved record may share a view.
            let view = &doc["bufferViews"][self.view];
            if view.get("byteStride").is_none() { return Err(alias()); }
            let pos = byte_field(&doc["accessors"][self.accessor], "byteOffset")? % self.stride;
            let other = byte_field(a, "byteOffset")? % self.stride;
            let width = crate::accessor::element_size(a)?;
            if pos + size > self.stride || other + width > self.stride
                || (other < pos + size && pos < other + width) { return Err(alias()); }
        }
        Ok(())
    }
}

pub(crate) fn editable(doc: &Value, mesh: Option<usize>) -> Result<()> {
    if doc.get("extensionsUsed").is_some_and(|v| v.as_array().is_none_or(|a| !a.is_empty()))
        || doc.get("extensionsRequired").is_some_and(|v| v.as_array().is_none_or(|a| !a.is_empty()))
        || items(&doc["bufferViews"]).any(|v| v.get("extensions").is_some())
        || mesh.is_some_and(|m| items(&doc["meshes"][m]["primitives"]).any(|v| v.get("extensions").is_some())) {
        return Err(ReadError::Unsupported("editing extended geometry".into()));
    }
    Ok(())
}
