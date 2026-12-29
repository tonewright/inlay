// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Storage shared by a growing builder and its immutable output.

use std::borrow::Cow;
use crate::{Bin, ReadError, invalid, chunk::Piece};
use serde_json::{Value, json};

/// Binary data after transferring its storage tables to the document.
/// Contains no editable builder metadata.
#[derive(Default)]
pub struct Payload<'a> {
    pub(super) words: Vec<u32>,
    pub(super) done: Vec<Piece<'a>>,
    pub(super) before: usize,
}

impl<'a> Payload<'a> {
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

    /// Borrow the current binary pieces while the payload stays alive.
    pub fn lent(&self) -> Vec<Piece<'_>> {
        self.done.iter().map(Piece::lent).chain(std::iter::once(Piece::Words(Cow::Borrowed(&self.words[..])))).collect()
    }

    /// Copy borrowed segments and move owned segments into an independent payload.
    pub fn into_owned(self) -> Payload<'static> {
        let done = self
            .done
            .into_iter()
            .map(|piece| match piece {
                Piece::Words(words) => Piece::Words(Cow::Owned(words.into_owned())),
                Piece::Bytes(bytes) => Piece::Bytes(Cow::Owned(bytes.into_owned())),
            })
            .collect();
        Payload { words: self.words, done, before: self.before }
    }

    pub(super) fn seal(&mut self) {
        if !self.words.is_empty() {
            let words = std::mem::take(&mut self.words);
            self.before += words.len() * 4;
            self.done.push(Piece::Words(Cow::Owned(words)));
        }
    }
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
    pub fn finish(self, mut root: Value) -> Result<(Value,Payload<'a>),ReadError> {
        if !root.is_object() || ["buffers","bufferViews","accessors"].iter().any(|k|root.get(k).is_some()) {
            return Err(invalid("/","expected root without storage tables"));
        }
        let length = self.byte_length();
        if length != 0 { root["buffers"] = json!([{"byteLength":length}]); }
        if !self.views.is_empty() { root["bufferViews"] = Value::Array(self.views); }
        if !self.accessors.is_empty() { root["accessors"] = Value::Array(self.accessors); }
        Ok((root, self.data))
    }

    /// Discard storage metadata for a caller that already owns its tables.
    pub fn into_payload(self) -> Payload<'a> { self.data }
}
