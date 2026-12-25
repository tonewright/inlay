// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `.glb` container: a header and two chunks.
//!
//! ```text
//! off  size  field
//! 0    4     magic "glTF"
//! 4    4     version u32 = 2
//! 8    4     total length u32, this header included
//! 12   4     chunk 0 length u32
//! 16   4     chunk 0 type "JSON"
//! 20   n     the document, padded to 4 with spaces
//!      4     chunk 1 length u32
//!      4     chunk 1 type "BIN\0"
//!      n     the data, padded to 4 with zeros
//! ```
//!
//! The two paddings differ and that is the specification's doing, not a
//! flourish: the JSON chunk is parsed as text, so it is padded with something a
//! parser will skip, and the binary chunk is padded with nothing.
//!
//! Little-endian throughout, stated rather than assumed.

// Spelled from the bytes rather than written as hexadecimal. Every one of these
// is a four-character tag stored little-endian, so the literal reads backwards
// and a transposed nibble is a silent one-character typo — `glTF` went out as
// `gltF` exactly once before this line looked like this.
const MAGIC: u32 = u32::from_le_bytes(*b"glTF");
const VERSION: u32 = 2;
const JSON: u32 = u32::from_le_bytes(*b"JSON");
const BIN: u32 = u32::from_le_bytes(*b"BIN\0");

use std::io::{self, Write};

/// Compute the padded file size, rejecting containers that exceed the GLB 32-bit limit.
#[inline]
pub fn length(json: usize, data: usize) -> io::Result<usize> {
    let overflow = || io::Error::other("GLB exceeds 32-bit file length");
    let padded = |n: usize| n.checked_next_multiple_of(4).ok_or_else(overflow);
    let header = if data == 0 { 20usize } else { 28 };
    let prefix = header.checked_add(padded(json)?).ok_or_else(overflow)?;
    prefix.checked_add(padded(data)?).filter(|&n| n <= u32::MAX as usize).ok_or_else(overflow)
}

/// A GLB ready to send without copying the JSON or BIN into a contiguous allocation.
///
/// The JSON is already encoded. The caller owns its validity and buffer declarations.
/// Construct with [Self::new], then call [Self::slices] to send scatter/gather I/O or
/// [Self::to_vec] when a contiguous file is required. Use [wrap_bin] to reuse an owned BIN.
pub struct Frame<'a> {
    head: [u8; 20],
    json: &'a [u8],
    middle: [u8; 11],
    split: usize,
    bin: &'a [u8],
    padding: usize,
    total: usize,
}

impl<'a> Frame<'a> {
    /// Borrow both payloads and encode the headers. An empty BIN omits the binary chunk.
    /// Returns an error before writing if the GLB would exceed the 32-bit file limit.
    #[inline]
    pub fn new(json: &'a str, bin: &'a [u8]) -> io::Result<Self> {
        Self::layout(json, bin, bin.len())
    }

    #[inline]
    fn layout(json: &'a str, bin: &'a [u8], size: usize) -> io::Result<Self> {
        let total = length(json.len(), size)?;
        let json_len = json.len().next_multiple_of(4);
        let bin_len = size.next_multiple_of(4);
        let mut head = [0; 20];
        let words = [MAGIC, VERSION, total as u32, json_len as u32, JSON];
        head.copy_from_slice(bytemuck::bytes_of(&words));
        let mut middle = [b' '; 11];
        let mut split = json_len - json.len();
        if size != 0 {
            middle[split..split + 8].copy_from_slice(bytemuck::bytes_of(&[bin_len as u32, BIN]));
            split += 8;
        }
        Ok(Self { head, json: json.as_bytes(), middle, split, bin, padding: bin_len - size, total })
    }

    /// The complete file length in bytes, including both headers and all padding.
    pub fn byte_length(&self) -> usize { self.total }

    fn suffix(&self) -> &[u8] { &[0; 3][..self.padding] }

    /// The complete file in byte order. Some slices can be empty. No payload allocation or copy.
    pub fn slices(&self) -> [&[u8]; 5] {
        [&self.head, self.json, &self.middle[..self.split], self.bin, self.suffix()]
    }

    /// Assemble the entire GLB in a single allocation.
    #[inline]
    pub fn to_vec(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.total);
        self.assemble_into(&mut out);
        out
    }

    /// Replace the contents of a caller-owned vector, retaining capacity between files.
    #[inline]
    pub fn assemble_into(&self, out: &mut Vec<u8>) {
        out.clear();
        out.reserve(self.total);
        out.extend_from_slice(&self.head);
        out.extend_from_slice(self.json);
        out.extend_from_slice(&self.middle[..self.split]);
        out.extend_from_slice(self.bin);
        if self.padding != 0 { out.extend_from_slice(self.suffix()); }
    }

    #[inline]
    fn write_prefix(&self, out: &mut impl Write) -> io::Result<()> {
        out.write_all(&self.head)?;
        out.write_all(self.json)?;
        out.write_all(&self.middle[..self.split])
    }

    /// Write the file directly. Discard partial output on I/O error.
    pub fn write_to(&self, out: &mut impl Write) -> io::Result<()> {
        self.write_prefix(out)?;
        out.write_all(self.bin)?;
        out.write_all(self.suffix())
    }
}

/// Turn an encoded BIN into a contiguous GLB using its allocation when it fits.
///
/// With capacity for [length], this shifts the payload once inside the vector and
/// fills the prefix and padding. Otherwise it copies directly into one new vector.
/// An empty BIN produces a JSON-only file. The caller supplies valid JSON and
/// matching buffer declarations. A length overflow leaves the vector untouched.
///
/// ```
/// use inlay::glb;
/// let json = r#"{"asset":{"version":"2.0"},"buffers":[{"byteLength":3}]}"#;
/// let mut bin = Vec::with_capacity(glb::length(json.len(), 3)?);
/// bin.extend_from_slice(&[1, 2, 3]);
/// glb::wrap_bin(json, &mut bin)?;
/// assert_eq!(&bin[..4], b"glTF");
/// # Ok::<(), std::io::Error>(())
/// ```
#[inline]
pub fn wrap_bin(json: &str, bin: &mut Vec<u8>) -> io::Result<()> {
    let n = bin.len();
    let frame = Frame::layout(json, &[], n)?;
    if frame.total > bin.capacity() {
        *bin = Frame { bin, ..frame }.to_vec();
        return Ok(());
    }
    let start = frame.total - n - frame.padding;
    bin.resize(frame.total, 0);
    bin.copy_within(..n, start);
    let mut prefix = &mut bin[..start];
    frame.write_prefix(&mut prefix)
}

pub(crate) fn write_payload<W: Write>(out: &mut W, json: &str, size: usize,
    payload: impl FnOnce(&mut W) -> io::Result<()>) -> io::Result<()> {
    let frame = Frame::layout(json, &[], size)?;
    frame.write_prefix(out)?;
    payload(out)?;
    out.write_all(frame.suffix())
}

/// Stream JSON and binary pieces to a writer. Discard partial output on any error.
/// For contiguous binary data see [Frame].
pub fn write<'a>(out: &mut impl Write, json: &str, length_of_data: usize, data: impl Iterator<Item = &'a [u8]>) -> io::Result<()> {
    write_payload(out, json, length_of_data, |out| {
        let mut left = length_of_data;
        for piece in data {
            left = left.checked_sub(piece.len()).ok_or_else(|| io::Error::other("excess binary data"))?;
            out.write_all(piece)?;
        }
        if left != 0 { return Err(io::Error::other("missing binary data")); }
        Ok(())
    })
}
