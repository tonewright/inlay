// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Mutable, full-document JSON for edits that leave the BIN unchanged.
//! Enabled by the default `editable` feature. The value type and traits below come from sonic-rs.

use std::{borrow::Cow, io::Write};
use crate::{ReadError, Result, glb::{Frame, parts}, model::document::check_header};
pub use sonic_rs::{Value, JsonValueTrait, JsonContainerTrait, JsonValueMutTrait, json};

/// An eagerly parsed, mutable JSON tree with a borrowed BIN.
///
/// Use this for arbitrary JSON changes, including extras and custom extension fields. The caller
/// must keep the document consistent with its binary data. For checked geometry edits use
/// [crate::Parsed]. For selective reads use [crate::GeometryReader].
///
/// ```
/// use inlay::{Editable, ReadError};
/// let mut bytes = vec![];
/// inlay::glb::write(&mut bytes, r#"{"asset":{"version":"2.0"}}"#, 0, std::iter::empty())?;
/// let mut model = Editable::of(&bytes)?;
/// model.document_mut()["asset"]["generator"] = "Workshop".into();
/// let result = model.to_bytes()?;
/// assert_eq!(inlay::Parsed::validated(&result)?.document()["asset"]["generator"], "Workshop");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub struct Editable<'a> {
    document: Value,
    original: Option<&'a [u8]>,
    bin: &'a [u8],
}

impl<'a> Editable<'a> {
    /// Parse all JSON values and check GLB framing, version and embedded buffer length.
    /// This does not validate accessor ranges, references or application-specific fields.
    pub fn of(bytes: &'a [u8]) -> Result<Self> {
        Self::of_with_limits(bytes, crate::Limits::default())
    }

    /// Apply the padded JSON byte limit before parsing. Other limits apply only to geometry readers.
    pub fn of_with_limits(bytes: &'a [u8], limits: crate::Limits) -> Result<Self> {
        let (json, bin) = parts(bytes)?;
        limits.json(json)?;
        let document: Value = sonic_rs::from_slice(json).map_err(|error| {
            // sonic-rs appends a multiline excerpt from the input after the location.
            let message = error.to_string();
            crate::error::json_error(message.split_once("\n\n").map_or(message.as_str(), |(summary, _)| summary))
        })?;
        check(&document, bin.len())?;
        Ok(Self { document, original: Some(bytes), bin })
    }

    /// The complete document, including fields outside the glTF schema.
    pub fn document(&self) -> &Value { &self.document }

    /// Request mutable access. Subsequent output reserializes JSON even if no value changes.
    /// Whitespace and ordering may change. Unmodified number tokens retain their precision. The BIN remains untouched.
    pub fn document_mut(&mut self) -> &mut Value {
        self.original = None;
        &mut self.document
    }

    /// Original BIN bytes, including any alignment padding.
    pub fn bin(&self) -> &'a [u8] { self.bin }

    fn json(&self) -> Result<String> {
        check(&self.document, self.bin.len())?;
        sonic_rs::to_string(&self.document).map_err(crate::error::json_error)
    }

    /// Borrow an untouched source or assemble a changed document. Recheck buffer declarations first.
    pub fn bytes(&self) -> Result<Cow<'a, [u8]>> {
        if let Some(data) = self.original { return Ok(Cow::Borrowed(data)); }
        let json = self.json()?;
        let frame = Frame::new(&json, self.bin).map_err(|e| ReadError::Malformed(e.to_string()))?;
        Ok(Cow::Owned(frame.to_vec()))
    }

    /// Return a complete GLB, preserving every original byte until [Self::document_mut] is called.
    pub fn to_bytes(&self) -> Result<Vec<u8>> { Ok(self.bytes()?.into_owned()) }

    /// Stream to a caller-owned writer. Discard partial output on I/O failure.
    pub fn write_to(&self, out: &mut impl Write) -> Result<()> {
        if let Some(data) = self.original { return out.write_all(data).map_err(ReadError::Io); }
        Frame::new(&self.json()?, self.bin)?.write_to(out).map_err(ReadError::Io)
    }
}

fn unique<'a>(parent: &'a Value, field: &str, path: &str) -> Result<Option<&'a Value>> {
    let Some(object) = parent.as_object() else { return Ok(None); };
    let mut matching = object.iter().filter(|(key, _)| *key == field);
    let first = matching.next().map(|(_, v)| v);
    if matching.next().is_some() {
        return Err(crate::invalid(path, "duplicate framing field"));
    }
    Ok(first)
}

fn check(document: &Value, size: usize) -> Result<()> {
    let asset = unique(document, "asset", "/asset")?.ok_or_else(|| crate::invalid("/asset", "missing asset"))?;
    let version = unique(asset, "version", "/asset/version")?.and_then(|v| v.as_str());
    use crate::model::document::Buffer;
    let buffer = match unique(document, "buffers", "/buffers")? {
        None => Buffer::Absent,
        Some(value) => match value.as_array() {
            Some(b) if b.len() == 1 && b[0].get("uri").is_none() =>
                Buffer::Embedded(unique(&b[0], "byteLength", "/buffers/0/byteLength")?.and_then(|n| n.as_u64())),
            _ => Buffer::Unsupported,
        },
    };
    check_header(version, buffer, size).map(drop)
}
