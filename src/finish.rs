// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{Bin, Payload, ReadError, Parsed, glb};
use serde_json::Value;
use std::{borrow::Cow, io::{self,Write}, sync::OnceLock};

/// An immutable, finished model with a segmented BIN and lazy JSON cache.
///
/// [Self::size] and [Self::write_to] reuse one serialization. [Self::parsed] borrows
/// the document and bytes without serialization. Use [Self::into_owned] to outlive
/// borrowed input. Construction alone does not validate the scene.
///
/// ```
/// use inlay::Bin;
/// let file = Bin::default().finish_glb(serde_json::json!({"asset":{"version":"2.0"}}))?;
/// file.parsed().validate()?;
/// let mut bytes = Vec::with_capacity(file.size()?);
/// file.write_to(&mut bytes)?;
/// assert_eq!(bytes.len(), file.size()?);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub struct Glb<'a> {
    document: Value,
    data: Payload<'a>,
    text: OnceLock<String>,
}

impl<'a> Bin<'a> {
    /// Transfer the storage tables and finish a model. Rejects invalid roots as [Self::finish] does.
    pub fn finish_glb(self, root: Value) -> Result<Glb<'a>, ReadError> {
        let (document,data) = self.finish(root)?;
        Ok(Glb::new(document,data))
    }
}

impl<'a> Glb<'a> {
    /// Pair an already completed document with its matching payload, without checking either.
    /// Prefer [Bin::finish_glb] when the builder still holds the storage tables.
    pub fn new(document: Value, data: Payload<'a>) -> Self {
        Self { document, data, text: OnceLock::new() }
    }

    /// The finished document, including its storage tables.
    pub fn document(&self) -> &Value { &self.document }

    /// The segmented binary payload, including any borrowed views.
    pub fn payload(&self) -> &Payload<'a> { &self.data }

    fn json(&self) -> &str {
        self.text.get_or_init(|| self.document.to_string())
    }

    /// Encoded byte length including headers and padding. Fails if it exceeds the GLB limit.
    pub fn size(&self) -> io::Result<usize> {
        glb::length(self.json().len(), self.data.byte_length())
    }

    /// Stream the finished GLB. Discard partial output on a write failure.
    pub fn write_to(&self, out: &mut impl Write) -> io::Result<()> {
        glb::write(out, self.json(), self.data.byte_length(), self.data.pieces())
    }

    /// Borrow the document and bytes. Only the segment descriptors and offsets are allocated.
    pub fn parsed(&self) -> Parsed<'_> {
        Parsed::from_cached(&self.document, self.data.lent(), self.text.get().map(String::as_str))
    }

    /// Move the document and pieces into a reader, retaining the lifetime of borrowed bytes.
    /// Use `file.into_owned().into_parsed()` for an independent reader.
    pub fn into_parsed(self) -> Parsed<'a> {
        Parsed::built(Cow::Owned(self.document), self.data.into_pieces())
    }

    /// Recover the document and payload for custom serialization, dropping any cached JSON.
    pub fn into_parts(self) -> (Value,Payload<'a>) { (self.document,self.data) }

    /// Copy only borrowed binary pieces. Move the document, owned segments and any cached JSON.
    pub fn into_owned(self) -> Glb<'static> {
        Glb { document: self.document, data: self.data.into_owned(), text: self.text }
    }
}
