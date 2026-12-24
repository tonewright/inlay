// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Read and write glTF 2.0 binary files in memory. Edit positions by mesh index.
//! No filesystem access, scene naming rules or game-specific attribute semantics.
//!
//! ```
//! use inlay::{Parsed, ReadError};
//! fn lift(bytes: &[u8], mesh: usize) -> Result<Vec<u8>, ReadError> {
//!     let model = Parsed::of(bytes)?;
//!     let mut points = model.positions(mesh)?;
//!     for p in &mut points { p[1] += 0.1; }
//!     model.with_positions(mesh, &points)?.to_bytes()
//! }
//! ```

#[cfg(target_endian = "big")]
compile_error!("Inlay's typed binary views require a little-endian target");

use std::fmt;
pub mod accessor;
pub mod bin;
pub mod chunk;
pub mod glb;
mod parsed;
mod positions;

pub use accessor::Accessor;
pub use bin::Bin;
pub use chunk::Chunk;
pub use parsed::{Parsed, chunks, json_chunk};

/// Why a file was not read.
#[derive(Debug, Clone, PartialEq)]
pub enum ReadError {
    /// Not a glTF binary, or one that contradicts itself.
    Malformed(String),
    /// Valid glTF this reader does not take: compression, external buffers, points or lines.
    Unsupported(String),
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReadError::Malformed(why) => write!(f, "not a readable glTF binary: {why}"),
            ReadError::Unsupported(what) => write!(f, "{what} is not supported"),
        }
    }
}

impl std::error::Error for ReadError {}
