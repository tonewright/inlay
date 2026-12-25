// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{Bin,ReadError,invalid,chunk::Piece};
use serde_json::{Value,json};

/// Binary data after transferring its storage tables to the document.
/// Contains no editable builder metadata.
pub struct Payload<'a>(Bin<'a>);

impl<'a> Payload<'a> {
    /// Padded length in bytes.
    pub fn byte_length(&self) -> usize { self.0.byte_length() }
    /// Iterate over the byte segments, including padding.
    pub fn pieces(&self) -> impl Iterator<Item=&[u8]> { self.0.pieces() }
    /// Borrow the binary pieces for [crate::Parsed::built].
    pub fn lent(&self) -> Vec<Piece<'_>> { self.0.lent() }
    /// Take the binary pieces without copying them.
    pub fn into_pieces(self) -> Vec<Piece<'a>> { self.0.into_pieces() }
    /// Copy any borrowed data so the payload can outlive its inputs.
    pub fn into_owned(self) -> Payload<'static> { Payload(self.0.into_owned()) }
}

impl<'a> Bin<'a> {
    /// Move storage tables into a fresh root object, retaining borrowed binary segments.
    /// Rejects an existing buffers, bufferViews or accessors table. Does not check scene references.
    ///
    /// ```
    /// use inlay::{Bin,Parsed};
    /// use std::borrow::Cow;
    /// let (root,data)=Bin::default().finish(serde_json::json!({"asset":{"version":"2.0"}}))?;
    /// let file=Parsed::built(Cow::Owned(root),data.into_pieces());
    /// file.validate()?;
    /// # Ok::<(),inlay::ReadError>(())
    /// ```
    pub fn finish(mut self,mut root:Value) -> Result<(Value,Payload<'a>),ReadError> {
        if !root.is_object() || ["buffers","bufferViews","accessors"].iter().any(|k|root.get(k).is_some()) {
            return Err(invalid("/","expected root without storage tables"));
        }
        if !self.accessors.is_empty() {root["accessors"]=Value::Array(std::mem::take(&mut self.accessors));}
        if !self.views.is_empty() {root["bufferViews"]=Value::Array(std::mem::take(&mut self.views));}
        if self.byte_length()!=0 {root["buffers"]=json!([{"byteLength":self.byte_length()}]);}
        Ok((root,self.into_payload()))
    }

    /// Discard storage metadata for a caller that already owns its tables.
    pub fn into_payload(self) -> Payload<'a> { Payload(self.without_tables()) }
}

use std::{borrow::Cow, io::{self,Write}, sync::OnceLock};
use crate::{Parsed,glb};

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
        let mut file = Parsed::built(Cow::Borrowed(&self.document), self.data.lent());
        file.original_json = self.text.get().map(String::as_bytes);
        file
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
