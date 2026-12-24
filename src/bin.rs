// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! The binary chunk, and the buffer views and accessors that describe it.
//!
//! Held as 32-bit words: every view starts on four bytes as glTF requires, and a
//! view is filled as a typed slice rather than pushed a value at a time. Bytes that
//! arrive encoded, the pictures, are borrowed and copied once, into the file.

use std::borrow::Cow;

use serde_json::{json, Map, Value};

use crate::{ReadError, invalid};
use crate::chunk::{Chunk, Piece};

/// Unsigned 8-bit components.
pub const UNSIGNED_BYTE: u32 = 5121;
/// Unsigned 16-bit components.
pub const UNSIGNED_SHORT: u32 = 5123;
/// Unsigned 32-bit components.
pub const UNSIGNED_INT: u32 = 5125;
/// IEEE 754 single-precision components.
pub const FLOAT: u32 = 5126;

/// Vertex attribute buffer target.
pub const ARRAY_BUFFER: u32 = 34962;
/// Index buffer target.
pub const ELEMENT_ARRAY_BUFFER: u32 = 34963;

/// An f32 as the shortest decimal that reads back as the same f32, rather than widened to f64.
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

/// How wide a skin's joints are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JointWidth {
    /// Every set in shorts.
    Shorts,
    /// A set whose every joint fits a byte in bytes, any other in shorts.
    Narrowest,
}

#[derive(Default)]
/// A builder for aligned buffer views and their glTF accessor records.
pub struct Bin<'a> {
    words: Vec<u32>,
    done: Vec<Piece<'a>>,
    before: usize,
    /// Buffer view records in output order.
    pub views: Vec<Value>,
    /// Accessor records in output order.
    pub accessors: Vec<Value>,
}

impl<'a> Bin<'a> {
    /// Reserve storage for approximately this many bytes.
    pub fn with_capacity(bytes: usize) -> Bin<'a> {
        Bin { words: Vec::with_capacity(bytes / 4), ..Bin::default() }
    }

    /// The chunk's length in bytes.
    pub fn byte_length(&self) -> usize {
        self.before + self.words.len() * 4
    }

    /// The chunk's bytes, in order, as the pieces it was built from.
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

    /// The same chunk holding its own copy of every piece it borrowed.
    pub fn into_owned(self) -> Bin<'static> {
        let done = self
            .done
            .into_iter()
            .map(|piece| match piece {
                Piece::Words(words) => Piece::Words(Cow::Owned(words.into_owned())),
                Piece::Bytes(bytes) => Piece::Bytes(Cow::Owned(bytes.into_owned())),
            })
            .collect();
        Bin { words: self.words, done, before: self.before, views: self.views, accessors: self.accessors }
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

    fn grow(&mut self, words: usize) -> &mut [u32] {
        let at = self.words.len();
        self.words.resize(at + words, 0);
        &mut self.words[at..]
    }

    /// A view of `count` floats, filled by `fill`.
    pub fn view_f32(&mut self, count: usize, target: Option<u32>, fill: impl FnOnce(&mut [f32])) -> usize {
        let offset = self.offset();
        let words = self.grow(count);
        fill(&mut bytemuck::cast_slice_mut::<_, f32>(words)[..count]);
        self.push_view(offset, count * 4, target)
    }

    /// A view of `count` u32s, filled by `fill`.
    pub fn view_u32(&mut self, count: usize, target: Option<u32>, fill: impl FnOnce(&mut [u32])) -> usize {
        let offset = self.offset();
        fill(self.grow(count));
        self.push_view(offset, count * 4, target)
    }

    /// A view of `count` u16s, filled by `fill`, padded to four bytes.
    pub fn view_u16(&mut self, count: usize, target: Option<u32>, fill: impl FnOnce(&mut [u16])) -> usize {
        let offset = self.offset();
        let words = self.grow(count.div_ceil(2));
        fill(&mut bytemuck::cast_slice_mut::<_, u16>(words)[..count]);
        self.push_view(offset, count * 2, target)
    }

    /// A view over bytes already encoded.
    pub fn raw(&mut self, data: &'a [u8]) -> usize {
        let offset = self.offset();
        self.seal();
        self.before += data.len().next_multiple_of(4);
        self.done.push(Piece::Bytes(Cow::Borrowed(data)));
        self.push_view(offset, data.len(), None)
    }

    /// A view over the bytes the view `at` of `document` holds in its binary chunk `bytes`, with its stride and target;
    /// none where it lies in another buffer or past the chunk.
    pub fn copied_view(&mut self, document: &Value, bytes: impl Into<Chunk<'a>>, at: usize) -> Option<usize> {
        let view = document["bufferViews"].get(at)?;
        let (start, length) = (view["byteOffset"].as_u64().unwrap_or(0) as usize, view["byteLength"].as_u64()? as usize);
        if view["buffer"].as_u64().unwrap_or(0) != 0 {
            return None;
        }
        let made = self.raw(bytes.into().at(start..start.checked_add(length)?)?);
        for key in ["byteStride", "target"] {
            if let Some(v) = view.get(key) {
                self.views[made][key] = v.clone();
            }
        }
        Some(made)
    }

    /// An accessor over `view`.
    pub fn accessor(&mut self, view: usize, component: u32, kind: &str, count: usize) -> usize {
        self.accessors.push(json!({ "bufferView": view, "componentType": component, "count": count, "type": kind }));
        self.accessors.len() - 1
    }

    /// A vertex attribute of `count` elements of `width` floats each.
    pub fn floats(&mut self, kind: &str, width: usize, count: usize, fill: impl FnOnce(&mut [f32])) -> usize {
        let view = self.view_f32(count * width, Some(ARRAY_BUFFER), fill);
        self.accessor(view, FLOAT, kind, count)
    }

    /// A primitive's triangle corners, in shorts where its `vertices` all fit one and in words otherwise.
    pub fn indices(&mut self, vertices: usize, corners: &[u32]) -> Result<usize, ReadError> {
        if corners.is_empty() || !corners.len().is_multiple_of(3) || vertices > u32::MAX as usize
            || corners.iter().any(|&i| i as usize >= vertices) {
            return Err(invalid("/indices", "expected complete triangles with in-range vertex indices"));
        }
        if vertices <= u16::MAX as usize {
            let view = self.view_u16(corners.len(), Some(ELEMENT_ARRAY_BUFFER), |out| out.iter_mut().zip(corners).for_each(|(o, &i)| *o = i as u16));
            Ok(self.accessor(view, UNSIGNED_SHORT, "SCALAR", corners.len()))
        } else {
            let view = self.view_u32(corners.len(), Some(ELEMENT_ARRAY_BUFFER), |out| out.copy_from_slice(corners));
            Ok(self.accessor(view, UNSIGNED_INT, "SCALAR", corners.len()))
        }
    }

    /// `JOINTS_n` and `WEIGHTS_n` into `attributes`, from each vertex's `width` joints and as many weights, `width` a
    /// multiple of four, four a set, each set's joints as `wide` says.
    ///
    /// Require finite components in 0..=1 and unit sums within 0.0001 for newly authored data.
    /// Input readers preserve the stored sums so consumers can apply their own acceptance policy.
    pub fn influences(&mut self, attributes: &mut Map<String, Value>, joints: &[u16], weights: &[f32], width: usize, wide: JointWidth) -> Result<(), ReadError> {
        if width == 0 || !width.is_multiple_of(4) || joints.is_empty() || !joints.len().is_multiple_of(width)
            || joints.len() != weights.len() || weights.iter().any(|v| !(0.0..=1.0).contains(v)) {
            return Err(invalid("/attributes", "invalid influence shape or weight"));
        }
        if weights.chunks_exact(width).any(|v| (v.iter().sum::<f32>()-1.0).abs()>0.0001) {
            return Err(invalid("/attributes", "invalid weights, expected unit sum"));
        }
        let count = joints.len() / width;
        for set in 0..width / 4 {
            let quad = |v: usize| -> [u16; 4] { joints[v * width + set * 4..][..4].try_into().expect("four joints a set") };
            let at = if wide == JointWidth::Narrowest && (0..count).all(|v| quad(v).iter().all(|&j| j <= u8::MAX as u16)) {
                let view = self.view_u32(count, Some(ARRAY_BUFFER), |out| each_vertex(out, |v| [u32::from_le_bytes(quad(v).map(|j| j as u8))]));
                self.accessor(view, UNSIGNED_BYTE, "VEC4", count)
            } else {
                let view = self.view_u16(count * 4, Some(ARRAY_BUFFER), |out| each_vertex(out, quad));
                self.accessor(view, UNSIGNED_SHORT, "VEC4", count)
            };
            let weighed = self.floats("VEC4", 4, count, |out| each_vertex(out, |v| -> [f32; 4] { weights[v * width + set * 4..][..4].try_into().expect("four weights a set") }));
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
        let view = self.view_f32(matrices.len() * 16, None, |out| out.copy_from_slice(matrices.as_flattened()));
        Ok(self.accessor(view, FLOAT, "MAT4", matrices.len()))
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
        if moved.is_empty() || vertices > u32::MAX as usize || moved.windows(2).any(|w| w[0].0 >= w[1].0)
            || moved.iter().any(|(i, v)| *i as usize >= vertices || v.iter().any(|x| !x.is_finite())) {
            return Err(invalid("/sparse", "expected finite, strictly increasing in-range deltas"));
        }
        let indices = self.view_u32(moved.len(), None, |out| {
            for (slot, (at, _)) in out.iter_mut().zip(moved) {
                *slot = *at;
            }
        });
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
        });
        self.accessors.push(json!({
            "componentType": FLOAT,
            "count": vertices,
            "type": "VEC3",
            "min": numbers(&min)?,
            "max": numbers(&max)?,
            "sparse": {
                "count": moved.len(),
                "indices": { "bufferView": indices, "componentType": UNSIGNED_INT },
                "values": { "bufferView": values },
            },
        }));
        Ok(self.accessors.len() - 1)
    }

    /// Appends `part`, whose views and accessors number from zero, without copying
    /// its data, and returns the index its first accessor now has.
    pub fn append(&mut self, part: Bin<'a>) -> usize {
        self.seal();
        let (bytes, views, accessors) = (self.before, self.views.len(), self.accessors.len());
        self.before += part.byte_length();
        self.done.extend(part.done);
        if !part.words.is_empty() {
            self.done.push(Piece::Words(Cow::Owned(part.words)));
        }
        for mut view in part.views {
            view["byteOffset"] = json!(view["byteOffset"].as_u64().unwrap_or(0) as usize + bytes);
            self.views.push(view);
        }
        let shift = |v: Option<&mut Value>| {
            if let Some(v) = v && let Some(at) = v.as_u64() {
                *v = json!(at as usize + views);
            }
        };
        for mut accessor in part.accessors {
            shift(accessor.get_mut("bufferView"));
            if let Some(sparse) = accessor.get_mut("sparse") {
                shift(sparse.get_mut("indices").and_then(|i| i.get_mut("bufferView")));
                shift(sparse.get_mut("values").and_then(|v| v.get_mut("bufferView")));
            }
            self.accessors.push(accessor);
        }
        accessors
    }

    fn push_view(&mut self, offset: usize, length: usize, target: Option<u32>) -> usize {
        let mut view = json!({ "buffer": 0, "byteOffset": offset, "byteLength": length });
        if let Some(target) = target {
            view["target"] = json!(target);
        }
        self.views.push(view);
        self.views.len() - 1
    }
}



fn each_vertex<T: Copy, const W: usize>(out: &mut [T], each: impl Fn(usize) -> [T; W]) {
    for (k, slot) in out.as_chunks_mut::<W>().0.iter_mut().enumerate() {
        slot.copy_from_slice(&each(k));
    }
}

/// Shifts every accessor index `mesh` names by `base`.
pub fn rebase(mesh: &mut Value, base: usize) {
    let shift = |v: &mut Value| {
        if let Some(at) = v.as_u64() {
            *v = json!(at as usize + base);
        }
    };
    for primitive in mesh["primitives"].as_array_mut().into_iter().flatten() {
        primitive["attributes"].as_object_mut().into_iter().flat_map(|a| a.values_mut()).for_each(shift);
        if let Some(indices) = primitive.get_mut("indices") {
            shift(indices);
        }
        primitive.get_mut("targets").and_then(Value::as_array_mut).into_iter().flatten().filter_map(Value::as_object_mut).flat_map(|t| t.values_mut()).for_each(shift);
    }
}
