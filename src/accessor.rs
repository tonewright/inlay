// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Accessors: where an attribute's elements sit in the binary chunk, and their
//! decode into floats or integers, with a fast path for the tightly packed
//! floats every exporter writes for positions, normals and UVs.

use std::ops::Range;

use serde_json::Value;

use super::{Chunk, ReadError};

const BYTE: u64 = 5120;
const UNSIGNED_BYTE: u64 = 5121;
const SHORT: u64 = 5122;
const UNSIGNED_SHORT: u64 = 5123;
const UNSIGNED_INT: u64 = 5125;
const FLOAT: u64 = 5126;

/// One accessor, resolved against the binary chunk.
pub struct Accessor<'a> {
    count: usize,
    width: usize,
    component: u64,
    normalized: bool,
    bytes: &'a [u8],
    stride: usize,
    sparse: Option<Sparse<'a>>,
}

struct Sparse<'a> {
    count: usize,
    indices: &'a [u8],
    index_component: u64,
    values: &'a [u8],
}

pub(crate) fn size_of(component: u64) -> Result<usize, ReadError> {
    Ok(match component {
        BYTE | UNSIGNED_BYTE => 1,
        SHORT | UNSIGNED_SHORT => 2,
        UNSIGNED_INT | FLOAT => 4,
        other => return Err(ReadError::Malformed(format!("component type {other}"))),
    })
}

pub(crate) fn width_of(kind: &str) -> Result<usize, ReadError> {
    Ok(match kind {
        "SCALAR" => 1,
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" => 4,
        "MAT4" => 16,
        other => return Err(ReadError::Malformed(format!("accessor type {other}"))),
    })
}

pub(crate) fn number(v: &Value, what: &str) -> Result<usize, ReadError> {
    v.as_u64().and_then(|n| usize::try_from(n).ok()).ok_or_else(|| ReadError::Malformed(format!("{what} is not a number")))
}

pub(crate) fn byte_field(value: &Value, key: &str) -> Result<usize, ReadError> {
    value.get(key).map_or(Ok(0), |v| number(v, key))
}

pub(crate) fn element_size(a: &Value) -> Result<usize, ReadError> {
    Ok(size_of(a["componentType"].as_u64().unwrap_or(0))? * width_of(a["type"].as_str().unwrap_or(""))?)
}

fn bytes_of(count: usize, element: usize, room: usize, what: &str) -> Result<usize, ReadError> {
    match count.checked_mul(element) {
        Some(bytes) if bytes <= room => Ok(bytes),
        _ => Err(ReadError::Malformed(format!("{what} {count} of {element} bytes is more than the {room} bytes of the binary chunk"))),
    }
}

pub(crate) fn span(document: &Value, bin: usize, view: usize, offset: usize, length: usize) -> Result<(Range<usize>, usize), ReadError> {
    let v = document["bufferViews"].get(view).ok_or_else(|| ReadError::Malformed(format!("buffer view {view}")))?;
    if byte_field(v, "buffer")? != 0 {
        return Err(ReadError::Unsupported("a buffer other than the binary chunk".into()));
    }
    let start = byte_field(v, "byteOffset")?;
    let size = number(&v["byteLength"], "byteLength")?;
    let stride = byte_field(v, "byteStride")?;
    let declared = match document.get("buffers") {
        None => bin,
        Some(buffers) => number(&buffers[0]["byteLength"], "buffer length")?.min(bin),
    };
    if stride > 252 || (v.get("byteStride").is_some() && (stride < 4 || !stride.is_multiple_of(4))) {
        return Err(ReadError::Malformed("invalid byte stride".into()));
    }
    if start.checked_add(size).is_none_or(|end| end > declared) || offset.checked_add(length).is_none_or(|end| end > size) {
        return Err(ReadError::Malformed(format!("buffer view {view} runs past its data")));
    }
    Ok((start + offset..start + offset + length, stride))
}

fn view_bytes<'a>(document: &Value, bin: Chunk<'a>, view: usize, offset: usize, length: usize) -> Result<(&'a [u8], usize), ReadError> {
    let (at, stride) = span(document, bin.len(), view, offset, length)?;
    Ok((held(bin, view, at)?, stride))
}

fn held(bin: Chunk<'_>, view: usize, at: Range<usize>) -> Result<&[u8], ReadError> {
    bin.at(at).ok_or_else(|| ReadError::Malformed(format!("buffer view {view} lies across two pieces of its data")))
}

pub(crate) fn laid(document: &Value, bin: usize, view: usize, offset: usize, count: usize, element: usize) -> Result<(Range<usize>, usize), ReadError> {
    let (_, declared) = span(document, bin, view, 0, 0)?;
    let stride = if declared == 0 { element } else { declared };
    if stride < element {
        return Err(ReadError::Malformed("stride shorter than element".into()));
    }
    let length = match count {
        0 => Some(0),
        n => stride.checked_mul(n - 1).and_then(|l| l.checked_add(element)),
    };
    let length = length.ok_or_else(|| ReadError::Malformed(format!("buffer view {view} runs past its data")))?;
    Ok((span(document, bin, view, offset, length)?.0, stride))
}

pub(crate) fn whole<'a>(document: &Value, bin: Chunk<'a>, view: usize) -> Result<&'a [u8], ReadError> {
    let length = number(&document["bufferViews"].get(view).ok_or_else(|| ReadError::Malformed(format!("buffer view {view}")))?["byteLength"], "byteLength")?;
    Ok(view_bytes(document, bin, view, 0, length)?.0)
}

impl<'a> Accessor<'a> {
    /// Resolve a supported accessor and check physical ranges before decoding.
    pub fn of(document: &Value, bin: impl Into<Chunk<'a>>, at: usize) -> Result<Accessor<'a>, ReadError> {
        let bin = bin.into();
        let a = document["accessors"].get(at).ok_or_else(|| ReadError::Malformed(format!("accessor {at}")))?;
        let count = number(&a["count"], "count")?;
        if count == 0 || count > u32::MAX as usize {
            return Err(crate::invalid(format!("/accessors/{at}/count"), "expected a positive u32 count"));
        }
        let width = width_of(a["type"].as_str().unwrap_or(""))?;
        let component = a["componentType"].as_u64().unwrap_or(0);
        let element = size_of(component)? * width;
        let normalized = match a.get("normalized") {
            None => false,
            Some(Value::Bool(b)) => *b,
            _ => return Err(ReadError::Malformed("invalid normalized flag".into())),
        };
        if normalized && matches!(component, FLOAT | UNSIGNED_INT) {
            return Err(ReadError::Malformed("invalid normalized component".into()));
        }
        let (bytes, stride) = match a.get("bufferView").map(|v| number(v,"bufferView")).transpose()? {
            Some(view) => {
                let (at, stride) = laid(document, bin.len(), view, byte_field(a, "byteOffset")?, count, element)?;
                (held(bin, view, at)?, stride)
            }
            None => {
                if a.get("byteOffset").is_some() {
                    return Err(ReadError::Malformed("byteOffset requires a bufferView".into()));
                }
                (&[][..], element)
            }
        };
        let sparse = match a.get("sparse") {
            Some(s) => {
                let sparse = number(&s["count"], "sparse count")?;
                if sparse == 0 || sparse > count {
                    return Err(ReadError::Malformed(format!("sparse count {sparse} is invalid for accessor count {count}")));
                }
                let index_component = s["indices"]["componentType"].as_u64().unwrap_or(0);
                if !matches!(index_component, UNSIGNED_BYTE | UNSIGNED_SHORT | UNSIGNED_INT) {
                    return Err(ReadError::Malformed("invalid sparse index type".into()));
                }
                let indices = view_bytes(
                    document,
                    bin,
                    number(&s["indices"]["bufferView"], "sparse indices")?,
                    byte_field(&s["indices"], "byteOffset")?,
                    bytes_of(sparse, size_of(index_component)?, bin.len(), "sparse indices")?,
                )?
                .0;
                let values = view_bytes(
                    document,
                    bin,
                    number(&s["values"]["bufferView"], "sparse values")?,
                    byte_field(&s["values"], "byteOffset")?,
                    bytes_of(sparse, element, bin.len(), "sparse values")?,
                )?
                .0;
                let mut previous = None;
                for raw in indices.chunks_exact(size_of(index_component)?) {
                    let i = Self::integer_at(raw, index_component, 0) as usize;
                    if i >= count || previous.is_some_and(|p| i <= p) {
                        return Err(ReadError::Malformed("sparse indices must increase within the accessor".into()));
                    }
                    previous = Some(i);
                }
                Some(Sparse { count: sparse, indices, index_component, values })
            }
            None => None,
        };
        Ok(Accessor { count, width, component, normalized, bytes, stride, sparse })
    }

    /// Element `i`'s component `c` as a float, normalized integers scaled as glTF defines.
    #[inline]
    fn float_at(raw: &[u8], component: u64, normalized: bool, c: usize) -> f32 {
        match component {
            FLOAT => f32::from_le_bytes(raw[c * 4..c * 4 + 4].try_into().unwrap()),
            UNSIGNED_BYTE => {
                let v = raw[c] as f32;
                if normalized { v / 255.0 } else { v }
            }
            BYTE => {
                let v = raw[c] as i8 as f32;
                if normalized { (v / 127.0).max(-1.0) } else { v }
            }
            UNSIGNED_SHORT => {
                let v = u16::from_le_bytes(raw[c * 2..c * 2 + 2].try_into().unwrap()) as f32;
                if normalized { v / 65535.0 } else { v }
            }
            SHORT => {
                let v = i16::from_le_bytes(raw[c * 2..c * 2 + 2].try_into().unwrap()) as f32;
                if normalized { (v / 32767.0).max(-1.0) } else { v }
            }
            _ => u32::from_le_bytes(raw[c * 4..c * 4 + 4].try_into().unwrap()) as f32,
        }
    }

    /// Elements `range` as floats into `out`, `W` components each, normalized integers scaled as glTF defines, components
    /// past the accessor's width zero and past `W` left out, a sparse accessor's moved elements laid over its base.
    pub fn floats<const W: usize>(&self, range: std::ops::Range<usize>, out: &mut [[f32; W]]) -> Result<(), ReadError> {
        if range.start > range.end || range.end > self.count || range.len() != out.len() {
            return Err(ReadError::Malformed("invalid float output range".into()));
        }
        if range.is_empty() { return Ok(()); }
        let n = self.width.min(W);
        if self.bytes.is_empty() {
            out.iter_mut().for_each(|o| *o = [0.0; W]);
        } else if self.component == FLOAT && self.width == W && self.stride == W * 4 {
            let len = out.len().min(range.len()) * self.stride;
            bytemuck::cast_slice_mut::<_, u8>(out)[..len].copy_from_slice(&self.bytes[range.start * self.stride..][..len]);
        } else if self.component == FLOAT && self.stride == self.width * 4 && self.width > W {
            let raw = &self.bytes[range.start * self.stride..range.end * self.stride];
            for (o, chunk) in out.iter_mut().zip(raw.chunks_exact(self.stride)) {
                for c in 0..W {
                    o[c] = f32::from_le_bytes([chunk[c * 4], chunk[c * 4 + 1], chunk[c * 4 + 2], chunk[c * 4 + 3]]);
                }
            }
        } else {
            for (o, i) in out.iter_mut().zip(range.clone()) {
                let raw = &self.bytes[i * self.stride..];
                *o = [0.0; W];
                for (c, v) in o.iter_mut().enumerate().take(n) {
                    *v = Self::float_at(raw, self.component, self.normalized, c);
                }
            }
        }
        let n = self.width.min(W);
        self.each_sparse(range, |at, raw| (0..n).for_each(|c| out[at][c] = Self::float_at(raw, self.component, self.normalized, c)));
        Ok(())
    }

    fn each_sparse(&self, range: std::ops::Range<usize>, mut put: impl FnMut(usize, &[u8])) {
        let Some(sparse) = &self.sparse else { return };
        let element = self.width * size_of(self.component).unwrap_or(4);
        let isize = size_of(sparse.index_component).unwrap_or(4);
        let id = |k: usize| Self::integer_at(&sparse.indices[k * isize..], sparse.index_component, 0) as usize;
        let (mut lo, mut hi) = (0, sparse.count);
        if range.start != 0 {
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                if id(mid) < range.start { lo = mid + 1; } else { hi = mid; }
            }
        }
        for k in lo..sparse.count {
            let index = id(k);
            if index >= range.end { break; }
            put(index - range.start, &sparse.values[k * element..]);
        }
    }

    fn integer_at(raw: &[u8], component: u64, c: usize) -> u32 {
        match component {
            UNSIGNED_BYTE => raw[c] as u32,
            UNSIGNED_SHORT => u16::from_le_bytes([raw[c * 2], raw[c * 2 + 1]]) as u32,
            _ => u32::from_le_bytes([raw[c * 4], raw[c * 4 + 1], raw[c * 4 + 2], raw[c * 4 + 3]]),
        }
    }

    /// Elements `range` as unsigned integers into `out`, `W` components each, a sparse accessor's moved elements laid over
    /// its base; a float accessor is malformed here.
    pub fn integers<const W: usize>(&self, range: std::ops::Range<usize>, out: &mut [[u32; W]]) -> Result<(), ReadError> {
        if range.start > range.end || range.end > self.count || range.len() != out.len() {
            return Err(ReadError::Malformed("invalid integer output range".into()));
        }
        if !self.integral() {
            return Err(ReadError::Malformed("integers in a float accessor".into()));
        }
        let n = self.width.min(W);
        if self.bytes.is_empty() {
            out.iter_mut().for_each(|o| *o = [0; W]);
        } else if self.component == UNSIGNED_SHORT && self.stride == self.width * 2 && n == W {
            let raw = &self.bytes[range.start * self.stride..range.end * self.stride];
            for (o, c) in out.iter_mut().zip(raw.chunks_exact(self.stride)) {
                for k in 0..W {
                    o[k] = u16::from_le_bytes([c[k * 2], c[k * 2 + 1]]) as u32;
                }
            }
        } else if self.component == UNSIGNED_BYTE && self.stride == self.width && n == W {
            let raw = &self.bytes[range.start * self.stride..range.end * self.stride];
            for (o, c) in out.iter_mut().zip(raw.chunks_exact(self.stride)) {
                for k in 0..W {
                    o[k] = c[k] as u32;
                }
            }
        } else {
            for (o, i) in out.iter_mut().zip(range.clone()) {
                let raw = &self.bytes[i * self.stride..];
                *o = [0; W];
                for (c, v) in o.iter_mut().enumerate().take(n) {
                    *v = Self::integer_at(raw, self.component, c);
                }
            }
        }
        self.each_sparse(range, |at, raw| (0..n).for_each(|c| out[at][c] = Self::integer_at(raw, self.component, c)));
        Ok(())
    }

    /// Number of bytes between records. Implicit zero data uses its packed element width.
    pub fn stride(&self) -> usize { self.stride }

    /// Whether a sparse overlay contributes values.
    pub fn is_sparse(&self) -> bool { self.sparse.is_some() }

    /// Whether the accessor has a physical base view.
    pub fn has_base(&self) -> bool { !self.bytes.is_empty() }

    /// Check all stored floating-point components, including sparse data, without expanding zeros.
    pub fn check_finite(&self) -> Result<(), ReadError> {
        if self.component != FLOAT { return Ok(()); }
        let finite = |raw: &[u8]| raw.as_chunks::<4>().0.iter().all(|v| f32::from_le_bytes(*v).is_finite());
        if self.bytes.chunks(self.stride).any(|r| !finite(&r[..self.width * 4]))
            || self.sparse.as_ref().is_some_and(|s| !finite(s.values)) {
            return Err(ReadError::Malformed("nonfinite accessor value".into()));
        }
        Ok(())
    }

    /// Numeric glTF component code.
    pub fn component_type(&self) -> u64 { self.component }

    /// Whether integer components are normalized when read as floats.
    pub fn normalized(&self) -> bool { self.normalized }

    /// How many elements it holds.
    pub fn count(&self) -> usize {
        self.count
    }

    /// How many components each element has.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Every element's components as floats, in order, a sparse accessor's moved elements laid over its base.
    pub fn values(&self) -> Result<Vec<f32>, ReadError> {
        self.values_with_limit(crate::DEFAULT_DECODE_BYTES)
    }

    /// Expand into a contiguous array only when it fits in the given byte budget.
    pub fn values_with_limit(&self, bytes: usize) -> Result<Vec<f32>, ReadError> {
        crate::budget(self.count, self.width * 4, bytes)?;
        fn all<const W: usize>(a: &Accessor<'_>) -> Vec<f32> {
            let mut out = vec![[0.0f32; W]; a.count];
            a.floats(0..a.count, &mut out).expect("exact accessor length");
            out.into_flattened()
        }
        Ok(match self.width {
            1 => all::<1>(self),
            2 => all::<2>(self),
            3 => all::<3>(self),
            4 => all::<4>(self),
            _ => all::<16>(self),
        })
    }

    /// Whether its components are unsigned integers.
    pub fn integral(&self) -> bool {
        matches!(self.component, UNSIGNED_BYTE | UNSIGNED_SHORT | UNSIGNED_INT)
    }

    /// Elements `range` of an index accessor into `out`, a sparse one's moved indices laid over its base.
    pub fn index_range(&self, range: std::ops::Range<usize>, out: &mut [u32]) -> Result<(), ReadError> {
        if self.width != 1 || !self.integral() || self.normalized || range.start > range.end || range.end > self.count || range.len() != out.len() {
            return Err(ReadError::Malformed("invalid index accessor or range".into()));
        }
        if range.is_empty() { return Ok(()); }
        if self.bytes.is_empty() {
            out.fill(0);
        } else {
            let raw = &self.bytes[range.start * self.stride..];
            match (self.component, self.stride) {
                (UNSIGNED_SHORT, 2) => {
                    for (o, c) in out.iter_mut().zip(raw.as_chunks::<2>().0) {
                        *o = u16::from_le_bytes(*c) as u32;
                    }
                }
                (UNSIGNED_INT, 4) => {
                    let n = out.len().min(raw.len() / 4);
                    bytemuck::cast_slice_mut::<_, u8>(&mut out[..n]).copy_from_slice(&raw[..n * 4]);
                }
                _ => {
                    for (k, o) in out.iter_mut().enumerate() {
                        *o = Self::integer_at(&raw[k * self.stride..], self.component, 0);
                    }
                }
            }
        }
        self.each_sparse(range, |at, raw| out[at] = Self::integer_at(raw, self.component, 0));
        Ok(())
    }

    /// Visit changes on a sparse zero-based accessor. Return None for dense or mixed storage.
    pub fn moved<T>(&self, mut keep: impl FnMut(u32, [f32; 3]) -> Option<T>) -> Option<Vec<T>> {
        let sparse = self.sparse.as_ref()?;
        if !self.bytes.is_empty() {
            return None;
        }
        let element = self.width * size_of(self.component).ok()?;
        let isize = size_of(sparse.index_component).ok()?;
        let mut out = Vec::with_capacity(sparse.count);
        if sparse.index_component == UNSIGNED_INT && self.component == FLOAT && self.width == 3 {
            for (at, raw) in sparse.indices.as_chunks::<4>().0.iter().zip(sparse.values.as_chunks::<12>().0) {
                let f = |c: usize| f32::from_le_bytes([raw[c], raw[c + 1], raw[c + 2], raw[c + 3]]);
                if let Some(kept) = keep(u32::from_le_bytes(*at), [f(0), f(4), f(8)]) {
                    out.push(kept);
                }
            }
            return Some(out);
        }
        for k in 0..sparse.count {
            let at = &sparse.indices[k * isize..];
            let index = match sparse.index_component {
                UNSIGNED_BYTE => at[0] as u32,
                UNSIGNED_SHORT => u16::from_le_bytes([at[0], at[1]]) as u32,
                _ => u32::from_le_bytes([at[0], at[1], at[2], at[3]]),
            };
            let raw = &sparse.values[k * element..];
            let mut v = [0.0f32; 3];
            for (c, x) in v.iter_mut().enumerate().take(self.width.min(3)) {
                *x = Self::float_at(raw, self.component, self.normalized, c);
            }
            if let Some(kept) = keep(index, v) {
                out.push(kept);
            }
        }
        Some(out)
    }
}

#[cfg(test)]
#[path = "accessor_tests.rs"]
mod tests;
