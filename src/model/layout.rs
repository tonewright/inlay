// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Physical layout shared by editable and read-only documents.

use std::ops::Range;
use serde::{Deserialize, Deserializer, de::{Visitor, MapAccess, value::MapAccessDeserializer}};
use serde_json::Value;
use crate::{ReadError, Result, invalid};
use super::document::{number, byte_field};

// Absent optional fields use their defaults. Explicit null is invalid for these numeric records.
pub(crate) fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

// Derived structs also accept positional sequences. glTF records must be JSON objects.
pub(crate) struct Object<T>(pub T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct Record<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for Record<T> {
            type Value = Object<T>;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("a glTF object") }
            fn visit_map<A: MapAccess<'de>>(self, a: A) -> std::result::Result<Self::Value, A::Error> {
                T::deserialize(MapAccessDeserializer::new(a)).map(Object)
            }
        }
        d.deserialize_map(Record(std::marker::PhantomData))
    }
}

impl<T> std::ops::Deref for Object<T> {
    type Target = T;
    fn deref(&self) -> &T { &self.0 }
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub(crate) struct View {
    buffer: usize,
    #[serde(default)]
    byte_offset: usize,
    byte_length: usize,
    #[serde(default, deserialize_with = "present")]
    byte_stride: Option<usize>,
}

pub(crate) trait Views {
    fn layout(&self, index: usize, room: usize) -> Result<(View, usize)>;
}

pub(crate) struct ViewTable<'a> {
    entries: &'a Value,
    declared: usize,
}

impl<'a> ViewTable<'a> {
    pub(crate) fn new(doc:&'a Value, room:usize) -> Result<Self> {
        Ok(Self { entries:&doc["bufferViews"],declared:declared(doc,room)? })
    }
}

impl Views for ViewTable<'_> {
    fn layout(&self, index:usize, room:usize) -> Result<(View,usize)> {
        Ok((View::at(self.entries,index)?,self.declared.min(room)))
    }
}

impl Views for Value {
    fn layout(&self, index: usize, room: usize) -> Result<(View, usize)> {
        Ok((View::at(&self["bufferViews"],index)?,declared(self,room)?))
    }
}

pub(crate) fn declared(doc:&Value, room:usize) -> Result<usize> {
    match doc.get("buffers") {
        None => Ok(room),
        Some(buffers) => Ok(number(&buffers[0]["byteLength"], "buffer length")?.min(room)),
    }
}

impl View {
    fn at(entries:&Value, index:usize) -> Result<Self> {
        Self::parse(entries.get(index).ok_or_else(|| ReadError::Malformed(format!("missing bufferViews[{index}]")))?)
    }

    fn parse(v:&Value) -> Result<Self> {
        Ok(Self {
            buffer: byte_field(v, "buffer")?,
            byte_offset: byte_field(v, "byteOffset")?,
            byte_length: number(&v["byteLength"], "byteLength")?,
            byte_stride: v.get("byteStride").map(|v| number(v, "byteStride")).transpose()?,
        })
    }

    pub(crate) fn extent(v:&Value, i:usize, declared:usize) -> Result<Range<usize>> {
        let view = Self::parse(v)?;
        Ok(view.range(i,declared,0,view.byte_length)?.0)
    }
}

const MAX_BYTE_STRIDE: usize = 252;

pub(crate) fn valid_stride(bytes: usize) -> bool {
    (4..=MAX_BYTE_STRIDE).contains(&bytes) && bytes.is_multiple_of(4)
}

impl View {
    fn range(self, view: usize, declared: usize, offset: usize, length: usize) -> Result<(Range<usize>, usize)> {
        if self.buffer != 0 {
            return Err(ReadError::Unsupported("a buffer other than the binary chunk".into()));
        }
        let start = self.byte_offset;
        let size = self.byte_length;
        if self.byte_stride.is_some_and(|s| !valid_stride(s)) {
            return Err(ReadError::Malformed(format!("byteStride must be a multiple of 4 from 4 to {MAX_BYTE_STRIDE}")));
        }
        if start.checked_add(size).is_none_or(|end| end > declared) || offset.checked_add(length).is_none_or(|end| end > size) {
            return Err(ReadError::Malformed(format!("bufferViews[{view}] exceeds the available bytes")));
        }
        Ok((start + offset..start + offset + length, self.byte_stride.unwrap_or(0)))
    }
}

pub(crate) fn span(doc: &impl Views, bin: usize, view: usize, offset: usize, length: usize) -> Result<(Range<usize>, usize)> {
    let (layout, declared) = doc.layout(view, bin)?;
    layout.range(view, declared, offset, length)
}

pub(crate) fn laid(doc: &impl Views, bin: usize, view: usize, offset: usize, count: usize, element: usize) -> Result<(Range<usize>, usize)> {
    let (layout, declared) = doc.layout(view, bin)?;
    let stride = layout.byte_stride.unwrap_or(element);
    if stride < element {
        return Err(ReadError::Malformed(format!("byteStride {stride} is smaller than the {element}-byte element")));
    }
    let length = match count {
        0 => Some(0),
        n => stride.checked_mul(n - 1).and_then(|l| l.checked_add(element)),
    }.ok_or_else(|| ReadError::Malformed(format!("bufferViews[{view}] exceeds the available bytes")))?;
    Ok((layout.range(view, declared, offset, length)?.0, stride))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Descriptor {
    pub count: usize,
    #[serde(rename = "type", deserialize_with = "width")]
    pub width: usize,
    pub component_type: u64,
    #[serde(default)]
    pub normalized: bool,
    #[serde(default, deserialize_with = "present")]
    pub buffer_view: Option<usize>,
    #[serde(default, deserialize_with = "present")]
    pub byte_offset: Option<usize>,
    #[serde(default, deserialize_with = "present")]
    pub sparse: Option<Object<Overlay>>,
}

#[derive(Deserialize)]
pub(crate) struct Overlay {
    pub count: usize,
    pub indices: Object<Ids>,
    pub values: Object<Values>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Ids {
    pub component_type: u64,
    pub buffer_view: usize,
    #[serde(default)]
    pub byte_offset: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Values {
    pub buffer_view: usize,
    #[serde(default)]
    pub byte_offset: usize,
}

pub(crate) fn width_of(kind: &str) -> Result<usize> {
    crate::Dimensions::try_from(kind).map(crate::Dimensions::width)
}

fn width<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<usize, D::Error> {
    struct Width;
    impl Visitor<'_> for Width {
        type Value = usize;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("an accessor type") }
        fn visit_str<E: serde::de::Error>(self, kind: &str) -> std::result::Result<usize, E> {
            crate::Dimensions::parse(kind).map(crate::Dimensions::width)
                .ok_or_else(|| E::invalid_value(serde::de::Unexpected::Str(kind), &self))
        }
    }
    d.deserialize_str(Width)
}

pub(crate) fn extended(a: &Value) -> bool {
    a.get("extensions").is_some() || a.get("sparse").is_some_and(|s|
                s.get("extensions").is_some() || s["indices"].get("extensions").is_some()
                || s["values"].get("extensions").is_some())
}

pub(crate) fn size_of(component: u64) -> Result<usize> {
    crate::Component::try_from(component).map(crate::Component::bytes)
}

pub(crate) fn element_size(a: &Value) -> Result<usize> {
    Ok(size_of(a["componentType"].as_u64().unwrap_or(0))? * width_of(a["type"].as_str().unwrap_or(""))?)
}

pub(crate) fn validate_layout(doc: &Value, a: &Value, path: &str) -> Result<()> {
    let aligned = |info: &Value, size: usize, sparse: bool| -> Result<()> {
        let v = number(&info["bufferView"], "bufferView")?;
        let view = &doc["bufferViews"][v];
        let offset = byte_field(info, "byteOffset")?;
        let start = byte_field(view, "byteOffset")?;
        if !offset.is_multiple_of(size) || !start.is_multiple_of(size) {
            return Err(invalid(path, "misaligned accessor"));
        }
        if sparse && (view.get("byteStride").is_some() || view.get("target").is_some()) {
            return Err(invalid(path, "sparse bufferView must be tightly packed with no target"));
        }
        Ok(())
    };
    let component = |v: &Value, suffix: &str| {
        let code = &v["componentType"];
        code.as_u64().and_then(|n| size_of(n).ok())
            .ok_or_else(|| invalid(format!("{path}{suffix}/componentType"), format!("invalid component {code}")))
    };
    if a.get("bufferView").is_some() { aligned(a, component(a, "")?, false)?; }
    if let Some(s) = a.get("sparse") {
        aligned(&s["indices"], component(&s["indices"], "/sparse/indices")?, true)?;
        aligned(&s["values"], component(a, "")?, true)?;
    }
    if a.get("bufferView").is_none() && a.get("sparse").is_none() {
        return Err(invalid(path, "unbacked accessor"));
    }
    Ok(())
}

// Both the view and the accessor must start on a four-byte boundary.
pub(crate) fn vertex_aligned(start: usize, offset: usize, stride: usize) -> bool {
    start.is_multiple_of(4) && offset.is_multiple_of(4) && stride.is_multiple_of(4)
}
