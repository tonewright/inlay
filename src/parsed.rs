// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Read a GLB from bytes or from a document and its binary segments.

use crate::format::FLOAT;
use crate::glb::parts;
use std::borrow::Cow;

use serde_json::Value;

use super::accessor::Accessor;
use super::ReadError;
use crate::chunk::{Chunk, Held, Piece};

/// A JSON document and its optional binary buffer.
pub struct Parsed<'a> {
    limits: crate::Limits,
    document: Cow<'a, Value>,
    bin: Held<'a>,
    original: Option<&'a [u8]>,
    original_json: Option<&'a [u8]>,
}

impl<'a> Parsed<'a> {
    /// Parse a GLB, check framing and buffer declarations, and borrow the original bytes.
    /// Use [Self::validated] to check geometry as well.
    #[inline]
    pub fn of(data: &'a [u8]) -> Result<Parsed<'a>, ReadError> {
        Self::of_with_limits(data, crate::Limits::default())
    }

    /// Apply the padded JSON byte limit before parsing. Geometry readers retain the output budget.
    #[inline]
    pub fn of_with_limits(data: &'a [u8], limits: crate::Limits) -> Result<Parsed<'a>, ReadError> {
        let (json, bin) = parts(data)?;
        limits.json(json)?;
        let document = decode(json, bin)?;
        Ok(Parsed { limits, document: Cow::Owned(document), bin: Held::Whole(Cow::Borrowed(bin)), original: Some(data), original_json: Some(json) })
    }

    /// Assemble a document from trusted, four-byte-aligned pieces. Each view must fit a single piece.
    pub fn built(document: Cow<'a, Value>, pieces: Vec<Piece<'a>>) -> Parsed<'a> {
        Parsed { limits: crate::Limits::default(), document, bin: Held::pieces(pieces), original: None, original_json: None }
    }

    pub(crate) fn from_cached(document: &'a Value, pieces: Vec<Piece<'a>>, json: Option<&'a str>) -> Self {
        Self { original_json: json.map(str::as_bytes), ..Self::built(Cow::Borrowed(document), pieces) }
    }

    pub(crate) fn limits(&self) -> crate::Limits { self.limits }

    pub(crate) fn same_document(&self, other: &Parsed<'_>) -> bool {
        (self.original_json.is_some() && self.original_json == other.original_json)
            || self.document() == other.document()
    }

    /// The glTF document.
    pub fn document(&self) -> &Value {
        &self.document
    }

    /// Access the JSON document for editing. This invalidates the original JSON bytes
    /// even if you make no changes. Call [Self::validate] after editing geometry references.
    pub fn document_mut(&mut self) -> &mut Value {
        self.original = None;
        self.original_json = None;
        self.document.to_mut()
    }

    /// Borrow the binary chunk. A JSON-only GLB returns an empty chunk.
    pub fn bin(&self) -> Chunk<'_> {
        self.bin.chunk()
    }

    // A binary edit preserves the original JSON spelling, but invalidates whole-file reuse.
    pub(crate) fn bin_mut(&mut self) -> &mut [u8] {
        self.original = None;
        self.bin.to_mut()
    }

    pub(crate) fn patched_bytes(&self, patch: impl FnOnce(&mut [u8])) -> Result<Vec<u8>, ReadError> {
        let mut bytes = self.to_bytes()?;
        // Both file-backed and segmented BINs already include their four-byte padding.
        let start = bytes.len() - self.bin().len();
        patch(&mut bytes[start..]);
        Ok(bytes)
    }

    pub(crate) fn borrowed(&self) -> Parsed<'_> {
        let bin = match &self.bin {
            Held::Whole(b) => Held::Whole(Cow::Borrowed(b)),
            Held::Pieces { pieces, .. } => Held::pieces(pieces.iter().map(Piece::lent).collect()),
        };
        Parsed { limits:self.limits, document:Cow::Borrowed(self.document()), bin,
            original:self.original, original_json:self.original_json }
    }

    pub(crate) fn append_streams(&mut self, part:crate::Bin<'static>) -> Result<usize,ReadError> {
        let doc = self.document();
        let start = self.bin().len();
        let bad = || crate::invalid("/buffers", "expected one aligned embedded buffer and accessor tables");
        let view = doc["bufferViews"].as_array().ok_or_else(bad)?.len();
        let accessor = doc["accessors"].as_array().ok_or_else(bad)?.len();
        if !doc["buffers"].as_array().is_some_and(|b| b.len() == 1 && b[0].get("uri").is_none())
            || doc["buffers"][0]["byteLength"].as_u64().is_none_or(|n| !crate::glb::matches_bin_length(n, start))
            || !start.is_multiple_of(4) { return Err(bad()); }
        let length = start.saturating_add(part.byte_length());
        crate::glb::length(0,length).map_err(|_| crate::invalid("/buffers","appended data too large"))?;
        let crate::bin::Streams { views, accessors, data } = part.into_streams(start, view);
        self.bin.append(data.into_pieces());
        let doc = self.document_mut();
        doc["buffers"][0]["byteLength"] = length.into();
        doc["bufferViews"].as_array_mut().unwrap().extend(views);
        doc["accessors"].as_array_mut().unwrap().extend(accessors);
        Ok(accessor)
    }

    /// Resolve accessor `at` against the binary chunk.
    pub fn accessor(&self, at: usize) -> Result<Accessor<'_>, ReadError> {
        Accessor::of(&self.document, self.bin(), at).map(|a| a.limited(self.limits))
    }

    /// Borrow the bytes of a buffer view, such as an embedded image.
    pub fn view(&self, view: usize) -> Result<&[u8], ReadError> {
        super::accessor::whole(&self.document, self.bin(), view)
    }

    pub(crate) fn original_bytes(&self) -> Option<&[u8]> { self.original }

    pub(crate) fn json_text(&self) -> Result<Cow<'_, str>, ReadError> {
        match self.original_json {
            Some(original) => std::str::from_utf8(original).map(Cow::Borrowed).map_err(|e| ReadError::Malformed(e.to_string())),
            None => Ok(Cow::Owned(self.document.to_string())),
        }
    }

    /// Stream a GLB to a caller-owned writer without allocating an output file in memory.
    /// If writing fails, discard the partial output. Unchanged files use their original bytes.
    pub fn write_to(&self, out: &mut impl std::io::Write) -> Result<(), ReadError> {
        if let Some(data)=self.original {return out.write_all(data).map_err(ReadError::Io);}
        let json=self.json_text()?;
        let bin=self.bin();
        crate::glb::write(out,&json,bin.len(),bin.runs()).map_err(ReadError::Io)
    }

    /// Serialize the model into a new GLB byte vector.
    pub fn to_bytes(&self) -> Result<Vec<u8>, ReadError> {
        if let Some(original) = self.original { return Ok(original.to_vec()); }
        let json = self.json_text()?;
        let bin = self.bin();
        let err = |e: std::io::Error| ReadError::Malformed(e.to_string());
        let mut out = Vec::with_capacity(crate::glb::length(json.len(), bin.len()).map_err(err)?);
        crate::glb::write(&mut out, &json, bin.len(), bin.runs()).map_err(err)?;
        Ok(out)
    }

    /// Access a named attribute, including custom semantics, without converting its data.
    pub fn attribute(&self, mesh: usize, primitive: usize, semantic: &str) -> Result<Accessor<'_>, ReadError> {
        let p = &self.document["meshes"][mesh]["primitives"][primitive];
        self.accessor(crate::document::attribute_id(p, semantic)?)
    }

    /// Ordered vertex identifiers from unsigned scalars or the first lane of float attributes.
    /// Float IDs must be integers in 0..2²⁴. Repeated IDs are preserved for split vertices.
    pub fn vertex_ids(&self, mesh: usize, primitive: usize, semantic: &str) -> Result<Vec<u32>, ReadError> {
        let ids = self.attribute(mesh, primitive, semantic)?;
        if ids.count() != self.attribute(mesh, primitive, "POSITION")?.count() {
            return Err(ReadError::Malformed("vertex ID count differs from POSITION".into()));
        }
        crate::budget(ids.count(), 4, self.limits.decoded_bytes)?;
        if ids.component_type() == FLOAT && matches!(ids.width(), 1 | 4) {
            const ID_LIMIT: f32 = (1u32 << f32::MANTISSA_DIGITS) as f32;
            let mut values = vec![[0.0]; ids.count()];
            ids.floats(0..ids.count(), &mut values)?;
            return values.into_iter().map(|[v]| {
                if (0.0..ID_LIMIT).contains(&v) && v.fract() == 0.0 { Ok(v as u32) }
                else { Err(ReadError::Malformed("vertex ID is not an exact 24-bit integer".into())) }
            }).collect();
        }
        let mut out = vec![0; ids.count()];
        ids.index_range(0..ids.count(), &mut out)?;
        Ok(out)
    }
}

/// Decode one JSON document and borrow its padded BIN chunk. Refuse unhandled chunks.
pub fn chunks(data: &[u8]) -> Result<(Value, &[u8]), ReadError> {
    let (json, bin) = parts(data)?;
    Ok((decode(json, bin)?, bin))
}

#[inline]
fn decode(json: &[u8], bin: &[u8]) -> Result<Value, ReadError> {
    let document: Value = serde_json::from_slice(json).map_err(|e| ReadError::Malformed(format!("JSON: {e}")))?;
    use crate::document::Buffer;
    let buffer = match document.get("buffers") {
        None => Buffer::Absent,
        Some(Value::Array(b)) if b.len() == 1 && b[0].get("uri").is_none() =>
            Buffer::Embedded(b[0]["byteLength"].as_u64()),
        _ => Buffer::Unsupported,
    };
    crate::document::check_header(document["asset"]["version"].as_str(), buffer, bin.len())?;
    Ok(document)
}
