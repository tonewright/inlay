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

pub mod accessor;
pub mod bin;
pub mod chunk;
#[cfg(feature = "editable")]
pub mod editable;
pub mod glb;
pub mod triangles;

mod edit;
mod error;
mod finish;
mod model;
mod parsed;
mod read;
mod validate;

use error::{Result, invalid};
use model::budget;

pub use accessor::Accessor;
pub use bin::{Bin, animation::AnimationChannel, payload::Payload};
pub use chunk::Chunk;
pub use edit::{JointPolicy, MeshCopy, MorphRemap, RowEditor, bounds, edit_rows};
#[cfg(feature = "editable")]
pub use editable::Editable;
pub use error::ReadError;
pub use finish::Glb;
#[doc(inline)]
pub use glb::json_chunk;
pub use model::{
    Component, DEFAULT_DECODE_BYTES, Dimensions, Interpolation, Limits, MorphIndices, Property,
    influence_set_count,
};
pub use parsed::{Parsed, chunks};
pub use read::{
    AccessorRole, Channel, GeometryReader, InfluenceSet, Key,
    MeshInfo, Metadata, Node, NodeInfo, Primitive, PrimitiveCounts, Samplers, Track,
    Transform, accessor_uses, instance_counts, joint_indices, json_prefix_len, node_parents,
    prefix_json, read_json,
};
pub use validate::{CheckedGeometry, CheckedPrimitive, SkinInfo};
