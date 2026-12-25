// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Read and write glTF 2.0 binary files in memory. Edit positions by mesh index.
//! Callers own file access, scene naming and game-specific attribute semantics.
//!
//! Use [Metadata] to inspect names, [GeometryReader] to extract mesh data,
//! [Parsed::validated] to check geometry and [Parsed::of]
//! for container checks alone. [Parsed::validate] checks a mutable model again after edits.
//! Use [Limits] with [Parsed::of_with_limits] to bound JSON, decoded arrays and validation work.
//! Build typed streams with [Bin], [Dimensions] and [Component]. With the default feature enabled,
//! `Editable` offers JSON-only edits with a borrowed BIN. [glb::Frame] assembles encoded chunks.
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
mod limits;
pub use limits::Limits;
mod format;
pub use format::{Component, Dimensions};
mod layout;
mod reader;
pub use reader::GeometryReader;
mod validate;
mod references;
mod finish;
pub use finish::{Glb,Payload};
mod mesh;
mod samplers;
pub use samplers::{AnimationChannel,Interpolation,Key,Property,Samplers,Track};
mod animation;
pub use animation::Channel;
mod streams;
mod geometry;
mod checked;
pub use checked::{CheckedGeometry,CheckedPrimitive,SkinInfo};
pub use geometry::InfluenceSet;
mod metadata;
mod scene;
pub use scene::{node_parents, joint_indices, Node, Primitive, Transform};
mod morph;
pub use morph::MorphIndices;
pub use metadata::{read_json, prefix_json, json_prefix_len, Metadata, MeshInfo, NodeInfo};
mod lane;
mod rows;
pub use rows::{RowEditor,edit_rows};
mod skin;
pub mod triangles;
mod positions;
pub use positions::bounds;

pub use accessor::Accessor;
pub use bin::Bin;
pub use chunk::Chunk;
pub use parsed::{Parsed, chunks, json_chunk};

/// Failure while reading, editing, constructing or writing a model.
#[non_exhaustive]
#[derive(Debug)]
pub enum ReadError {
    /// Not a glTF binary, or one that contradicts itself.
    Malformed(String),
    /// Valid glTF this reader does not take: for example, compression or external buffers.
    Unsupported(String),
    /// A structural or semantic error located by a JSON pointer.
    Invalid {
        /// Path relative to the supplied JSON root, such as a document or a standalone mesh.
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
    /// The logical validation workload exceeded the configured ceiling.
    ValidationLimit {
        /// Maximum number of elements and referenced rows.
        limit: usize,
    },
    /// A supplied reader or writer failed. Inspect the original error with its kind and source.
    Io(std::io::Error),
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReadError::Invalid { path, reason } => write!(f, "{path}: {reason}"),
            ReadError::Limit { requested, limit } => write!(f, "requested {requested} bytes, limit is {limit}"),
            ReadError::ValidationLimit { limit } => write!(f, "validation exceeds {limit} elements"),
            ReadError::Io(message) => write!(f, "I/O error: {message}"),
            ReadError::Malformed(why) => write!(f, "not a readable glTF binary: {why}"),
            ReadError::Unsupported(what) => write!(f, "{what} is not supported"),
        }
    }
}

impl std::error::Error for ReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        if let Self::Io(e) = self { Some(e) } else { None }
    }
}

impl From<std::io::Error> for ReadError {
    fn from(e: std::io::Error) -> Self { Self::Io(e) }
}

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
