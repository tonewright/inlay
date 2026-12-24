// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Read and write glTF 2.0 binary files in memory. Edit positions by mesh index.
//! Callers own file access, scene naming and game-specific attribute semantics.
//!
//! Use [Metadata] to inspect names, [GeometryReader] to extract mesh data,
//! [Parsed::validated] to check geometry and [Parsed::of]
//! for container checks alone. [Parsed::validate] checks a mutable model again after edits.
//! Use [Parsed::write_positions] to send a checked edit to a buffered writer.
//!
//! ```
//! use inlay::{Parsed, ReadError};
//! fn lift(bytes: &[u8], mesh: usize) -> Result<Vec<u8>, ReadError> {
//!     let model = Parsed::validated(bytes)?;
//!     let mut points = model.positions(mesh)?;
//!     for p in &mut points { p[1] += 0.1; }
//!     model.positions_to_bytes(mesh, &points)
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
#[cfg(feature = "editable")]
pub mod editable;
#[cfg(feature = "editable")]
pub use editable::Editable;
mod layout;
mod reader;
pub use reader::GeometryReader;
mod validate;
mod geometry;
pub use geometry::InfluenceSet;
mod metadata;
mod scene;
pub use scene::{Node, Primitive, Transform};
mod morph;
pub use metadata::{Metadata, MeshInfo, NodeInfo};
mod positions;
pub use positions::bounds;

pub use accessor::Accessor;
pub use bin::Bin;
pub use chunk::Chunk;
pub use parsed::{Parsed, chunks, json_chunk};

/// Failure while reading, editing, constructing or writing a model.
#[derive(Debug, Clone, PartialEq)]
pub enum ReadError {
    /// Not a glTF binary, or one that contradicts itself.
    Malformed(String),
    /// Valid glTF this reader does not take: for example, compression or external buffers.
    Unsupported(String),
    /// A structural or semantic error located by a JSON pointer.
    Invalid {
        /// Path into the GLB JSON document.
        path: String,
        /// Failed requirement.
        reason: String,
    },
    /// A decoded output or metadata block exceeded its caller's budget in bytes.
    Limit {
        /// Requested number of bytes, saturated on overflow.
        requested: usize,
        /// Maximum permitted number of bytes.
        limit: usize,
    },
    /// A supplied reader or writer failed.
    Io(String),
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReadError::Invalid { path, reason } => write!(f, "{path}: {reason}"),
            ReadError::Limit { requested, limit } => write!(f, "requested {requested} bytes, limit is {limit}"),
            ReadError::Io(message) => write!(f, "I/O error: {message}"),
            ReadError::Malformed(why) => write!(f, "not a readable glTF binary: {why}"),
            ReadError::Unsupported(what) => write!(f, "{what} is not supported"),
        }
    }
}

impl std::error::Error for ReadError {}

/// Default cap for each materialized numeric array, in bytes. Use range reads for larger arrays.
pub const DEFAULT_DECODE_BYTES: usize = 256 * 1024 * 1024;

fn budget(count: usize, element: usize, limit: usize) -> Result<(), ReadError> {
    let requested = count.saturating_mul(element);
    if requested > limit || requested > isize::MAX as usize {
        return Err(ReadError::Limit { requested, limit: limit.min(isize::MAX as usize) });
    }
    Ok(())
}

fn invalid(path: impl Into<String>, reason: impl Into<String>) -> ReadError {
    ReadError::Invalid { path: path.into(), reason: reason.into() }
}
