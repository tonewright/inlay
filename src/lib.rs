// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Read, edit and build binary glTF 2.0 files (GLB).
//!
//! Inlay accepts a JSON chunk and at most one embedded binary buffer (BIN).
//! It reads byte slices and streams output to [std::io::Write]. External buffers,
//! compressed geometry and standalone `.gltf` documents are outside its scope.
//!
//! # Choose a reader
//!
//! - [Metadata::read] reads names and node references without consuming the BIN header.
//! - [GeometryReader] indexes mesh data and borrows the BIN. Use it for read-only extraction.
//! - [Parsed::of] retains the JSON document and original bytes for editing.
//!   [Parsed::validated] also checks core geometry. Use [Parsed::validate_references]
//!   for additional checks on scene resources and animation channels.
//! - The default `editable` feature provides `Editable` for JSON edits that keep the BIN intact.
//!
//! For untrusted input, cap file size and pass [Limits] to [Parsed::of_with_limits] before
//! calling [Parsed::validate]. The limits apply to individual operations and decoded arrays.
//!
//! # Build and edit a triangle
//!
//! ```
//! use inlay::{Bin, Dimensions, Parsed};
//! use serde_json::json;
//!
//! let mut bin = Bin::default();
//! let pos = bin.floats(Dimensions::Vec3, 3, |xyz| {
//!     xyz.copy_from_slice(&[0., 0., 0., 1., 0., 0., 0., 1., 0.]);
//! })?;
//! bin.bound(pos, &[0., 0., 0.], &[1., 1., 0.])?;
//! let glb = bin.finish_glb(json!({
//!     "asset": {"version": "2.0"},
//!     "meshes": [{"primitives": [{"attributes": {"POSITION": pos}}]}]
//! }))?;
//!
//! let model = glb.parsed();
//! model.validate()?;
//! let mut points = model.positions(0)?;
//! points[2][1] = 2.0;
//! let bytes = model.positions_to_bytes(0, &points)?;
//! let edited = Parsed::validated(&bytes)?;
//! assert_eq!(edited.positions(0)?, points);
//! glb.parsed().check_position_changes(&edited, 0)?;
//! # Ok::<(), inlay::ReadError>(())
//! ```
//!
//! [Parsed::positions] returns mesh-local coordinates in primitive order. Changing a mesh
//! affects every node that uses it. [Parsed::check_position_edit] checks for shared storage
//! before you compute replacements. Position writers also check the edit before writing.
//!
//! # Choose an output
//!
//! - [Parsed::write_positions] streams a checked edit without allocating a complete output file.
//! - [Bin::finish_glb] builds an immutable [Glb] that caches JSON across writes.
//! - [glb::Frame] borrows encoded chunks. [glb::wrap_bin] reuses an owned BIN vector.

#[cfg(target_endian = "big")]
compile_error!("Inlay's typed binary views require a little-endian target");

use std::fmt;
// Framing, physical storage and document fields.
pub mod chunk;
pub mod glb;
mod document;
mod format;
mod layout;
mod limits;
pub mod accessor;
pub mod bin;

// Readers and immutable model views.
#[cfg(feature = "editable")]
pub mod editable;
mod parsed;
mod finish;
mod metadata;
mod reader;
mod scene;
mod geometry;
mod streams;
pub mod triangles;
mod animation;
mod samplers;
mod usage;
mod validate;
mod references;

// Checked edits and copying.
mod lane;
mod mesh;
mod morph;
mod positions;
mod remap;
mod rows;
mod skin;

pub use accessor::Accessor;
pub use animation::Channel;
pub use bin::{Bin, payload::Payload};
pub use chunk::Chunk;
#[cfg(feature = "editable")]
pub use editable::Editable;
pub use finish::Glb;
pub use format::{Component, Dimensions, MorphIndices};
pub use document::influence_set_count;
pub use geometry::InfluenceSet;
#[doc(inline)]
pub use glb::json_chunk;
pub use limits::Limits;
pub use mesh::MeshCopy;
pub use metadata::{read_json, prefix_json, json_prefix_len, Metadata, MeshInfo, NodeInfo};
pub use parsed::{Parsed, chunks};
pub use positions::bounds;
pub use reader::GeometryReader;
pub use remap::MorphRemap;
pub use rows::{RowEditor, edit_rows};
pub use samplers::{AnimationChannel, Interpolation, Key, Property, Samplers, Track};
pub use scene::{node_parents, joint_indices, Node, Primitive, Transform};
pub use skin::JointPolicy;
pub use usage::{accessor_uses, AccessorRole, instance_counts, PrimitiveCounts};
pub use validate::checked::{CheckedGeometry, CheckedPrimitive, SkinInfo};

/// Failure while reading, editing, constructing or writing a model.
#[non_exhaustive]
#[derive(Debug)]
pub enum ReadError {
    /// Malformed container, inconsistent data or invalid operation arguments.
    Malformed(String),
    /// An unsupported feature or layout, such as an external buffer.
    Unsupported(String),
    /// A structural or semantic error located by a JSON pointer.
    Invalid {
        /// JSON pointer relative to the document or the object being checked.
        /// Some checks identify a containing table or a field shared by several entries.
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
            ReadError::Invalid { path, reason } if path.is_empty() => f.write_str(reason),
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

type Result<T> = std::result::Result<T, ReadError>;

fn budget(count: usize, element: usize, limit: usize) -> Result<()> {
    let requested = count.saturating_mul(element);
    if requested > limit || requested > isize::MAX as usize {
        return Err(ReadError::Limit { requested, limit: limit.min(isize::MAX as usize) });
    }
    Ok(())
}

fn invalid(path: impl Into<String>, reason: impl Into<String>) -> ReadError {
    ReadError::Invalid { path: path.into(), reason: reason.into() }
}
