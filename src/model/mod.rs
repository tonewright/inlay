// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

mod animation;
pub(crate) mod document;
pub(crate) mod format;
pub(crate) mod layout;
mod limits;

pub use animation::{Interpolation, Property};
pub(crate) use animation::Clip;
pub use format::{Component, Dimensions, MorphIndices};
pub use document::influence_set_count;
pub use limits::{DEFAULT_DECODE_BYTES, Limits};
pub(crate) use limits::budget;
