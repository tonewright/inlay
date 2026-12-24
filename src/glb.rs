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

/// Compute the padded byte length, rejecting containers that exceed the GLB 32-bit limit.
pub fn length(json: usize, data: usize) -> std::io::Result<usize> {
    if json > u32::MAX as usize || data > u32::MAX as usize || json as u64 + data as u64 + 34 > u32::MAX as u64 {
        return Err(std::io::Error::other("GLB exceeds 32-bit file length"));
    }
    let chunk = if data == 0 { 0 } else { 8 + data.next_multiple_of(4) };
    Ok(12 + 8 + json.next_multiple_of(4) + chunk)
}

/// Stream JSON and binary pieces to a writer. Discard partial output on any error.
pub fn write<'a>(out: &mut impl std::io::Write, json: &str, length_of_data: usize, data: impl Iterator<Item = &'a [u8]>) -> std::io::Result<()> {
    let total = length(json.len(), length_of_data)?;
    let json_padded = json.len().next_multiple_of(4);
    let data_padded = length_of_data.next_multiple_of(4);
    let mut head = [0u8; 20];
    for (at, word) in [MAGIC, VERSION, total as u32, json_padded as u32, JSON].into_iter().enumerate() {
        head[at * 4..at * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    out.write_all(&head)?;
    out.write_all(json.as_bytes())?;
    out.write_all(&b"   "[..json_padded - json.len()])?;
    let mut data = data;
    if length_of_data == 0 {
        if data.any(|p| !p.is_empty()) { return Err(std::io::Error::other("unexpected binary data")); }
        return Ok(());
    }
    out.write_all(&(data_padded as u32).to_le_bytes())?;
    out.write_all(&BIN.to_le_bytes())?;
    let mut left = length_of_data;
    for piece in data {
        left = left.checked_sub(piece.len()).ok_or_else(|| std::io::Error::other("excess binary data"))?;
        out.write_all(piece)?;
    }
    if left != 0 { return Err(std::io::Error::other("missing binary data")); }
    out.write_all(&[0u8; 3][..data_padded - length_of_data])
}
