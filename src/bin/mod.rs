// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Build an aligned binary buffer, buffer views and accessor records.
//!
//! [Bin] aligns each view to four bytes. Fill typed slices for numeric data or
//! borrow encoded bytes with [Bin::raw]. [Bin::finish_glb] transfers the storage
//! tables and buffer into a finished model.

use crate::model::format::{F32_VEC3_BYTES, JOINTS_U8_BYTES, JOINTS_U16_BYTES, WEIGHTS_BYTES};
use std::borrow::Cow;

use serde_json::{json, Map, Value};

use crate::{Component, Dimensions, ReadError, invalid};
use crate::chunk::{Chunk, Piece};

pub(crate) mod animation;
pub(crate) mod payload;
mod rebase;

pub use rebase::rebase;
pub(crate) use rebase::shifts;
use payload::Payload;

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

// New builders use the shortest f32 spelling. Existing document edits keep the
// established JSON conversion, including signed bounds from the original dense rows.
pub(crate) enum MorphBounds {
    Shortest,
    Sparse,
    Dense([f32; 3], [f32; 3]),
}

pub(crate) struct Streams<'a> {
    pub views: Vec<Value>,
    pub accessors: Vec<Value>,
    pub data: Payload<'a>,
}

#[derive(Default)]
/// A builder for aligned buffer views and their glTF accessor records.
pub struct Bin<'a> {
    data: Payload<'a>,
    attached: Vec<bool>,
    omitted_view_extensions: bool,
    /// Buffer view records in output order.
    views: Vec<Value>,
    /// Accessor records in output order.
    accessors: Vec<Value>,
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
        self.data.words.try_reserve(bytes.div_ceil(4)).map_err(|e| invalid("/buffers", e.to_string()))
    }

    /// The chunk's length in bytes, including padding.
    pub fn byte_length(&self) -> usize { self.data.byte_length() }

    /// Iterate over binary segments and their padding in file order.
    pub fn pieces(&self) -> impl Iterator<Item = &[u8]> { self.data.pieces() }

    /// Finish the binary chunk without copying any borrowed data.
    pub fn into_pieces(self) -> Vec<Piece<'a>> { self.data.into_pieces() }

    /// Borrow the current binary pieces while the builder stays alive.
    pub fn lent(&self) -> Vec<Piece<'_>> { self.data.lent() }

    /// Copy borrowed segments and move owned segments into an independent builder.
    pub fn into_owned(self) -> Bin<'static> {
        Bin { data: self.data.into_owned(), attached: self.attached,
            omitted_view_extensions: self.omitted_view_extensions, views: self.views, accessors: self.accessors }
    }

    fn grow(&mut self, bytes: usize, target: Option<u32>) -> Result<&mut [u32], ReadError> {
        if bytes == 0 || !matches!(target, None | Some(ARRAY_BUFFER | ELEMENT_ARRAY_BUFFER)) {
            return Err(invalid("/bufferViews", "empty view or invalid target"));
        }
        self.reserve(bytes)?;
        let at = self.data.words.len();
        self.data.words.resize(at + bytes.div_ceil(4), 0);
        Ok(&mut self.data.words[at..])
    }

    /// Fill a nonempty view of finite floats. Invalid data leaves the view table unchanged.
    pub fn view_f32(&mut self, count: usize, target: Option<u32>, fill: impl FnOnce(&mut [f32])) -> Result<usize, ReadError> {
        let offset = self.byte_length();
        let start = self.data.words.len();
        let raw = bytemuck::cast_slice_mut::<_, f32>(self.grow(count.saturating_mul(4), target)?);
        fill(raw);
        if raw.iter().any(|v| !v.is_finite()) {
            self.data.words.truncate(start);
            return Err(invalid("/bufferViews", "nonfinite float"));
        }
        Ok(self.push_view(offset, count * 4, target))
    }

    /// Fill a nonempty view of u32 components. Reject invalid targets and oversized views.
    pub fn view_u32(&mut self, count: usize, target: Option<u32>, fill: impl FnOnce(&mut [u32])) -> Result<usize, ReadError> {
        let offset = self.byte_length();
        fill(self.grow(count.saturating_mul(4), target)?);
        Ok(self.push_view(offset, count * 4, target))
    }

    /// Fill a nonempty view of u16 components. Pad the payload to four bytes.
    pub fn view_u16(&mut self, count: usize, target: Option<u32>, fill: impl FnOnce(&mut [u16])) -> Result<usize, ReadError> {
        let offset = self.byte_length();
        let words = self.grow(count.saturating_mul(2), target)?;
        fill(&mut bytemuck::cast_slice_mut::<_, u16>(words)[..count]);
        Ok(self.push_view(offset, count * 2, target))
    }

    /// Borrow a nonempty, pre-encoded payload. Reject sizes beyond the GLB limit.
    pub fn raw(&mut self, data: &'a [u8]) -> Result<usize, ReadError> {
        if data.is_empty() { return Err(invalid("/bufferViews", "empty view")); }
        self.room(data.len())?;
        let offset = self.byte_length();
        self.data.seal();
        self.data.before += data.len().next_multiple_of(4);
        self.data.done.push(Piece::Bytes(Cow::Borrowed(data)));
        Ok(self.push_view(offset, data.len(), None))
    }

    /// Borrow a source view and retain its target and stride. Invalid or external views return None.
    /// Only the core view layout is copied. [Self::append_mesh] refuses an incoming
    /// part that lost view extensions during this operation.
    pub fn copied_view(&mut self, document: &Value, bytes: impl Into<Chunk<'a>>, at: usize) -> Option<usize> {
        let data = view_data(document, bytes.into(), at)?;
        let view = &document["bufferViews"][at];
        self.import_view(view, data).ok()
    }

    fn import_view(&mut self, view: &Value, data: &'a [u8]) -> Result<usize, ReadError> {
        let made = self.raw(data)?;
        self.omitted_view_extensions |= view.get("extensions").is_some();
        for key in ["byteStride", "target"] {
            if let Some(v) = view.get(key) { self.views[made][key] = v.clone(); }
        }
        Ok(made)
    }

    pub(crate) fn import_mesh_view(&mut self, view: &Value, data: &'a [u8]) -> Result<(), ReadError> {
        let id = self.import_view(view, data)?;
        for key in ["name", "extras"] {
            if let Some(value) = view.get(key) { self.views[id][key] = value.clone(); }
        }
        Ok(())
    }

    /// Set the byte stride of a new vertex view before attaching accessors.
    pub fn set_stride(&mut self, view: usize, stride: usize) -> Result<(), ReadError> {
        let v = self.views.get_mut(view).ok_or_else(|| invalid("/bufferViews", "missing view"))?;
        if !crate::model::layout::valid_stride(stride) || v["target"] == ELEMENT_ARRAY_BUFFER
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
        let width = crate::model::layout::width_of(a["type"].as_str().unwrap_or(""))?;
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
        self.encode_morph(vertices, moved, encoding, MorphBounds::Shortest)
    }

    pub(crate) fn encode_morph(&mut self, vertices:usize, moved:&[(u32,[f32;3])],
        encoding:crate::MorphIndices, bounds: MorphBounds) -> Result<usize,ReadError> {
        if moved.is_empty() || vertices > u32::MAX as usize || moved.windows(2).any(|w| w[0].0 >= w[1].0)
            || moved.iter().any(|(i, v)| *i as usize >= vertices || v.iter().any(|x| !x.is_finite())) {
            return Err(invalid("/sparse", "expected finite, strictly increasing in-range deltas"));
        }
        let last = moved[moved.len()-1].0;
        let width = encoding.width(last) as usize;
        let component = match width { 1 => UNSIGNED_BYTE, 2 => UNSIGNED_SHORT, _ => UNSIGNED_INT };
        let bytes = moved.len().saturating_mul(width);
        self.reserve(moved.len().saturating_mul(F32_VEC3_BYTES).saturating_add(bytes.saturating_add(3) & !3))?;
        let offset = self.byte_length();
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
            let rows = out.as_chunks_mut::<3>().0.iter_mut().zip(moved);
            if matches!(bounds, MorphBounds::Dense(..)) {
                // The input pass already included the omitted zero rows in its extrema.
                for (slot, (_, delta)) in rows { *slot = *delta; }
                return;
            }
            for (slot, (_, delta)) in rows {
                *slot = *delta;
                for axis in 0..3 {
                    min[axis] = min[axis].min(delta[axis]);
                    max[axis] = max[axis].max(delta[axis]);
                }
            }
        })?;
        let (min, max) = match bounds {
            MorphBounds::Shortest => (numbers(&min)?, numbers(&max)?),
            MorphBounds::Sparse => (json!(min), json!(max)),
            MorphBounds::Dense(low, high) => (json!(low), json!(high)),
        };
        self.attached[indices] = true;
        self.attached[values] = true;
        self.accessors.push(json!({
            "componentType": FLOAT,
            "count": vertices,
            "type": "VEC3",
            "min": min,
            "max": max,
            "sparse": {
                "count": moved.len(),
                "indices": { "bufferView": indices, "componentType": component },
                "values": { "bufferView": values },
            },
        }));
        Ok(self.accessors.len() - 1)
    }

    /// Borrow an accessor and its views from a source model, retaining sparse references
    /// and metadata. Start with an empty view map and reuse it only for this builder and source.
    /// On failure discard the builder because it may contain unused views.
    pub fn copy_accessor(&mut self, document: &Value, bytes: Chunk<'a>, index: usize,
        views: &mut std::collections::HashMap<usize, usize>) -> Result<usize, ReadError> {
        crate::Accessor::of(document, bytes, index)?;
        self.import_accessor(&document["accessors"][index], |bin, old| {
            match views.entry(old) {
                std::collections::hash_map::Entry::Occupied(e) => Some(*e.get()),
                std::collections::hash_map::Entry::Vacant(e) =>
                    Some(*e.insert(bin.copied_view(document, bytes, old)?)),
            }
        })
    }

    pub(crate) fn import_accessor(&mut self, source: &Value,
        mut resolve: impl FnMut(&mut Self, usize) -> Option<usize>) -> Result<usize, ReadError> {
        let mut a = source.clone();
        for path in ["/bufferView", "/sparse/indices/bufferView", "/sparse/values/bufferView"] {
            if let Some(v) = a.pointer_mut(path) {
                let old = crate::model::document::number(v, "bufferView")?;
                let new = resolve(self, old).ok_or_else(|| invalid(path, "cannot copy view"))?;
                *self.attached.get_mut(new).ok_or_else(|| invalid(path, "invalid view map"))? = true;
                *v = json!(new);
            }
        }
        self.accessors.push(a);
        Ok(self.accessors.len() - 1)
    }

    // Keep metadata and explicit defaults while replacing the storage of a dense stream.
    pub(crate) fn redirected_accessor(&mut self, source: &Value, view: usize, component: Component,
        kind: Dimensions, count: usize) -> Result<(), ReadError> {
        let id = self.accessor(view, component, kind, count, 0)?;
        let mut a = source.clone();
        a["bufferView"] = json!(view);
        a["byteOffset"] = json!(0);
        a["componentType"] = json!(component as u32);
        self.accessors[id] = a;
        Ok(())
    }

    /// Append `part` without copying its binary data. Return the base accessor index.
    /// Use [Self::append_mesh] to update a single mesh’s references in the same operation.
    pub fn append(&mut self, mut part: Bin<'a>) -> Result<usize, ReadError> {
        self.room(part.byte_length())?;
        self.data.seal();
        let (bytes, views, accessors) = (self.data.before, self.views.len(), self.accessors.len());
        part.relocate(bytes, views);
        self.data.before += part.byte_length();
        self.data.done.extend(part.data.done);
        if !part.data.words.is_empty() {
            self.data.done.push(Piece::Words(Cow::Owned(part.data.words)));
        }
        self.omitted_view_extensions |= part.omitted_view_extensions;
        self.attached.extend(part.attached);
        self.views.extend(part.views);
        self.accessors.extend(part.accessors);
        Ok(accessors)
    }

    // Transfer the relocated tables and their bytes together. Only the builder can change view IDs.
    pub(crate) fn into_streams(mut self, bytes: usize, views: usize) -> Streams<'a> {
        self.relocate(bytes, views);
        Streams { views: self.views, accessors: self.accessors, data: self.data }
    }

    fn relocate(&mut self, bytes:usize, views:usize) {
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


pub(crate) fn view_data<'a>(document: &Value, bytes: Chunk<'a>, at: usize) -> Option<&'a [u8]> {
    let view = document["bufferViews"].get(at)?;
    if view["buffer"] != 0 || document["buffers"][0].get("uri").is_some()
        || view.get("target").is_some_and(|v| v != ARRAY_BUFFER && v != ELEMENT_ARRAY_BUFFER)
        || (view["target"] == ELEMENT_ARRAY_BUFFER && view.get("byteStride").is_some()) {
        return None;
    }
    crate::accessor::whole(document, bytes, at).ok().filter(|v| !v.is_empty())
}
