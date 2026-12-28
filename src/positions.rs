// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Checked rest-position editing. One mesh may contain several primitives.

use crate::format::{FLOAT, F32_VEC3_BYTES};
use std::{io::{self, Write}, ops::Range};
use serde_json::{Value, json};
use crate::{Parsed, ReadError, accessor::{laid, number, byte_field}};

type Result<T> = std::result::Result<T, ReadError>;

type Edits<'p> = Vec<(Span, &'p [[f32;3]])>;

use crate::lane::{Span, editable};

// A pair of disjoint lanes may interleave within the same bufferView.
// Keep a single cursor per span and emit packed attributes as one run.
fn runs<'a>(spans: impl Iterator<Item = &'a Span>) -> impl Iterator<Item = (Range<usize>, usize, Range<usize>)> {
    use std::{cmp::Reverse, collections::BinaryHeap};
    let mut pending: BinaryHeap<_> = spans.enumerate().map(|(i, s)|
        Reverse((s.bytes.start, i, 0, s.stride, s.count))).collect();
    std::iter::from_fn(move || {
        let Reverse((start, i, first, stride, count)) = pending.pop()?;
        let end = if stride == F32_VEC3_BYTES { count } else { first + 1 };
        if end < count { pending.push(Reverse((start + stride, i, end, stride, count))); }
        Some((start..start + (end - first) * F32_VEC3_BYTES, i, first..end))
    })
}

fn same_metadata(left: &Value, right: &Value, spans: &[Span]) -> bool {
    let (Some(a),Some(b)) = (left.as_object(),right.as_object()) else {return false};
    if a.len()!=b.len() || a.iter().any(|(k,v)| k!="accessors" && b.get(k)!=Some(v)) {return false;}
    let (Some(a),Some(b)) = (left["accessors"].as_array(),right["accessors"].as_array()) else {return false};
    if a.len()!=b.len() {return false;}
    let allowed: std::collections::BTreeSet<_> = spans.iter().map(|s|s.accessor).collect();
    a.iter().zip(b).enumerate().all(|(id,(x,y))| {
        if !allowed.contains(&id) {return x==y;}
        let (Some(x),Some(y)) = (x.as_object(),y.as_object()) else {return false};
        let same = |k:&str| k=="min" || k=="max" || x.get(k)==y.get(k);
        x.keys().chain(y.keys()).all(|k|same(k))
    })
}

impl Span {
    fn resolve(doc: &Value, bin: usize, accessor: usize) -> Result<Self> {
        let a = &doc["accessors"][accessor];
        if a["componentType"] != FLOAT || a["type"] != "VEC3" || a.get("sparse").is_some()
            || a.get("normalized").is_some_and(|x| x != false) {
            return Err(ReadError::Unsupported("expected dense float32 VEC3 positions".into()));
        }
        let count = number(&a["count"], "vertex count")?;
        let view = number(&a["bufferView"], "position view")?;
        let (bytes, stride) = laid(doc, bin, view, byte_field(a, "byteOffset")?, count, F32_VEC3_BYTES)?;
        if count == 0 || !bytes.start.is_multiple_of(4) || !stride.is_multiple_of(4) {
            return Err(ReadError::Malformed("empty or misaligned positions".into()));
        }
        Ok(Self { accessor, view, bytes, stride, count })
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
        if !a.has_base() || a.is_sparse() || a.component_type() != FLOAT || a.width() != 3 {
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
    crate::budget(total, F32_VEC3_BYTES, accessors[0].limit)?;

    let mut out: Vec<[f32;3]> = Vec::with_capacity(total);
    for a in accessors {
        if a.stride() == F32_VEC3_BYTES && let Ok(rows) = bytemuck::try_cast_slice::<u8,[f32;3]>(a.bytes) {
            out.extend_from_slice(rows);
        } else {
            out.extend(a.bytes.chunks(a.stride()).map(|r| bytemuck::pod_read_unaligned::<[f32;3]>(&r[..F32_VEC3_BYTES])));
        }
    }
    if out.iter().flatten().fold(false, |bad,v| bad | !v.is_finite()) {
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
        editable(&self.document, Some(mesh))?;
        let spans = self.position_spans(mesh)?;
        if let [span] = &spans[..] {
            span.exclusive(F32_VEC3_BYTES, "position", &self.document, self.bin().len())?;
        } else {
            let storage = crate::lane::Exclusive::new(&self.document, self.bin().len())?;
            for span in &spans { storage.check(span, F32_VEC3_BYTES, "position", &self.document)?; }
        }
        Ok(spans)
    }

    /// Compare a proposed edit to its source. Allow only positions and their bounds to differ.
    /// All unrelated binary bytes and JSON values must agree, including custom attributes.
    pub fn check_position_changes(&self, edit: &Parsed<'_>, mesh: usize) -> Result<()> {
        let spans = self.checked_spans(mesh)?;
        let changed = || ReadError::Malformed("edit changed data outside the selected rest positions".into());
        if self.bin().len() != edit.bin().len() { return Err(changed()); }
        if !(self.original_json.is_some() && self.original_json == edit.original_json) && self.document() != edit.document()
            && !same_metadata(self.document(),edit.document(),&spans) {
            return Err(changed());
        }
        let mut a = Cursor::new(self.bin().runs());
        let mut b = Cursor::new(edit.bin().runs());
        if let [s] = spans.as_slice()
            && let (Some(x),Some(y)) = (self.bin().at(s.bytes.clone()),edit.bin().at(s.bytes.clone())) {
            let gaps = s.stride - F32_VEC3_BYTES;
            if !a.equal(&mut b, 0..s.bytes.start)
                || (gaps != 0 && x[F32_VEC3_BYTES..].chunks_exact(s.stride).zip(y[F32_VEC3_BYTES..].chunks_exact(s.stride))
                    .any(|(x,y)| x[..gaps]!=y[..gaps]))
                || !a.equal(&mut b,s.bytes.end..self.bin().len()) {return Err(changed());}
            return Ok(());
        }
        let mut at = 0;
        for (range, _, _) in runs(spans.iter()) {
            if range.start < at || !a.equal(&mut b, at..range.start) { return Err(changed()); }
            at = range.end;
        }
        if !a.equal(&mut b, at..self.bin().len()) { return Err(changed()); }
        Ok(())
    }

    fn prepare<'p>(&mut self, mesh: usize, points: &'p [[f32;3]]) -> Result<Edits<'p>> {
        let spans = self.checked_spans(mesh)?;
        let mut edits = Vec::new();
        let mut at = 0;
        for mut s in spans {
            let end = at + s.count;
            let replacement = points.get(at..end).ok_or_else(|| ReadError::Malformed("wrong position count".into()))?;
            at = end;
            let bytes = self.bin().at(s.bytes.clone()).ok_or_else(|| ReadError::Malformed("split position view".into()))?;
            let (mut first, mut last) = (s.count, 0);
            let mut low = [f32::INFINITY; 3];
            let mut high = [f32::NEG_INFINITY; 3];
            let mut min = low;
            let mut max = high;
            let mut invalid = false;
            for (i, (record, p)) in bytes.chunks(s.stride).zip(replacement).enumerate() {
                let v = bytemuck::pod_read_unaligned::<[f32; 3]>(&record[..F32_VEC3_BYTES]);
                if v.map(f32::to_bits) != p.map(f32::to_bits) {
                    first = first.min(i);
                    last = i + 1;
                }
                for k in 0..3 {
                    invalid |= !v[k].is_finite() | !p[k].is_finite();
                    if v[k] < low[k] { low[k] = v[k]; }
                    if v[k] > high[k] { high[k] = v[k]; }
                    if p[k] < min[k] { min[k] = p[k]; }
                    if p[k] > max[k] { max[k] = p[k]; }
                }
            }
            if invalid { return Err(ReadError::Malformed("nonfinite positions".into())); }
            if last == 0 { continue; }
            self.original = None;
            if (low, high) != (min, max) {
                let a = &mut self.document_mut()["accessors"][s.accessor];
                a["min"] = json!(min);
                a["max"] = json!(max);
            }
            s.bytes.end = s.bytes.start + (last - 1) * s.stride + F32_VEC3_BYTES;
            s.bytes.start += first * s.stride;
            s.count = last - first;
            edits.push((s, &replacement[first..last]));
        }
        if at != points.len() {return Err(ReadError::Malformed("wrong position count".into()));}
        Ok(edits)
    }

    /// Replace dense XYZ values without reordering vertices. Reject aliases, nonfinite data
    /// and count changes before writing. Update only bounds whose numeric extrema changed.
    pub fn with_positions(mut self, mesh: usize, points: &[[f32; 3]]) -> Result<Self> {
        for (s, replacement) in self.prepare(mesh, points)? {
            let bytes = &mut self.bin.to_mut()[s.bytes];
            if s.stride == F32_VEC3_BYTES {
                bytes.copy_from_slice(bytemuck::cast_slice(replacement));
            } else {
                for (record, point) in bytes.chunks_mut(s.stride).zip(replacement) {
                    record[..F32_VEC3_BYTES].copy_from_slice(bytemuck::bytes_of(point));
                }
            }
        }
        Ok(self)
    }

    /// Stream a checked edit to a writer, borrowing the original BIN for a parsed file.
    /// No bytes are emitted until all edits have passed validation. Discard partial output on I/O error.
    /// Strided edits use bounded scratch space. Segmented data streams directly, including padding.
    pub fn write_positions(self, mesh: usize, points: &[[f32;3]], out: &mut impl std::io::Write) -> Result<()> {
        self.emit_positions(mesh,points, |_| Ok(out)).map(drop)
    }

    /// Return the edited GLB in a single allocation for file-backed binary data.
    /// Equivalent to calling [Self::with_positions] and [Self::to_bytes] in succession.
    pub fn positions_to_bytes(self, mesh: usize, points: &[[f32;3]]) -> Result<Vec<u8>> {
        self.emit_positions(mesh,points, |len| Ok(Vec::with_capacity(len)))
    }

    fn emit_positions<W: std::io::Write>(mut self, mesh: usize, points: &[[f32;3]], make: impl FnOnce(usize) -> Result<W>) -> Result<W> {
        let mut edits = self.prepare(mesh,points)?;
        if let Some(data) = self.original {
            let mut out = make(data.len())?;
            out.write_all(data)?;
            return Ok(out);
        }
        let json = self.json_text()?;
        let source = self.bin();
        let mut out = make(crate::glb::length(json.len(), source.len())?)?;
        edits.sort_unstable_by_key(|(span, _)| span.bytes.start);
        crate::glb::write_payload(&mut out, &json, source.len(), |out| {
            write_edits(out, source, &edits)
        })?;
        Ok(out)
    }
}

struct Cursor<'a, I> {
    runs: I,
    current: &'a [u8],
    end: usize,
}

impl<'a, I: Iterator<Item=&'a [u8]>> Cursor<'a, I> {
    fn new(runs: I) -> Self {
        Self { runs, current: &[], end: 0 }
    }

    fn from(&mut self, at: usize) -> &[u8] {
        while self.end <= at {
            let Some(run) = self.runs.next() else { return &[] };
            self.current = run;
            self.end += run.len();
        }
        &self.current[self.current.len() - (self.end - at)..]
    }

    fn equal(&mut self, other: &mut Self, range: Range<usize>) -> bool {
        let mut at = range.start;
        while at < range.end {
            let a = self.from(at);
            let b = other.from(at);
            let n = a.len().min(b.len()).min(range.end - at);
            if n == 0 || a[..n] != b[..n] { return false; }
            at += n;
        }
        true
    }
}

fn write_edits(out: &mut impl Write, source: crate::Chunk<'_>, edits: &Edits<'_>) -> io::Result<()> {
    let mut scratch = Vec::new();
    let mut rest = edits.as_slice();
    let mut base = 0;
    for run in source.runs() {
        let mut at = 0;
        while let Some((span, points)) = rest.first() {
            if span.bytes.start >= base + run.len() { break; }
            let start = span.bytes.start;
            let mut end = span.bytes.end;
            let mut n = 1;
            while n < rest.len() && rest[n].0.bytes.start < end {
                end = end.max(rest[n].0.bytes.end);
                n += 1;
            }
            out.write_all(&run[at..start-base])?;
            if n == 1 && (span.stride == F32_VEC3_BYTES || span.count == 1) {
                out.write_all(bytemuck::cast_slice(points))?;
            } else {
                write_strided(out, run, base, &rest[..n], start..end, &mut scratch)?;
            }
            rest = &rest[n..];
            at = end - base;
        }
        out.write_all(&run[at..])?;
        base += run.len();
    }
    Ok(())
}

fn write_strided(out: &mut impl Write, source: &[u8], base: usize, edits: &[(Span, &[[f32; 3]])],
    range: Range<usize>, scratch: &mut Vec<u8>) -> io::Result<()> {
    const BLOCK: usize = 32 * 1024;
    let stride = edits[0].0.stride;
    let block = BLOCK / stride * stride;
    scratch.clear();
    scratch.reserve(block.min(range.len()));
    let mut start = range.start;
    while start < range.end {
        let mut end = start.saturating_add(block).min(range.end);
        // Different lanes can start in different rows. Never split one XYZ across blocks.
        for (s, _) in edits {
            if s.bytes.start < end && end < s.bytes.end {
                let tail = (end - s.bytes.start) % stride;
                if tail < F32_VEC3_BYTES { end -= tail; }
            }
        }
        scratch.clear();
        scratch.extend_from_slice(&source[start-base..end-base]);
        for (s, points) in edits {
            if s.bytes.end <= start || s.bytes.start >= end { continue; }
            let first = start.saturating_sub(s.bytes.start).div_ceil(stride);
            let offset = s.bytes.start + first * stride - start;
            if offset >= scratch.len() { continue; }
            for (row, p) in scratch[offset..].chunks_mut(stride).zip(&points[first..]) {
                row[..F32_VEC3_BYTES].copy_from_slice(bytemuck::bytes_of(p));
            }
        }
        out.write_all(scratch)?;
        start = end;
    }
    Ok(())
}
