// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Checked rest-position editing. One mesh may contain several primitives.

use std::ops::Range;
use serde_json::{Value, json};
use crate::{Parsed, ReadError, accessor::{laid, number, byte_field}};

type Result<T> = std::result::Result<T, ReadError>;

type Edits<'p> = Vec<(Span, &'p [[f32;3]])>;

struct Span {
    accessor: usize,
    view: usize,
    bytes: Range<usize>,
    stride: usize,
    count: usize,
}

// A pair of disjoint lanes may interleave within the same bufferView.
// Keep a single cursor per span and emit packed attributes as one run.
fn runs<'a>(spans: impl Iterator<Item = &'a Span>) -> impl Iterator<Item = (Range<usize>, usize, Range<usize>)> {
    use std::{cmp::Reverse, collections::BinaryHeap};
    let mut pending: BinaryHeap<_> = spans.enumerate().map(|(i, s)|
        Reverse((s.bytes.start, i, 0, s.stride, s.count))).collect();
    std::iter::from_fn(move || {
        let Reverse((start, i, first, stride, count)) = pending.pop()?;
        let end = if stride == 12 { count } else { first + 1 };
        if end < count { pending.push(Reverse((start + stride, i, end, stride, count))); }
        Some((start..start + (end - first) * 12, i, first..end))
    })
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

/// Minimum and maximum XYZ coordinates for a nonempty finite array.
pub fn bounds(points: &[[f32; 3]]) -> Result<([f32; 3], [f32; 3])> {
    if points.is_empty() || !points.iter().flatten().all(|v| v.is_finite()) {
        return Err(ReadError::Malformed("expected nonempty finite positions".into()));
    }
    let mut low = [f32::INFINITY; 3];
    let mut high = [f32::NEG_INFINITY; 3];
    for point in points {
        for k in 0..3 {
            low[k] = low[k].min(point[k]);
            high[k] = high[k].max(point[k]);
        }
    }
    Ok((low, high))
}

pub(crate) fn decode<'a>(count: usize, get: impl Fn(usize) -> Result<crate::Accessor<'a>>) -> Result<Vec<[f32; 3]>> {
    let checked = |i| {
        let a = get(i)?;
        if !a.has_base() || a.is_sparse() || a.component_type() != 5126 || a.width() != 3 {
            return Err(ReadError::Unsupported("expected dense float32 VEC3 positions".into()));
        }
        if !a.aligned || !a.stride().is_multiple_of(4) {
            return Err(ReadError::Malformed("misaligned positions".into()));
        }
        Ok(a)
    };
    if count == 1 { return collect(&[checked(0)?]); }
    let accessors = (0..count).map(checked).collect::<Result<Vec<_>>>()?;
    collect(&accessors)
}

fn collect(accessors: &[crate::Accessor<'_>]) -> Result<Vec<[f32; 3]>> {
    let total = accessors.iter().fold(0usize, |n, a| n.saturating_add(a.count()));
    crate::budget(total, 12, crate::DEFAULT_DECODE_BYTES)?;
    let mut out = vec![[0.; 3]; total];
    let mut at = 0;
    for a in accessors {
        a.floats(0..a.count(), &mut out[at..at + a.count()])?;
        at += a.count();
    }
    if !out.iter().flatten().all(|v| v.is_finite()) {
        return Err(ReadError::Malformed("nonfinite positions".into()));
    }
    Ok(out)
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
        let count = self.document["meshes"][mesh]["primitives"].as_array().filter(|p| !p.is_empty())
            .ok_or_else(|| ReadError::Malformed("missing mesh or primitives".into()))?.len();
        decode(count, |i| self.attribute(mesh, i, "POSITION"))
    }

    /// Reject edits to shared storage, encoded geometry or data referenced by unhandled extensions.
    /// The caller selects the mesh. All instances of that mesh share the result.
    pub fn check_position_edit(&self, mesh: usize) -> Result<()> {
        self.checked_spans(mesh).map(drop)
    }

    fn checked_spans(&self, mesh:usize) -> Result<Vec<Span>> {
        if self.document.get("extensionsUsed").is_some_and(|v| v.as_array().is_none_or(|a| !a.is_empty()))
            || self.document.get("extensionsRequired").is_some_and(|v| v.as_array().is_none_or(|a| !a.is_empty()))
            || items(&self.document["bufferViews"]).any(|v| v.get("extensions").is_some())
            || items(&self.document["meshes"][mesh]["primitives"]).any(|v| v.get("extensions").is_some()) {
            return Err(ReadError::Unsupported("editing extended geometry".into()));
        }
        let spans = self.position_spans(mesh)?;
        for s in &spans { s.exclusive(&self.document, self.bin().len())?; }
        Ok(spans)
    }

    /// Compare a proposed edit to its source. Allow only positions and their bounds to differ.
    /// All unrelated binary bytes and JSON values must agree, including custom attributes.
    pub fn check_position_changes(&self, edit: &Parsed<'_>, mesh: usize) -> Result<()> {
        let spans = self.checked_spans(mesh)?;
        edit.check_position_edit(mesh)?;
        let changed = || ReadError::Malformed("edit changed data outside the selected rest positions".into());
        if self.bin().len() != edit.bin().len() { return Err(changed()); }
        if !(self.original_json.is_some() && self.original_json == edit.original_json) && self.document() != edit.document() {
            let mut left = self.document().clone();
            let mut right = edit.document().clone();
            for s in &spans {
                for doc in [&mut left, &mut right] {
                    let accessor = doc["accessors"].get_mut(s.accessor).and_then(Value::as_object_mut)
                        .ok_or_else(changed)?;
                    accessor.remove("min");
                    accessor.remove("max");
                }
            }
            if left != right { return Err(changed()); }
        }
        let a = self.bin().whole();
        let b = edit.bin().whole();
        let mut at = 0;
        for (range, _, _) in runs(spans.iter()) {
            if range.start < at || a[at..range.start] != b[at..range.start] { return Err(changed()); }
            at = range.end;
        }
        if a[at..] != b[at..] { return Err(changed()); }
        Ok(())
    }

    fn prepare<'p>(&mut self, mesh: usize, points: &'p [[f32;3]]) -> Result<Edits<'p>> {
        let spans = self.checked_spans(mesh)?;
        let mut edits = Vec::new();
        let mut at = 0;
        for s in spans {
            let end = at + s.count;
            let replacement = points.get(at..end).ok_or_else(|| ReadError::Malformed("wrong position count".into()))?;
            at = end;
            let (min,max) = bounds(replacement)?;
            let bytes = self.bin().at(s.bytes.clone()).ok_or_else(|| ReadError::Malformed("split position view".into()))?;
            let mut low = [f32::INFINITY;3];
            let mut high = [f32::NEG_INFINITY;3];
            let mut different = false;
            for (record,p) in bytes.chunks(s.stride).zip(replacement) {
                for k in 0..3 {
                    let v = f32::from_le_bytes(record[k*4..k*4+4].try_into().unwrap());
                    if !v.is_finite() { return Err(ReadError::Malformed("nonfinite positions".into())); }
                    different |= v.to_bits() != p[k].to_bits();
                    low[k] = low[k].min(v);
                    high[k] = high[k].max(v);
                }
            }
            if !different { continue; }
            self.original = None;
            if (low, high) != (min, max) {
                let a = &mut self.document_mut()["accessors"][s.accessor];
                a["min"] = json!(min);
                a["max"] = json!(max);
            }
            edits.push((s, replacement));
        }
        if at != points.len() {return Err(ReadError::Malformed("wrong position count".into()));}
        Ok(edits)
    }

    /// Replace dense XYZ values without reordering vertices. Reject aliases, nonfinite data
    /// and count changes before writing. Update only bounds whose numeric extrema changed.
    pub fn with_positions(mut self, mesh: usize, points: &[[f32; 3]]) -> Result<Self> {
        for (s, replacement) in self.prepare(mesh, points)? {
            let bytes = &mut self.bin.to_mut()[s.bytes];
            if s.stride == 12 {
                bytes.copy_from_slice(bytemuck::cast_slice(replacement));
            } else {
                for (record, point) in bytes.chunks_mut(s.stride).zip(replacement) {
                    record[..12].copy_from_slice(bytemuck::bytes_of(point));
                }
            }
        }
        Ok(self)
    }

    /// Stream a checked edit to a writer, borrowing the original BIN for a parsed file.
    /// No bytes are emitted until all edits have passed validation. Discard partial output on I/O error.
    /// Use a buffered writer for strided records. Segmented builder data is joined once.
    pub fn write_positions(self, mesh: usize, points: &[[f32;3]], out: &mut impl std::io::Write) -> Result<()> {
        self.emit_positions(mesh,points, |_| Ok(out)).map(drop)
    }

    /// Return the edited GLB in a single allocation for file-backed binary data.
    /// Equivalent to calling [Self::with_positions] and [Self::to_bytes] in succession.
    pub fn positions_to_bytes(self, mesh: usize, points: &[[f32;3]]) -> Result<Vec<u8>> {
        self.emit_positions(mesh,points, |len| Ok(Vec::with_capacity(len)))
    }

    fn emit_positions<W: std::io::Write>(mut self, mesh: usize, points: &[[f32;3]], make: impl FnOnce(usize) -> Result<W>) -> Result<W> {
        let edits = self.prepare(mesh,points)?;
        let io = |e:std::io::Error| ReadError::Io(e.to_string());
        if let Some(data) = self.original {
            let mut out = make(data.len())?;
            out.write_all(data).map_err(io)?;
            return Ok(out);
        }
        let json = self.json_text()?;
        let source = self.bin().whole();
        let mut out = make(crate::glb::length(json.len(), source.len()).map_err(io)?)?;
        let mut start = 0;
        let mut ordered = runs(edits.iter().map(|(s, _)| s));
        let mut done = false;
        let pieces = std::iter::from_fn(|| {
            if done { return None; }
            if let Some((bytes, i, points)) = ordered.next() {
                let prefix = &source[start..bytes.start];
                start = bytes.end;
                Some([prefix, bytemuck::cast_slice(&edits[i].1[points])])
            } else {
                done = true;
                Some([&source[start..], &[]])
            }
        });
        crate::glb::write(&mut out, &json, source.len(), pieces.flatten()).map_err(io)?;
        Ok(out)
    }
}
