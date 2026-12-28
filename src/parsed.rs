// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Read a GLB from bytes or from a document and its binary segments.

use crate::format::FLOAT;
use crate::glb::{FILE_HEADER, CHUNK_HEADER, JSON_OFFSET};
use std::borrow::Cow;

use serde_json::Value;

use super::accessor::Accessor;
use super::ReadError;
use crate::chunk::{Chunk, Held, Piece};

/// A JSON document and its optional binary buffer.
pub struct Parsed<'a> {
    pub(crate) limits: crate::Limits,
    pub(crate) document: Cow<'a, Value>,
    pub(crate) bin: Held<'a>,
    pub(crate) original: Option<&'a [u8]>,
    pub(crate) original_json: Option<&'a [u8]>,
}

impl<'a> Parsed<'a> {
    /// Parse a GLB, check framing and buffer declarations, and borrow the original bytes.
    /// Use [Self::validated] to check geometry as well.
    pub fn of(data: &'a [u8]) -> Result<Parsed<'a>, ReadError> {
        Self::of_with_limits(data, crate::Limits::default())
    }

    /// Apply the padded JSON byte limit before parsing. Geometry readers retain the output budget.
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

    pub(crate) fn borrowed(&self) -> Parsed<'_> {
        let bin = match &self.bin {
            Held::Whole(b) => Held::Whole(Cow::Borrowed(b)),
            Held::Pieces { pieces, .. } => Held::pieces(pieces.iter().map(Piece::lent).collect()),
        };
        Parsed { limits:self.limits, document:Cow::Borrowed(self.document()), bin,
            original:self.original, original_json:self.original_json }
    }

    pub(crate) fn append_streams(&mut self, mut part:crate::Bin<'static>) -> Result<usize,ReadError> {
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
        part.relocate(start,view);
        let views = std::mem::take(&mut part.views);
        let accessors = std::mem::take(&mut part.accessors);
        self.bin.append(part.into_pieces());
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
        let id = self.document["meshes"][mesh]["primitives"][primitive]["attributes"][semantic]
            .as_u64().ok_or_else(|| ReadError::Malformed(format!("missing {semantic}")))?;
        self.accessor(id as usize)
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

fn word(data: &[u8], at: usize) -> Result<usize, ReadError> {
    data.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize)
        .ok_or_else(|| ReadError::Malformed("truncated GLB header".into()))
}

pub(crate) fn header(data: &[u8]) -> Result<(usize, usize), ReadError> {
    if data.get(..4) != Some(b"glTF") || word(data, 4)? != 2 || data.get(FILE_HEADER + 4..JSON_OFFSET) != Some(b"JSON") {
        return Err(ReadError::Malformed("invalid GLB 2.0 header".into()));
    }
    let (total, len) = (word(data, 8)?, word(data, FILE_HEADER)?);
    if total < JSON_OFFSET || !total.is_multiple_of(4) || !len.is_multiple_of(4) || len > total - JSON_OFFSET {
        return Err(ReadError::Malformed("invalid JSON chunk length".into()));
    }
    Ok((total,len))
}

/// Return the padded JSON range of a complete GLB.
pub fn json_chunk(data: &[u8]) -> Result<std::ops::Range<usize>, ReadError> {
    let (total, len) = header(data)?;
    if total != data.len() { return Err(ReadError::Malformed("invalid GLB length".into())); }
    Ok(JSON_OFFSET..JSON_OFFSET + len)
}

pub(crate) fn parts(data: &[u8]) -> Result<(&[u8], &[u8]), ReadError> {
    let json = json_chunk(data)?;
    let at = json.end;
    let bin = if data.len() == at { &[][..] } else {
        let tail = &data[at..];
        let len = word(tail, 0)?;
        if tail.get(4..CHUNK_HEADER) != Some(b"BIN\0") || len % 4 != 0 || len != tail.len() - CHUNK_HEADER {
            return Err(ReadError::Malformed("invalid BIN length or unexpected chunk".into()));
        }
        &tail[CHUNK_HEADER..]
    };
    Ok((&data[json], bin))
}

/// Decode one JSON document and borrow its padded BIN chunk. Refuse unhandled chunks.
pub fn chunks(data: &[u8]) -> Result<(Value, &[u8]), ReadError> {
    let (json, bin) = parts(data)?;
    Ok((decode(json, bin)?, bin))
}

fn decode(json: &[u8], bin: &[u8]) -> Result<Value, ReadError> {
    let document: Value = serde_json::from_slice(json).map_err(|e| ReadError::Malformed(format!("JSON: {e}")))?;
    let buffers = document.get("buffers");
    let embedded = buffers.and_then(Value::as_array)
        .filter(|b| b.len() == 1 && b[0].get("uri").is_none())
        .map(|b| b[0]["byteLength"].as_u64());
    check_header(document["asset"]["version"].as_str(), buffers.is_some(), embedded, bin.len())?;
    Ok(document)
}

pub(crate) fn check_header(version: Option<&str>, buffers: bool, embedded: Option<Option<u64>>, size: usize) -> Result<(), ReadError> {
    if version != Some("2.0") {
        return Err(ReadError::Unsupported("asset version other than 2.0".into()));
    }
    if !buffers && size == 0 { return Ok(()); }
    let declared = embedded.ok_or_else(|| ReadError::Unsupported("expected a single embedded buffer".into()))?
        .ok_or_else(|| ReadError::Malformed("missing buffer length".into()))?;
    if !crate::glb::matches_bin_length(declared, size) {
        return Err(ReadError::Malformed("buffer length differs from BIN".into()));
    }
    Ok(())
}
