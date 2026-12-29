// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

mod animation;
pub(crate) mod geometry;
mod metadata;
mod reader;
mod samplers;
pub(crate) mod scene;
mod streams;
mod usage;

pub(crate) use animation::AnimationChecks;
pub use animation::Channel;
pub use geometry::InfluenceSet;
pub use metadata::{read_json, prefix_json, json_prefix_len, Metadata, MeshInfo, NodeInfo};
pub use reader::GeometryReader;
pub use samplers::{Key, Samplers, Track};
pub use scene::{node_parents, joint_indices, Node, Primitive, Transform};
pub use usage::{accessor_uses, AccessorRole, instance_counts, PrimitiveCounts};
