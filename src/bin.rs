// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Build an aligned binary buffer, buffer views and accessor records.
//!
//! [Bin] aligns each view to four bytes. Fill typed slices for numeric data or
//! borrow encoded bytes with [Bin::raw]. [Bin::finish_glb] transfers the storage
//! tables and buffer into a finished model.

use crate::format::{F32_VEC3_BYTES, JOINTS_U8_BYTES, JOINTS_U16_BYTES, WEIGHTS_BYTES};
use std::borrow::Cow;

use serde_json::{json, Map, Value};

use crate::{Component, Dimensions, ReadError, invalid};
use crate::chunk::{Chunk, Piece};

/// Unsigned 8-bit components.
pub const UNSIGNED_BYTE: u32 = Component::U8 as u32;
/// Unsigned 16-bit components.
pub const UNSIGNED_SHORT: u32 = Component::U16 as u32;
/// Unsigned 32-bit components.
pub const UNSIGNED_INT: u32 = Component::U32 as u32;
/// IEEE 754 single-precision components.
pub const FLOAT: u32 = Component::F32 as u32;

/// Vertex attribute buffer target.
pub const ARRAY_BUFFER: u32 = 34962;
/// Index buffer target.
pub const ELEMENT_ARRAY_BUFFER: u32 = 34963;

/// Encode a finite `f32` as the shortest decimal that round-trips to the same `f32`.
/// Reject nonfinite input instead of replacing it with a different value.
pub fn number(v: f32) -> Result<Value, ReadError> {
    if !v.is_finite() { return Err(invalid("/number", "nonfinite JSON value")); }
    let decimal = v.to_string().parse::<f64>().map_err(|e| invalid("/number", e.to_string()))?;
    Ok(json!(decimal))
}

/// Convert finite components with the same spelling as [number].
pub fn numbers(values: &[f32]) -> Result<Value, ReadError> {
    values.iter().copied().map(number).collect::<Result<Vec<_>, _>>().map(Value::Array)
}

/// Storage width for joint palette indices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JointWidth {
    /// Store every set as `u16`.
    Shorts,
    /// Use `u8` for each set whose indices fit in a byte and `u16` otherwise.
    Narrowest,
}

#[derive(Default)]
/// A builder for aligned buffer views and their glTF accessor records.
pub struct Bin<'a> {
    words: Vec<u32>,
    done: Vec<Piece<'a>>,
    before: usize,
    pub(crate) attached: Vec<bool>,
    pub(crate) omitted_view_extensions: bool,
    /// Buffer view records in output order.
    pub(crate) views: Vec<Value>,
    /// Accessor records in output order.
    pub(crate) accessors: Vec<Value>,
}

impl<'a> Bin<'a> {
    /// Reserve storage for approximately this many bytes, subject to the GLB maximum.
    pub fn with_capacity(bytes: usize) -> Result<Self, ReadError> {
        let mut bin = Self::default();
        bin.reserve(bytes)?;
        Ok(bin)
    }

    /// View records in buffer order. Call [Self::set_stride] before creating interleaved accessors.
    pub fn views(&self) -> &[Value] { &self.views }

    /// Accessor records in insertion order. Use [Self::bound] to set extrema.
    pub fn accessors(&self) -> &[Value] { &self.accessors }

    fn room(&self, bytes: usize) -> Result<(), ReadError> {
        crate::glb::length(0, self.byte_length().saturating_add(bytes))
            .map_err(|e| invalid("/buffers", e.to_string()))?;
        Ok(())
    }

    fn reserve(&mut self, bytes: usize) -> Result<(), ReadError> {
        self.room(bytes)?;
        self.words.try_reserve(bytes.div_ceil(4)).map_err(|e| invalid("/buffers", e.to_string()))
    }

    /// The chunk's length in bytes.
    pub fn byte_length(&self) -> usize {
        self.before + self.words.len() * 4
    }

    /// Iterate over binary segments and their padding in file order.
    pub fn pieces(&self) -> impl Iterator<Item = &[u8]> {
        self.done.iter().flat_map(Piece::padded).chain(std::iter::once(bytemuck::cast_slice(&self.words)))
    }

    /// Finish the binary chunk without copying any borrowed data.
    pub fn into_pieces(mut self) -> Vec<Piece<'a>> {
        self.seal();
        self.done
    }

    /// Borrow the current binary pieces while the builder stays alive.
    pub fn lent(&self) -> Vec<Piece<'_>> {
        self.done.iter().map(Piece::lent).chain(std::iter::once(Piece::Words(Cow::Borrowed(&self.words[..])))).collect()
    }

    /// Copy borrowed segments and move owned segments into an independent builder.
    pub fn into_owned(self) -> Bin<'static> {
        let done = self
            .done
            .into_iter()
            .map(|piece| match piece {
                Piece::Words(words) => Piece::Words(Cow::Owned(words.into_owned())),
                Piece::Bytes(bytes) => Piece::Bytes(Cow::Owned(bytes.into_owned())),
            })
            .collect();
        Bin { words: self.words, done, before: self.before, attached: self.attached,
            omitted_view_extensions: self.omitted_view_extensions, views: self.views, accessors: self.accessors }
    }

    pub(crate) fn without_tables(self) -> Self {
        Self { words:self.words, done:self.done, before:self.before, ..Default::default() }
    }

    fn offset(&self) -> usize {
        self.byte_length()
    }

    fn seal(&mut self) {
        if !self.words.is_empty() {
            let words = std::mem::take(&mut self.words);
            self.before += words.len() * 4;
            self.done.push(Piece::Words(Cow::Owned(words)));
        }
    }

    fn grow(&mut self, bytes: usize, target: Option<u32>) -> Result<&mut [u32], ReadError> {
        if bytes == 0 || !matches!(target, None | Some(ARRAY_BUFFER | ELEMENT_ARRAY_BUFFER)) {
            return Err(invalid("/bufferViews", "empty view or invalid target"));
        }
        self.reserve(bytes)?;
        let at = self.words.len();
        self.words.resize(at + bytes.div_ceil(4), 0);
        Ok(&mut self.words[at..])
    }

    /// Fill a nonempty view of finite floats. Invalid data leaves the view table unchanged.
    pub fn view_f32(&mut self, count: usize, target: Option<u32>, fill: impl FnOnce(&mut [f32])) -> Result<usize, ReadError> {
        let offset = self.offset();
        let start = self.words.len();
        let raw = bytemuck::cast_slice_mut::<_, f32>(self.grow(count.saturating_mul(4), target)?);
        fill(raw);
        if raw.iter().any(|v| !v.is_finite()) {
            self.words.truncate(start);
            return Err(invalid("/bufferViews", "nonfinite float"));
        }
        Ok(self.push_view(offset, count * 4, target))
    }

    /// Fill a nonempty view of u32 components. Reject invalid targets and oversized views.
    pub fn view_u32(&mut self, count: usize, target: Option<u32>, fill: impl FnOnce(&mut [u32])) -> Result<usize, ReadError> {
        let offset = self.offset();
        fill(self.grow(count.saturating_mul(4), target)?);
        Ok(self.push_view(offset, count * 4, target))
    }

    /// Fill a nonempty view of u16 components. Pad the payload to four bytes.
    pub fn view_u16(&mut self, count: usize, target: Option<u32>, fill: impl FnOnce(&mut [u16])) -> Result<usize, ReadError> {
        let offset = self.offset();
        let words = self.grow(count.saturating_mul(2), target)?;
        fill(&mut bytemuck::cast_slice_mut::<_, u16>(words)[..count]);
        Ok(self.push_view(offset, count * 2, target))
    }

    /// Borrow a nonempty, pre-encoded payload. Reject sizes beyond the GLB limit.
    pub fn raw(&mut self, data: &'a [u8]) -> Result<usize, ReadError> {
        if data.is_empty() { return Err(invalid("/bufferViews", "empty view")); }
        self.room(data.len())?;
        let offset = self.offset();
        self.seal();
        self.before += data.len().next_multiple_of(4);
        self.done.push(Piece::Bytes(Cow::Borrowed(data)));
        Ok(self.push_view(offset, data.len(), None))
    }

    /// Borrow a source view and retain its target and stride. Invalid or external views return None.
    /// Only the core view layout is copied. [Self::append_mesh] refuses an incoming
    /// part that lost view extensions during this operation.
    pub fn copied_view(&mut self, document: &Value, bytes: impl Into<Chunk<'a>>, at: usize) -> Option<usize> {
        let data = view_data(document, bytes.into(), at)?;
        let view = &document["bufferViews"][at];
        let made = self.raw(data).ok()?;
        self.omitted_view_extensions |= view.get("extensions").is_some();
        for key in ["byteStride", "target"] {
            if let Some(v) = view.get(key) { self.views[made][key] = v.clone(); }
        }
        Some(made)
    }

    /// Set the byte stride of a new vertex view before attaching accessors.
    pub fn set_stride(&mut self, view: usize, stride: usize) -> Result<(), ReadError> {
        let v = self.views.get_mut(view).ok_or_else(|| invalid("/bufferViews", "missing view"))?;
        if !crate::layout::valid_stride(stride) || v["target"] == ELEMENT_ARRAY_BUFFER
            || self.attached[view] {
            return Err(invalid("/bufferViews/byteStride", "invalid stride or view already in use"));
        }
        v["byteStride"] = json!(stride);
        Ok(())
    }

    /// Attach an accessor at a byte offset within a view. Check alignment, stride and the last record.
    pub fn accessor(&mut self, view: usize, component: Component, kind: Dimensions, count: usize,
        offset: usize) -> Result<usize, ReadError> {
        let v = self.views.get(view).ok_or_else(|| invalid("/bufferViews", "missing view"))?;
        let width = component.bytes() * kind.width();
        let stride = v["byteStride"].as_u64().map_or(width, |n| n as usize);
        let end = offset.saturating_add(count.saturating_sub(1).saturating_mul(stride)).saturating_add(width);
        if v["target"] == ARRAY_BUFFER && (!offset.is_multiple_of(4) || !stride.is_multiple_of(4)) {
            return Err(invalid("/accessors", "misaligned vertex attribute"));
        }
        if v["target"] == ELEMENT_ARRAY_BUFFER && (kind != Dimensions::Scalar
            || !matches!(component, Component::U8 | Component::U16 | Component::U32)) {
            return Err(invalid("/accessors", "expected unsigned scalar indices"));
        }
        if count == 0 || !offset.is_multiple_of(component.bytes()) || width > stride
            || end > v["byteLength"].as_u64().unwrap_or(0) as usize {
            return Err(invalid("/accessors", "empty, misaligned or out-of-range accessor"));
        }
        let mut a = json!({"bufferView":view, "componentType":component as u32, "count":count, "type":kind.as_str()});
        if offset != 0 { a["byteOffset"] = json!(offset); }
        self.attached[view] = true;
        self.accessors.push(a);
        Ok(self.accessors.len() - 1)
    }

    /// Fill a packed, finite float32 attribute. The shape determines the component count.
    ///
    /// ```
    /// use inlay::{Bin, Dimensions};
    /// let mut bin = Bin::default();
    /// let id = bin.floats(Dimensions::Vec3, 1, |xyz| xyz[2] = 2.0)?;
    /// assert_eq!(bin.accessors()[id]["type"], "VEC3");
    /// # Ok::<(), inlay::ReadError>(())
    /// ```
    pub fn floats(&mut self, kind: Dimensions, count: usize, fill: impl FnOnce(&mut [f32])) -> Result<usize, ReadError> {
        let view = self.view_f32(count.saturating_mul(kind.width()), Some(ARRAY_BUFFER), fill)?;
        self.accessor(view, Component::F32, kind, count, 0)
    }

    /// Write complete triangles with indices below `vertices`. Uses `u16` for up to
    /// 65,535 vertices and `u32` for larger meshes.
    pub fn indices(&mut self, vertices: usize, corners: &[u32]) -> Result<usize, ReadError> {
        if corners.is_empty() || !corners.len().is_multiple_of(3) || vertices > u32::MAX as usize
            || corners.iter().any(|&i| i as usize >= vertices) {
            return Err(invalid("/indices", "expected complete triangles with in-range vertex indices"));
        }
        if vertices <= u16::MAX as usize {
            let view = self.view_u16(corners.len(), Some(ELEMENT_ARRAY_BUFFER), |out| out.iter_mut().zip(corners).for_each(|(o, &i)| *o = i as u16))?;
            self.accessor(view, Component::U16, Dimensions::Scalar, corners.len(), 0)
        } else {
            let view = self.view_u32(corners.len(), Some(ELEMENT_ARRAY_BUFFER), |out| out.copy_from_slice(corners))?;
            self.accessor(view, Component::U32, Dimensions::Scalar, corners.len(), 0)
        }
    }

    /// Write paired `JOINTS_n` and `WEIGHTS_n` attributes in groups of four lanes.
    /// Supply `width` joints and weights per vertex. The width must be a positive multiple
    /// of four. The `wide` argument controls the storage width of each joint set.
    ///
    /// Require finite components in 0..=1 and unit sums within 0.0001 for newly authored data.
    /// Readers preserve the stored sums. Use [Self::influence_streams] to apply your own tolerance.
    pub fn influences(&mut self, attributes: &mut Map<String, Value>, joints: &[u16], weights: &[f32], width: usize, wide: JointWidth) -> Result<(), ReadError> {
        const UNIT_SUM_TOLERANCE: f32 = 0.0001;
        if width == 0 || weights.chunks_exact(width).any(|v| (v.iter().sum::<f32>() - 1.0).abs() > UNIT_SUM_TOLERANCE) {
            return Err(invalid("/attributes", "invalid weights, expected unit sum"));
        }
        self.influence_streams(attributes, joints, weights, width, wide)
    }

    /// Encode paired joint and weight streams for callers applying their own normalization
    /// policy. Checks component ranges and record lengths. Use [Self::influences] to require unit sums.
    pub fn influence_streams(&mut self, attributes: &mut Map<String, Value>, joints: &[u16], weights: &[f32], width: usize, wide: JointWidth) -> Result<(), ReadError> {
        if width == 0 || !width.is_multiple_of(4) || joints.is_empty() || !joints.len().is_multiple_of(width)
            || joints.len() != weights.len() || weights.iter().any(|v| !(0.0..=1.0).contains(v)) {
            return Err(invalid("/attributes", "invalid influence shape or weight"));
        }
        let count = joints.len() / width;
        let narrow: Vec<_> = (0..width / 4).map(|set| wide == JointWidth::Narrowest &&
            joints.chunks_exact(width).all(|row| row[set*4..set*4+4].iter().all(|&j| j <= u8::MAX as u16))).collect();
        let stride = narrow.iter().map(|&small| {
            let joints = if small { JOINTS_U8_BYTES } else { JOINTS_U16_BYTES };
            joints + WEIGHTS_BYTES
        }).fold(0, usize::saturating_add);
        self.reserve(count.saturating_mul(stride))?;
        for (set, small) in narrow.into_iter().enumerate() {
            let quad = |v: usize| -> [u16; 4] { joints[v * width + set * 4..][..4].try_into().expect("four joints a set") };
            let at = if small {
                let view = self.view_u32(count, Some(ARRAY_BUFFER), |out| each_vertex(out, |v| [u32::from_le_bytes(quad(v).map(|j| j as u8))]))?;
                self.accessor(view, Component::U8, Dimensions::Vec4, count, 0)?
            } else {
                let view = self.view_u16(count * 4, Some(ARRAY_BUFFER), |out| each_vertex(out, quad))?;
                self.accessor(view, Component::U16, Dimensions::Vec4, count, 0)?
            };
            let weighed = self.floats(Dimensions::Vec4, count, |out| each_vertex(out, |v| -> [f32; 4] { weights[v * width + set * 4..][..4].try_into().expect("four weights a set") }))?;
            attributes.insert(format!("JOINTS_{set}"), json!(at));
            attributes.insert(format!("WEIGHTS_{set}"), json!(weighed));
        }
        Ok(())
    }

    /// The inverse bind matrices of a skin's joints, in their order.
    /// Reject empty or nonfinite matrices before allocating a view.
    pub fn inverse_binds(&mut self, matrices: &[[f32; 16]]) -> Result<usize, ReadError> {
        if matrices.is_empty() || matrices.iter().flatten().any(|v| !v.is_finite()) {
            return Err(invalid("/inverseBindMatrices", "expected finite matrices"));
        }
        let view = self.view_f32(matrices.len() * 16, None, |out| out.copy_from_slice(matrices.as_flattened()))?;
        self.accessor(view, Component::F32, Dimensions::Mat4, matrices.len(), 0)
    }

    /// Sets an accessor's bounds, which glTF requires of `POSITION` and animation inputs.
    pub fn bound(&mut self, accessor: usize, min: &[f32], max: &[f32]) -> Result<(), ReadError> {
        let a = self.accessors.get(accessor).ok_or_else(|| invalid("/accessors", "missing accessor"))?;
        let width = crate::accessor::width_of(a["type"].as_str().unwrap_or(""))?;
        if min.len() != width || max.len() != width || min.iter().zip(max).any(|(x,y)| !x.is_finite() || !y.is_finite() || x > y) {
            return Err(invalid(format!("/accessors/{accessor}"), "invalid bounds"));
        }
        self.accessors[accessor]["min"] = numbers(min)?;
        self.accessors[accessor]["max"] = numbers(max)?;
        Ok(())
    }

    /// A morph target's positions as a sparse accessor over `vertices`.
    /// `moved` ascends by vertex, as glTF requires of sparse indices.
    pub fn morph(&mut self, vertices: usize, moved: &[(u32, [f32; 3])]) -> Result<usize, ReadError> {
        self.morph_with_encoding(vertices,moved,crate::MorphIndices::U32)
    }

    /// Build a sparse morph with explicit index encoding. Compact uses the smallest
    /// unsigned width that fits the largest stored index, without changing row order.
    pub fn morph_with_encoding(&mut self, vertices:usize, moved:&[(u32,[f32;3])],
        encoding:crate::MorphIndices) -> Result<usize,ReadError> {
        self.encode_morph(vertices, moved, encoding)?;
        Ok(self.accessors.len() - 1)
    }

    pub(crate) fn encode_morph(&mut self, vertices:usize, moved:&[(u32,[f32;3])],
        encoding:crate::MorphIndices) -> Result<([f32;3],[f32;3]),ReadError> {
        if moved.is_empty() || vertices > u32::MAX as usize || moved.windows(2).any(|w| w[0].0 >= w[1].0)
            || moved.iter().any(|(i, v)| *i as usize >= vertices || v.iter().any(|x| !x.is_finite())) {
            return Err(invalid("/sparse", "expected finite, strictly increasing in-range deltas"));
        }
        let last = moved[moved.len()-1].0;
        let width = encoding.width(last) as usize;
        let component = match width { 1 => UNSIGNED_BYTE, 2 => UNSIGNED_SHORT, _ => UNSIGNED_INT };
        let bytes = moved.len().saturating_mul(width);
        self.reserve(moved.len().saturating_mul(F32_VEC3_BYTES).saturating_add(bytes.saturating_add(3) & !3))?;
        let offset = self.offset();
        let indices = match width {
            1 => {
                let out = bytemuck::cast_slice_mut::<_,u8>(self.grow(bytes,None)?);
                for (slot, (at,_)) in out.iter_mut().zip(moved) { *slot = *at as u8; }
                self.push_view(offset,bytes,None)
            }
            2 => self.view_u16(moved.len(),None,|out| {
                for (slot, (at,_)) in out.iter_mut().zip(moved) { *slot = *at as u16; }
            })?,
            _ => self.view_u32(moved.len(),None,|out| {
                for (slot, (at,_)) in out.iter_mut().zip(moved) { *slot = *at; }
            })?,
        };
        let every = moved.len() >= vertices;
        let mut min = if every { [f32::INFINITY; 3] } else { [0.0f32; 3] };
        let mut max = if every { [f32::NEG_INFINITY; 3] } else { [0.0f32; 3] };
        let values = self.view_f32(moved.len() * 3, None, |out| {
            for (slot, (_, delta)) in out.as_chunks_mut::<3>().0.iter_mut().zip(moved) {
                slot.copy_from_slice(delta);
                for axis in 0..3 {
                    min[axis] = min[axis].min(delta[axis]);
                    max[axis] = max[axis].max(delta[axis]);
                }
            }
        })?;
        self.attached[indices] = true;
        self.attached[values] = true;
        self.accessors.push(json!({
            "componentType": FLOAT,
            "count": vertices,
            "type": "VEC3",
            "min": numbers(&min)?,
            "max": numbers(&max)?,
            "sparse": {
                "count": moved.len(),
                "indices": { "bufferView": indices, "componentType": component },
                "values": { "bufferView": values },
            },
        }));
        Ok((min,max))
    }

    /// Borrow an accessor and its views from a source model, retaining sparse references
    /// and metadata. Start with an empty view map and reuse it only for this builder and source.
    /// On failure discard the builder because it may contain unused views.
    pub fn copy_accessor(&mut self, document: &Value, bytes: Chunk<'a>, index: usize,
        views: &mut std::collections::HashMap<usize, usize>) -> Result<usize, ReadError> {
        crate::Accessor::of(document, bytes, index)?;
        let mut a = document["accessors"][index].clone();
        for path in ["/bufferView", "/sparse/indices/bufferView", "/sparse/values/bufferView"] {
            if let Some(v) = a.pointer_mut(path) {
                let old = crate::accessor::number(v, "bufferView")?;
                let new = match views.entry(old) {
                    std::collections::hash_map::Entry::Occupied(e) => *e.get(),
                    std::collections::hash_map::Entry::Vacant(e) => *e.insert(self.copied_view(document, bytes, old)
                        .ok_or_else(|| invalid(path, "cannot copy view"))?),
                };
                *self.attached.get_mut(new).ok_or_else(|| invalid(path, "invalid view map"))? = true;
                *v = json!(new);
            }
        }
        self.accessors.push(a);
        Ok(self.accessors.len() - 1)
    }

    /// Append `part` without copying its binary data. Return the base accessor index.
    /// Use [Self::append_mesh] to update a single mesh’s references in the same operation.
    pub fn append(&mut self, mut part: Bin<'a>) -> Result<usize, ReadError> {
        self.room(part.byte_length())?;
        self.seal();
        let (bytes, views, accessors) = (self.before, self.views.len(), self.accessors.len());
        part.relocate(bytes, views);
        self.before += part.byte_length();
        self.done.extend(part.done);
        if !part.words.is_empty() {
            self.done.push(Piece::Words(Cow::Owned(part.words)));
        }
        self.omitted_view_extensions |= part.omitted_view_extensions;
        self.attached.extend(part.attached);
        self.views.extend(part.views);
        self.accessors.extend(part.accessors);
        Ok(accessors)
    }

    pub(crate) fn relocate(&mut self, bytes:usize, views:usize) {
        for view in &mut self.views {
            view["byteOffset"] = json!(view["byteOffset"].as_u64().unwrap_or(0) as usize + bytes);
        }
        let shift = |v: Option<&mut Value>| {
            if let Some(v) = v && let Some(at) = v.as_u64() {
                *v = json!(at as usize + views);
            }
        };
        for accessor in &mut self.accessors {
            shift(accessor.get_mut("bufferView"));
            if let Some(sparse) = accessor.get_mut("sparse") {
                shift(sparse.get_mut("indices").and_then(|i| i.get_mut("bufferView")));
                shift(sparse.get_mut("values").and_then(|v| v.get_mut("bufferView")));
            }
        }
    }

    fn push_view(&mut self, offset: usize, length: usize, target: Option<u32>) -> usize {
        let mut view = json!({ "buffer": 0, "byteOffset": offset, "byteLength": length });
        if let Some(target) = target {
            view["target"] = json!(target);
        }
        self.views.push(view);
        self.attached.push(false);
        self.views.len() - 1
    }
}

fn each_vertex<T: Copy, const W: usize>(out: &mut [T], each: impl Fn(usize) -> [T; W]) {
    for (k, slot) in out.as_chunks_mut::<W>().0.iter_mut().enumerate() {
        slot.copy_from_slice(&each(k));
    }
}

#[path="rebase.rs"]
mod rebase;
pub use rebase::rebase;
pub(crate) use rebase::shifts;

pub(crate) fn view_data<'a>(document: &Value, bytes: Chunk<'a>, at: usize) -> Option<&'a [u8]> {
    let view = document["bufferViews"].get(at)?;
    let start = crate::accessor::byte_field(view, "byteOffset").ok()?;
    let length = usize::try_from(view["byteLength"].as_u64()?).ok()?;
    if view["buffer"] != 0 || view.get("target").is_some_and(|v| v != ARRAY_BUFFER && v != ELEMENT_ARRAY_BUFFER) {
        return None;
    }
    if let Some(stride) = view.get("byteStride") {
        let stride = usize::try_from(stride.as_u64()?).ok()?;
        if !crate::layout::valid_stride(stride) || view["target"] == ELEMENT_ARRAY_BUFFER {
            return None;
        }
    }
    let end = start.checked_add(length)?;
    if let Some(buffers) = document.get("buffers") {
        let buffer = buffers.as_array()?.first()?;
        if buffer.get("uri").is_some() || end as u64 > buffer["byteLength"].as_u64()? { return None; }
    }
    bytes.at(start..end).filter(|v| !v.is_empty())
}
