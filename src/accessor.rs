// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Decode packed, interleaved and sparse glTF accessors.
//!
//! Use [Accessor::floats] or [Accessor::integers] to read a range into an existing slice.
//! [Accessor::values] allocates a flat array for the entire accessor.

use crate::format::{BYTE, UNSIGNED_BYTE, SHORT, UNSIGNED_SHORT, UNSIGNED_INT, FLOAT, F32_VEC3_BYTES};
use std::ops::Range;

use serde_json::Value;

use super::{Chunk, ReadError};

/// One accessor, resolved against the binary chunk.
pub struct Accessor<'a> {
    pub(crate) limit: usize,
    count: usize,
    width: usize,
    component: u64,
    normalized: bool,
    pub(crate) unordered_sparse: bool,
    pub(crate) bytes: &'a [u8],
    stride: usize,
    pub(crate) aligned: bool,
    sparse: Option<Sparse<'a>>,
}

struct Sparse<'a> {
    count: usize,
    indices: &'a [u8],
    index_component: u64,
    values: &'a [u8],
}

pub(crate) fn size_of(component: u64) -> Result<usize, ReadError> {
    crate::Component::try_from(component).map(crate::Component::bytes)
}

pub(crate) use crate::layout::{byte_field, number, span, laid, width_of};
use crate::layout::{Descriptor, Views};
use serde::Deserialize;

pub(crate) fn element_size(a: &Value) -> Result<usize, ReadError> {
    Ok(size_of(a["componentType"].as_u64().unwrap_or(0))? * width_of(a["type"].as_str().unwrap_or(""))?)
}

fn bytes_of(count: usize, element: usize, room: usize, what: &str) -> Result<usize, ReadError> {
    match count.checked_mul(element) {
        Some(bytes) if bytes <= room => Ok(bytes),
        _ => Err(ReadError::Malformed(format!("{what} {count} of {element} bytes is more than the {room} bytes of the binary chunk"))),
    }
}

fn view_bytes<'a>(document: &impl Views, bin: Chunk<'a>, view: usize, offset: usize, length: usize) -> Result<(&'a [u8], usize), ReadError> {
    let (at, stride) = span(document, bin.len(), view, offset, length)?;
    Ok((held(bin, view, at)?, stride))
}

fn held(bin: Chunk<'_>, view: usize, at: Range<usize>) -> Result<&[u8], ReadError> {
    bin.at(at).ok_or_else(|| ReadError::Malformed(format!("buffer view {view} lies across two pieces of its data")))
}

pub(crate) fn whole<'a>(document: &Value, bin: Chunk<'a>, view: usize) -> Result<&'a [u8], ReadError> {
    let length = number(&document["bufferViews"].get(view).ok_or_else(|| ReadError::Malformed(format!("buffer view {view}")))?["byteLength"], "byteLength")?;
    Ok(view_bytes(document, bin, view, 0, length)?.0)
}

impl<'a> Accessor<'a> {
    /// Resolve a supported accessor and check physical ranges before decoding.
    pub fn of(document: &Value, bin: impl Into<Chunk<'a>>, at: usize) -> Result<Accessor<'a>, ReadError> {
        Self::from_document(document, bin.into(), at, false)
    }

    pub(crate) fn from_document(document: &Value, bin: Chunk<'a>, at: usize, unordered: bool) -> Result<Self, ReadError> {
        let a = document["accessors"].get(at).ok_or_else(|| ReadError::Malformed(format!("accessor {at}")))?;
        let a = crate::layout::Object::<Descriptor>::deserialize(a).map_err(|e| crate::invalid(format!("/accessors/{at}"), e.to_string()))?;
        Self::resolve_order(document, bin, at, &a, unordered)
    }

    pub(crate) fn resolve(document: &impl Views, bin: Chunk<'a>, at: usize, a: &Descriptor) -> Result<Self, ReadError> {
        Self::resolve_order(document, bin, at, a, false)
    }

    fn resolve_order(document: &impl Views, bin: Chunk<'a>, at: usize, a: &Descriptor, unordered: bool) -> Result<Self, ReadError> {
        let count = a.count;
        if count == 0 || count > u32::MAX as usize {
            return Err(crate::invalid(format!("/accessors/{at}/count"), "expected a positive u32 count"));
        }
        let width = a.width;
        let component = a.component_type;
        let element = size_of(component)? * width;
        let normalized = a.normalized;
        if normalized && matches!(component, FLOAT | UNSIGNED_INT) {
            return Err(ReadError::Malformed("invalid normalized component".into()));
        }
        let (bytes, stride, aligned) = match a.buffer_view {
            Some(view) => {
                let (at, stride) = laid(document, bin.len(), view, a.byte_offset.unwrap_or(0), count, element)?;
                (held(bin, view, at.clone())?, stride, at.start.is_multiple_of(4))
            }
            None => {
                if a.byte_offset.is_some() {
                    return Err(ReadError::Malformed("byteOffset requires a bufferView".into()));
                }
                (&[][..], element, true)
            }
        };
        let mut unordered_sparse = false;
        let sparse = match &a.sparse {
            Some(s) => {
                let sparse = s.count;
                if sparse == 0 || sparse > count {
                    return Err(ReadError::Malformed(format!("sparse count {sparse} is invalid for accessor count {count}")));
                }
                let index_component = s.indices.component_type;
                if !matches!(index_component, UNSIGNED_BYTE | UNSIGNED_SHORT | UNSIGNED_INT) {
                    return Err(ReadError::Malformed("invalid sparse index type".into()));
                }
                let indices = view_bytes(
                    document,
                    bin,
                    s.indices.buffer_view,
                    s.indices.byte_offset,
                    bytes_of(sparse, size_of(index_component)?, bin.len(), "sparse indices")?,
                )?
                .0;
                let values = view_bytes(
                    document,
                    bin,
                    s.values.buffer_view,
                    s.values.byte_offset,
                    bytes_of(sparse, element, bin.len(), "sparse values")?,
                )?
                .0;
                fn ordered(ids: impl Iterator<Item = u32>, count: usize) -> bool {
                    let mut lower = 0;
                    for id in ids {
                        let id = id as usize;
                        if id < lower || id >= count { return false; }
                        lower = id + 1;
                    }
                    true
                }
                let valid = match index_component {
                    UNSIGNED_BYTE => ordered(indices.iter().copied().map(u32::from), count),
                    UNSIGNED_SHORT => ordered(indices.as_chunks::<2>().0.iter().map(|&v| u16::from_le_bytes(v) as u32), count),
                    _ => {
                        let ids = indices.as_chunks::<4>().0;
                        let mut bad = false;
                        for &[a,b] in ids.array_windows() {
                            bad |= u32::from_le_bytes(a) >= u32::from_le_bytes(b);
                        }
                        !bad && ids.last().is_some_and(|&v| (u32::from_le_bytes(v) as usize) < count)
                    },
                };
                if !valid {
                    let bad = || ReadError::Malformed("sparse indices must increase within the accessor".into());
                    if !unordered { return Err(bad()); }
                    crate::budget(sparse, 4, crate::DEFAULT_DECODE_BYTES)?;
                    let mut ids: Vec<_> = indices.chunks_exact(size_of(index_component)?)
                        .map(|b| Self::integer_at(b, index_component, 0)).collect();
                    ids.sort_unstable();
                    if ids.last().is_some_and(|&id| id as usize >= count) || ids.windows(2).any(|p| p[0] == p[1]) {
                        return Err(bad());
                    }
                }
                unordered_sparse = !valid;
                Some(Sparse { count: sparse, indices, index_component, values })
            }
            None => None,
        };
        Ok(Accessor { limit: crate::DEFAULT_DECODE_BYTES, count, width, component, normalized, bytes, stride, aligned, sparse, unordered_sparse })
    }

    pub(crate) fn limited(mut self, limits: crate::Limits) -> Self {
        self.limit = limits.decoded_bytes;
        self
    }

    /// Read component `c` of element `i` as a float, applying glTF normalization.
    #[inline]
    fn float_at(raw: &[u8], component: u64, normalized: bool, c: usize) -> f32 {
        match component {
            FLOAT => f32::from_le_bytes(raw[c * 4..c * 4 + 4].try_into().unwrap()),
            UNSIGNED_BYTE => {
                let v = raw[c] as f32;
                if normalized { v / u8::MAX as f32 } else { v }
            }
            BYTE => {
                let v = raw[c] as i8 as f32;
                if normalized { (v / i8::MAX as f32).max(-1.0) } else { v }
            }
            UNSIGNED_SHORT => {
                let v = u16::from_le_bytes(raw[c * 2..c * 2 + 2].try_into().unwrap()) as f32;
                if normalized { v / u16::MAX as f32 } else { v }
            }
            SHORT => {
                let v = i16::from_le_bytes(raw[c * 2..c * 2 + 2].try_into().unwrap()) as f32;
                if normalized { (v / i16::MAX as f32).max(-1.0) } else { v }
            }
            _ => u32::from_le_bytes(raw[c * 4..c * 4 + 4].try_into().unwrap()) as f32,
        }
    }

    /// Decode one row per element in `range`, applying normalization and sparse overrides.
    /// The range must fit the accessor and match `out.len()`. Rows wider than `W`
    /// are truncated. Shorter rows are padded with zeros.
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
        } else if self.component == FLOAT && self.width == W {
            let raw = &self.bytes[range.start * self.stride..];
            for (row, record) in out.iter_mut().zip(raw.chunks(self.stride)) {
                bytemuck::bytes_of_mut(row).copy_from_slice(&record[..W * 4]);
            }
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
        if let Some(s) = &self.sparse
            && self.component == FLOAT && self.width == W
            && range.start == 0 && range.end == self.count {
            let mut store = |id:usize,value:&[u8]| bytemuck::bytes_of_mut(&mut out[id]).copy_from_slice(value);
            let rows = s.values.chunks_exact(W*4);
            match s.index_component {
                UNSIGNED_BYTE => for (&i,v) in s.indices.iter().zip(rows) { store(i as usize,v); },
                UNSIGNED_SHORT => for (&i,v) in s.indices.as_chunks::<2>().0.iter().zip(rows) {store(u16::from_le_bytes(i) as usize,v);},
                _ => for (&i,v) in s.indices.as_chunks::<4>().0.iter().zip(rows) {store(u32::from_le_bytes(i) as usize,v);},
            }
        } else {
            self.each_sparse(range, |at, raw| (0..n).for_each(|c| out[at][c] = Self::float_at(raw, self.component, self.normalized, c)));
        }
        Ok(())
    }

    /// Gather rows in index order, including repeated corners. Uses the same normalization,
    /// padding, truncation and sparse overrides as [Self::floats]. Invalid indices or a
    /// length mismatch leave the output unchanged. Dense input needs no scratch.
    /// Full sparse gathers can use a bounded dense array. Unordered sparse input
    /// requires this array even for partial gathers.
    ///
    /// ```
    /// # fn read(uv: &inlay::Accessor<'_>) -> Result<(),inlay::ReadError> {
    /// let mut corners = [[0.;2];3];
    /// uv.gather_floats(&[2,0,1], &mut corners)?;
    /// # Ok(()) }
    /// ```
    pub fn gather_floats<const W:usize>(&self, indices:&[u32], out:&mut [[f32;W]]) -> Result<(),ReadError> {
        if indices.len()!=out.len() || indices.iter().max().is_some_and(|&i| i as usize >= self.count) {
            return Err(crate::invalid("/indices","invalid gather length or vertex index"));
        }
        if indices.is_empty() || W==0 { return Ok(()); }
        let row_bytes = std::mem::size_of::<[f32;W]>();
        if self.unordered_sparse || (self.sparse.is_some() && indices.len()>=self.count
            && self.count<=self.limit/row_bytes) {
            crate::budget(self.count,row_bytes,self.limit)?;
            let mut rows = vec![[0.;W]; self.count];
            self.floats(0..self.count,&mut rows)?;
            for (dst,&id) in out.iter_mut().zip(indices) { *dst = rows[id as usize]; }
            return Ok(());
        }
        if self.bytes.is_empty() {
            out.fill([0.;W]);
        } else if self.component==FLOAT && self.width==W {
            for (dst,&id) in out.iter_mut().zip(indices) {
                let raw = &self.bytes[id as usize*self.stride..];
                bytemuck::bytes_of_mut(dst).copy_from_slice(&raw[..W*4]);
            }
        } else {
            for (dst,&id) in out.iter_mut().zip(indices) {
                let raw = &self.bytes[id as usize*self.stride..];
                *dst = [0.;W];
                for (c,v) in dst.iter_mut().enumerate().take(self.width) {
                    *v = Self::float_at(raw,self.component,self.normalized,c);
                }
            }
        }
        if self.sparse.is_some() {
            for (dst,&id) in out.iter_mut().zip(indices) {
                let at = id as usize;
                self.each_sparse(at..at+1, |_,raw| {
                    for (c,v) in dst.iter_mut().enumerate().take(self.width) {
                        *v = Self::float_at(raw,self.component,self.normalized,c);
                    }
                });
            }
        }
        Ok(())
    }

    fn each_sparse(&self, range: std::ops::Range<usize>, mut put: impl FnMut(usize, &[u8])) {
        let Some(sparse) = &self.sparse else { return };
        let element = self.width * size_of(self.component).unwrap_or(4);
        let isize = size_of(sparse.index_component).unwrap_or(4);
        let id = |k: usize| Self::integer_at(&sparse.indices[k * isize..], sparse.index_component, 0) as usize;
        if self.unordered_sparse {
            for k in 0..sparse.count {
                let index = id(k);
                if range.contains(&index) { put(index - range.start, &sparse.values[k * element..]); }
            }
            return;
        }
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

    /// Read unsigned integer components without normalization, applying sparse overrides.
    /// The range must fit the accessor and match `out.len()`. Signed and float components fail.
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
        let invalid = |raw: &[u8]| raw.as_chunks::<4>().0.iter()
            .fold(false, |bad,v| bad | !f32::from_le_bytes(*v).is_finite());
        let bad = if self.stride == self.width * 4 {
            invalid(self.bytes)
        } else if self.width == 3 {
            self.bytes.chunks(self.stride).any(|r| invalid(&r[..F32_VEC3_BYTES]))
        } else {
            self.bytes.chunks(self.stride).any(|r| invalid(&r[..self.width * 4]))
        };
        if bad || self.sparse.as_ref().is_some_and(|s| invalid(s.values)) {
            return Err(ReadError::Malformed("nonfinite accessor value".into()));
        }
        Ok(())
    }

    /// Numeric glTF component code.
    pub fn component_type(&self) -> u64 { self.component }

    /// Whether integer components are normalized when read as floats.
    pub fn normalized(&self) -> bool { self.normalized }

    /// Logical element count, including implicit zeros.
    pub fn count(&self) -> usize {
        self.count
    }

    /// Number of components per element.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Decode all components into a flat float vector in element order, applying sparse overrides.
    /// Use [Self::floats] to read a smaller range into an existing slice.
    pub fn values(&self) -> Result<Vec<f32>, ReadError> {
        self.values_with_limit(self.limit)
    }

    /// Expand into a contiguous array within both the reader budget and this call’s byte budget.
    pub fn values_with_limit(&self, bytes: usize) -> Result<Vec<f32>, ReadError> {
        crate::budget(self.count, self.width * 4, bytes.min(self.limit))?;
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

    /// Read unsigned scalar indices into `out`, applying sparse overrides. The accessor must be
    /// unnormalized. The range must fit the accessor and match `out.len()`.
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

    /// Collect changes on a sparse zero-based accessor. None means mixed or dense storage,
    /// or insufficient output budget. Use [Self::try_moved] to distinguish the latter.
    pub fn moved<T>(&self, keep: impl FnMut(u32, [f32; 3]) -> Option<T>) -> Option<Vec<T>> {
        self.try_moved(keep).ok().flatten()
    }

    /// Check the maximum stored result size before visiting sparse deltas.
    /// Return None for dense or mixed storage. Allocations inside the callback are caller-owned.
    pub fn try_moved<T>(&self, mut keep: impl FnMut(u32, [f32; 3]) -> Option<T>) -> Result<Option<Vec<T>>, ReadError> {
        let Some(sparse) = self.sparse.as_ref() else { return Ok(None); };
        if !self.bytes.is_empty() { return Ok(None); }
        crate::budget(sparse.count, std::mem::size_of::<T>(), self.limit)?;
        let element = self.width * size_of(self.component)?;
        let isize = size_of(sparse.index_component)?;
        let mut out = Vec::with_capacity(sparse.count);
        if self.component == FLOAT && self.width == 3 {
            self.sparse_xyz(|id,row| {
                if let Some(kept) = keep(id,row) {out.push(kept);}
                Ok(())
            })?;
            return Ok(Some(out));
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
        Ok(Some(out))
    }
    #[inline]
    pub(crate) fn sparse_xyz(&self, mut visit: impl FnMut(u32,[f32;3])->Result<(),ReadError>) -> Result<(),ReadError> {
        if let Some(sparse) = &self.sparse {
            let mut store = |id,raw:&[u8;F32_VEC3_BYTES]| visit(id,bytemuck::pod_read_unaligned(raw));
            let rows = sparse.values.as_chunks::<F32_VEC3_BYTES>().0;
            match sparse.index_component {
                UNSIGNED_BYTE => for (&i,v) in sparse.indices.iter().zip(rows) {store(u32::from(i),v)?;},
                UNSIGNED_SHORT => for (&i,v) in sparse.indices.as_chunks::<2>().0.iter().zip(rows) {store(u32::from(u16::from_le_bytes(i)),v)?;},
                _ => for (&i,v) in sparse.indices.as_chunks::<4>().0.iter().zip(rows) {store(u32::from_le_bytes(i),v)?;},
            }
        }
        Ok(())
    }

}

#[cfg(test)]
#[path = "accessor_tests.rs"]
mod tests;

/// Resolve a byte range in a buffer view. Returns the absolute range and the optional stride (zero when absent).
pub fn view_range(doc: &Value, bin: usize, view: usize, offset: usize, length: usize) -> Result<(Range<usize>, usize), ReadError> {
    span(doc, bin, view, offset, length)
}

/// Resolve a checked range of packed or strided elements and their byte step.
pub fn element_range(doc: &Value, bin: usize, view: usize, offset: usize, count: usize, element: usize) -> Result<(Range<usize>, usize), ReadError> {
    laid(doc, bin, view, offset, count, element)
}
