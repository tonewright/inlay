// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Checked rest-position editing. One mesh may contain several primitives.

use std::ops::Range;
use serde_json::{Value, json};
use crate::{Parsed, ReadError, accessor::{laid, number, byte_field}};

type Result<T> = std::result::Result<T, ReadError>;

struct Span {
    accessor: usize,
    view: usize,
    bytes: Range<usize>,
    stride: usize,
    count: usize,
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

fn alias() -> ReadError {
    ReadError::Unsupported("shared position storage".into())
}

impl Span {
    fn resolve(doc: &Value, bin: usize, accessor: usize) -> Result<Self> {
        let a = &doc["accessors"][accessor];
        if a["componentType"] != 5126 || a["type"] != "VEC3" || a.get("sparse").is_some()
            || a.get("normalized").is_some_and(|x| x != false) {
            return Err(ReadError::Unsupported("expected dense float32 VEC3 positions".into()));
        }
        let count = number(&a["count"], "vertex count")?;
        let view = number(&a["bufferView"], "position view")?;
        let (bytes, stride) = laid(doc, bin, view, byte_field(a, "byteOffset")?, count, 12)?;
        if count == 0 || !bytes.start.is_multiple_of(4) || !stride.is_multiple_of(4) {
            return Err(ReadError::Malformed("empty or misaligned positions".into()));
        }
        Ok(Self { accessor, view, bytes, stride, count })
    }

    fn exclusive(&self, doc: &Value, bin: usize) -> Result<()> {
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
            if pos + 12 > self.stride || other + width > self.stride
                || (other < pos + 12 && pos < other + width) { return Err(alias()); }
        }
        Ok(())
    }
}

fn bounds(points: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    let mut low = [f32::INFINITY; 3];
    let mut high = [f32::NEG_INFINITY; 3];
    for point in points {
        for k in 0..3 {
            low[k] = low[k].min(point[k]);
            high[k] = high[k].max(point[k]);
        }
    }
    (low, high)
}

impl<'a> Parsed<'a> {
    fn position_spans(&self, mesh: usize) -> Result<Vec<Span>> {
        let primitives = self.document["meshes"][mesh]["primitives"].as_array().filter(|p| !p.is_empty())
            .ok_or_else(|| ReadError::Malformed("missing mesh or primitives".into()))?;
        primitives.iter().map(|p| {
            let at = number(&p["attributes"]["POSITION"], "POSITION accessor")?;
            Span::resolve(&self.document, self.bin().len(), at)
        }).collect()
    }

    /// Dense, finite XYZ values in mesh-local units, in primitive order.
    pub fn positions(&self, mesh: usize) -> Result<Vec<[f32; 3]>> {
        let mut out = Vec::new();
        for s in self.position_spans(mesh)? {
            let start = out.len();
            out.resize(start + s.count, [0.0; 3]);
            self.accessor(s.accessor)?.floats(0..s.count, &mut out[start..])?;
        }
        if !out.iter().flatten().all(|v| v.is_finite()) {
            return Err(ReadError::Malformed("nonfinite positions".into()));
        }
        Ok(out)
    }

    /// Reject edits to shared storage, encoded geometry or data referenced by unhandled extensions.
    /// The caller selects the mesh. All instances of that mesh share the result.
    pub fn check_position_edit(&self, mesh: usize) -> Result<()> {
        if self.document.get("extensionsUsed").is_some_and(|v| v.as_array().is_none_or(|a| !a.is_empty()))
            || self.document.get("extensionsRequired").is_some_and(|v| v.as_array().is_none_or(|a| !a.is_empty()))
            || items(&self.document["bufferViews"]).any(|v| v.get("extensions").is_some())
            || items(&self.document["meshes"][mesh]["primitives"]).any(|v| v.get("extensions").is_some()) {
            return Err(ReadError::Unsupported("editing extended geometry".into()));
        }
        for s in self.position_spans(mesh)? { s.exclusive(&self.document, self.bin().len())?; }
        Ok(())
    }

    /// Compare a proposed edit to its source. Allow only positions and their bounds to differ.
    /// All unrelated binary bytes and JSON values must agree, including custom attributes.
    pub fn check_position_changes(&self, edit: &Parsed<'_>, mesh: usize) -> Result<()> {
        self.check_position_edit(mesh)?;
        edit.check_position_edit(mesh)?;
        let mut left = self.document().clone();
        let mut right = edit.document().clone();
        let mut spans = self.position_spans(mesh)?;
        for s in &spans {
            for doc in [&mut left, &mut right] {
                let accessor = doc["accessors"].get_mut(s.accessor).and_then(Value::as_object_mut)
                    .ok_or_else(|| ReadError::Malformed("position accessor changed".into()))?;
                accessor.remove("min");
                accessor.remove("max");
            }
        }
        let changed = || ReadError::Malformed("edit changed data outside the selected rest positions".into());
        if left != right || self.bin().len() != edit.bin().len() { return Err(changed()); }
        let a = self.bin().whole();
        let b = edit.bin().whole();
        spans.sort_by_key(|s| s.bytes.start);
        let mut at = 0;
        for s in spans {
            for i in 0..s.count {
                let start = s.bytes.start + i * s.stride;
                if start < at || a[at..start] != b[at..start] { return Err(changed()); }
                at = start + 12;
            }
        }
        if a[at..] != b[at..] { return Err(changed()); }
        Ok(())
    }

    /// Replace dense XYZ values without reordering vertices. Reject aliases, nonfinite data
    /// and count changes before writing. Update only bounds whose numeric extrema changed.
    pub fn with_positions(mut self, mesh: usize, points: &[[f32; 3]]) -> Result<Self> {
        self.check_position_edit(mesh)?;
        let spans = self.position_spans(mesh)?;
        if spans.iter().map(|s| s.count).sum::<usize>() != points.len()
            || !points.iter().flatten().all(|v| v.is_finite()) {
            return Err(ReadError::Malformed("invalid replacement positions".into()));
        }
        let before = self.positions(mesh)?;
        if before == points { return Ok(self); }
        self.original = None;
        let mut at = 0;
        for s in spans {
            let next = at + s.count;
            let replacement = &points[at..next];
            let (min, max) = bounds(replacement);
            if bounds(&before[at..next]) != (min, max) {
                let a = &mut self.document_mut()["accessors"][s.accessor];
                a["min"] = json!(min);
                a["max"] = json!(max);
            }
            for (record, point) in self.bin.to_mut()[s.bytes].chunks_mut(s.stride).zip(replacement) {
                for (field, value) in record[..12].chunks_exact_mut(4).zip(point) {
                    field.copy_from_slice(&value.to_le_bytes());
                }
            }
            at = next;
        }
        Ok(self)
    }
}
