// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Read GLB framing or write encoded JSON and optional binary data as a GLB.
//!
//! All integers are little-endian. Chunk lengths include padding to a multiple of four bytes.
//! JSON uses spaces for padding. The optional BIN chunk uses zero bytes.
//!
//! ```text
//! Offset  Bytes   Field
//!      0      4   Magic "glTF"
//!      4      4   Version 2
//!      8      4   Total file length
//!     12      4   Padded JSON length N
//!     16      4   Chunk type "JSON"
//!     20      N   JSON
//!   20+N      4   Padded BIN length M (if present)
//!   24+N      4   Chunk type "BIN\0"
//!   28+N      M   BIN
//! ```
//!
//! Use [Frame] for borrowed chunks, [wrap_bin] for an owned BIN or [write()] for multiple pieces.
//! The caller supplies valid JSON and matching buffer declarations.

pub(crate) const FILE_HEADER: usize = size_of::<[u32; 3]>();
pub(crate) const CHUNK_HEADER: usize = size_of::<[u32; 2]>();
pub(crate) const JSON_OFFSET: usize = FILE_HEADER + CHUNK_HEADER;
const MAX_PADDING: usize = 3;
const MIDDLE_BYTES: usize = MAX_PADDING + CHUNK_HEADER;

const MAGIC: u32 = u32::from_le_bytes(*b"glTF");
const VERSION: u32 = 2;
const JSON: u32 = u32::from_le_bytes(*b"JSON");
const BIN: u32 = u32::from_le_bytes(*b"BIN\0");

use std::io::{self, Write};
use crate::ReadError;

fn word(data: &[u8], at: usize) -> Result<usize, ReadError> {
    data.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize)
        .ok_or_else(|| ReadError::Malformed("truncated GLB header".into()))
}

pub(crate) fn header(data: &[u8]) -> Result<(usize, usize), ReadError> {
    if data.get(..4) != Some(&MAGIC.to_le_bytes()) || word(data, 4)? != VERSION as usize || data.get(FILE_HEADER + 4..JSON_OFFSET) != Some(&JSON.to_le_bytes()) {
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
        if tail.get(4..CHUNK_HEADER) != Some(&BIN.to_le_bytes()) || len % 4 != 0 || len != tail.len() - CHUNK_HEADER {
            return Err(ReadError::Malformed("invalid BIN length or unexpected chunk".into()));
        }
        &tail[CHUNK_HEADER..]
    };
    Ok((&data[json], bin))
}

pub(crate) fn matches_bin_length(declared: u64, size: usize) -> bool {
    declared <= size as u64 && size as u64 - declared <= MAX_PADDING as u64
}

/// Compute the padded file size, rejecting containers that exceed the GLB 32-bit limit.
#[inline]
pub fn length(json: usize, data: usize) -> io::Result<usize> {
    let overflow = || io::Error::other("GLB exceeds 32-bit file length");
    let padded = |n: usize| n.checked_next_multiple_of(4).ok_or_else(overflow);
    let header = if data == 0 { JSON_OFFSET } else { JSON_OFFSET + CHUNK_HEADER };
    let prefix = header.checked_add(padded(json)?).ok_or_else(overflow)?;
    prefix.checked_add(padded(data)?).filter(|&n| n <= u32::MAX as usize).ok_or_else(overflow)
}

/// A GLB ready to send without copying the JSON or BIN into a contiguous allocation.
///
/// The JSON is already encoded. The caller owns its validity and buffer declarations.
/// Construct with [Self::new], then call [Self::slices] to send scatter/gather I/O or
/// [Self::to_vec] when a contiguous file is required. Use [wrap_bin] to reuse an owned BIN.
pub struct Frame<'a> {
    head: [u8; JSON_OFFSET],
    json: &'a [u8],
    middle: [u8; MIDDLE_BYTES],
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
        let mut head = [0; JSON_OFFSET];
        let words = [MAGIC, VERSION, total as u32, json_len as u32, JSON];
        head.copy_from_slice(bytemuck::bytes_of(&words));
        let mut middle = [b' '; MIDDLE_BYTES];
        let mut split = json_len - json.len();
        if size != 0 {
            middle[split..split + CHUNK_HEADER].copy_from_slice(bytemuck::bytes_of(&[bin_len as u32, BIN]));
            split += CHUNK_HEADER;
        }
        Ok(Self { head, json: json.as_bytes(), middle, split, bin, padding: bin_len - size, total })
    }

    /// Total file length in bytes, including all headers and padding.
    pub fn byte_length(&self) -> usize { self.total }

    fn suffix(&self) -> &[u8] { &[0; MAX_PADDING][..self.padding] }

    /// The complete file in byte order. Some slices can be empty. No payload allocation or copy.
    pub fn slices(&self) -> [&[u8]; 5] {
        [&self.head, self.json, &self.middle[..self.split], self.bin, self.suffix()]
    }

    /// Assemble the entire GLB in a single allocation.
    #[inline]
    pub fn to_vec(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.total);
        self.append_to(&mut out);
        out
    }

    /// Replace the contents of a caller-owned vector, retaining capacity between files.
    #[inline]
    pub fn assemble_into(&self, out: &mut Vec<u8>) {
        out.clear();
        out.reserve(self.total);
        self.append_to(out);
    }

    #[inline]
    fn append_to(&self, out:&mut Vec<u8>) {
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
