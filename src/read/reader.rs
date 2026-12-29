// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Read geometry without allocating an editable JSON tree.

use crate::model::format::mode;
use std::collections::BTreeMap;
use serde::Deserialize;
use crate::{Accessor, Result, invalid, model::layout::{Descriptor, Object, View, Views}};

/// Read-only mesh and accessor index over a borrowed GLB.
///
/// Choose this path for geometry extraction. It skips unrelated JSON, including transforms, materials
/// and extras. It checks container lengths up front and resolves physical ranges on access. Use
/// [crate::Parsed::validated] for geometry checks and [crate::Parsed::check_position_edit]
/// to check whether the selected positions share storage.
///
/// ```
/// use inlay::{GeometryReader, ReadError};
/// fn load(bytes: &[u8]) -> Result<Vec<[f32; 3]>, ReadError> {
///     GeometryReader::of(bytes)?.positions(0)
/// }
/// ```
pub struct GeometryReader<'a> {
    limits: crate::Limits,
    index: Index,
    bin: &'a [u8],
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Index {
    asset: Object<Asset>,
    #[serde(default, deserialize_with = "crate::model::layout::present")]
    buffers: Option<Vec<Object<Buffer>>>,
    #[serde(default)]
    buffer_views: Vec<Object<View>>,
    #[serde(default)]
    accessors: Vec<Object<Descriptor>>,
    #[serde(default)]
    meshes: Vec<Object<Mesh>>,
}

#[derive(Deserialize)]
struct Asset { version: String }

#[derive(Deserialize)]
struct Buffer {
    #[serde(rename = "byteLength")]
    size: usize,
    #[serde(default, deserialize_with = "crate::model::layout::present")]
    uri: Option<serde::de::IgnoredAny>,
}

#[derive(Deserialize)]
struct Mesh {
    #[serde(default, deserialize_with = "crate::model::layout::present")]
    name: Option<String>,
    primitives: Vec<Object<Primitive>>,
}

#[derive(Deserialize)]
struct Primitive {
    attributes: BTreeMap<String, usize>,
    #[serde(default, deserialize_with = "crate::model::layout::present")]
    indices: Option<usize>,
    #[serde(default, deserialize_with = "crate::model::layout::present")]
    mode: Option<u32>,
    #[serde(default)]
    targets: Vec<Object<Target>>,
}

#[derive(Deserialize)]
struct Target {
    #[serde(rename = "POSITION")]
    #[serde(default, deserialize_with = "crate::model::layout::present")]
    position: Option<usize>,
}

impl Views for Index {
    fn layout(&self, index: usize, room: usize) -> Result<(View, usize)> {
        let view = self.buffer_views.get(index).ok_or_else(|| invalid("/bufferViews", format!("missing view {index}")))?;
        Ok((view.0, room))
    }
}

impl<'a> GeometryReader<'a> {
    /// Index embedded geometry. Borrow the BIN and exclude final alignment bytes from all reads.
    pub fn of(bytes: &'a [u8]) -> Result<Self> {
        Self::of_with_limits(bytes, crate::Limits::default())
    }

    /// Apply the padded JSON byte limit before parsing. Geometry readers retain the output budget.
    pub fn of_with_limits(bytes: &'a [u8], limits: crate::Limits) -> Result<Self> {
        let (json, bin) = crate::glb::parts(bytes)?;
        limits.json(json)?;
        let Object(index) = serde_json::from_slice::<Object<Index>>(json).map_err(crate::error::json_error)?;
        use crate::model::document::Buffer as Declaration;
        let buffer = match index.buffers.as_deref() {
            None if index.buffer_views.is_empty() => Declaration::Absent,
            None => return Err(invalid("/buffers", "buffer views require an embedded buffer")),
            Some([b]) if b.uri.is_none() => Declaration::Embedded(Some(b.size as u64)),
            _ => Declaration::Unsupported,
        };
        let size = crate::model::document::check_header(Some(&index.asset.version), buffer, bin.len())?;
        let bin = &bin[..size];
        Ok(Self { limits, index, bin })
    }

    /// Mesh names in storage order, with None for unnamed meshes.
    pub fn mesh_names(&self) -> impl ExactSizeIterator<Item = Option<&str>> {
        self.index.meshes.iter().map(|m| m.name.as_deref())
    }

    /// Resolve one accessor against the borrowed binary data. Reuse it for repeated range reads.
    pub fn accessor(&self, id: usize) -> Result<Accessor<'a>> {
        let a = self.index.accessors.get(id).ok_or_else(|| invalid("/accessors", format!("missing accessor {id}")))?;
        Accessor::resolve(&self.index, self.bin.into(), id, a).map(|a| a.limited(self.limits))
    }

    fn primitives(&self, mesh: usize) -> Result<&[Object<Primitive>]> {
        self.index.meshes.get(mesh).map(|m| m.primitives.as_slice()).filter(|p| !p.is_empty())
            .ok_or_else(|| invalid(format!("/meshes/{mesh}"), "missing mesh or primitive"))
    }

    fn primitive(&self, mesh: usize, primitive: usize) -> Result<&Object<Primitive>> {
        self.primitives(mesh)?.get(primitive)
            .ok_or_else(|| invalid(format!("/meshes/{mesh}/primitives/{primitive}"), "missing primitive"))
    }

    /// Resolve a named attribute, including custom semantics, without converting any components.
    pub fn attribute(&self, mesh: usize, primitive: usize, name: &str) -> Result<Accessor<'a>> {
        let p = self.primitive(mesh, primitive)?;
        let id = p.attributes.get(name)
            .ok_or_else(|| invalid(format!("/meshes/{mesh}/primitives/{primitive}/attributes/{}",crate::model::document::pointer_token(name)), "missing attribute"))?;
        self.accessor(*id)
    }

    /// Read dense, finite mesh-local float32 positions in primitive order.
    pub fn positions(&self, mesh: usize) -> Result<Vec<[f32; 3]>> {
        let count = self.primitives(mesh)?.len();
        super::geometry::decode_positions(count, |i| self.attribute(mesh, i, "POSITION"))
    }

    /// Read unsigned corner indices for an indexed triangle primitive. Check winding-order counts and vertex range.
    pub fn triangle_indices(&self, mesh: usize, primitive: usize) -> Result<Vec<u32>> {
        let p = self.primitive(mesh, primitive)?;
        let path = format!("/meshes/{mesh}/primitives/{primitive}/indices");
        let a = self.accessor(p.indices.ok_or_else(|| invalid(&path, "missing indices"))?)?;
        if p.mode.is_some_and(|m| m != mode::TRIANGLES as u32) || !a.count().is_multiple_of(3) {
            return Err(invalid(path, "expected complete triangles"));
        }
        let n = self.attribute(mesh, primitive, "POSITION")?.count();
        let mut out = Vec::new();
        super::geometry::indices(&a, n, &path, Some(&mut out))?;
        Ok(out)
    }

    /// Resolve dense or sparse float32 XYZ deltas and check the count against the primitive.
    pub fn morph_positions(&self, mesh: usize, primitive: usize, target: usize) -> Result<Accessor<'a>> {
        let p = self.primitive(mesh, primitive)?;
        let id = p.targets.get(target).and_then(|t| t.position)
            .ok_or_else(|| invalid(format!("/meshes/{mesh}/primitives/{primitive}/targets/{target}"), "missing POSITION"))?;
        let a = self.accessor(id)?;
        a.check_morph(self.attribute(mesh, primitive, "POSITION")?.count(), || format!("/accessors/{id}"))?;
        Ok(a)
    }
}
