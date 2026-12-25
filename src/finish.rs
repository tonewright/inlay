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
