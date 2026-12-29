// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use super::format::{BYTE, UNSIGNED_BYTE, SHORT, UNSIGNED_SHORT, FLOAT};
use crate::Dimensions;
use serde_json::Value;

/// glTF interpolation record layout. Evaluation belongs to the caller.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Interpolation {
    /// Hold a value until the next sample.
    Step,
    /// One value per sample.
    Linear,
    /// Incoming tangent, value, outgoing tangent per sample.
    CubicSpline,
}

impl Interpolation {
    /// glTF JSON spelling.
    pub fn as_str(self) -> &'static str {
        match self { Self::Step => "STEP", Self::Linear => "LINEAR", Self::CubicSpline => "CUBICSPLINE" }
    }

    pub(crate) fn read(s: &Value, path: impl ToString) -> crate::Result<Self> {
        match s.get("interpolation").map_or(Some("LINEAR"), Value::as_str) {
            Some("STEP") => Ok(Self::Step),
            Some("LINEAR") => Ok(Self::Linear),
            Some("CUBICSPLINE") => Ok(Self::CubicSpline),
            _ => Err(crate::invalid(path.to_string(), "expected STEP, LINEAR or CUBICSPLINE")),
        }
    }

    pub(crate) fn rows(self) -> usize { if self == Self::CubicSpline { 3 } else { 1 } }
}

/// Target property and number of morph weights per key where applicable.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Property {
    /// Three coordinates.
    Translation,
    /// Four quaternion components in XYZW order.
    Rotation,
    /// Three scale factors.
    Scale,
    /// This many scalar weights per key.
    Weights(usize),
}

impl Property {
    /// Parse a node transform path. Morph weights need an explicit lane count.
    pub fn transform(path: &str) -> Option<Self> {
        match path {
            "translation" => Some(Self::Translation),
            "rotation" => Some(Self::Rotation),
            "scale" => Some(Self::Scale),
            _ => None,
        }
    }

    pub(crate) fn accepts(self, component: u64, normalized: bool) -> bool {
        component == FLOAT || (normalized && matches!(self, Self::Weights(_)|Self::Rotation)
            && matches!(component, BYTE | UNSIGNED_BYTE | SHORT | UNSIGNED_SHORT))
    }

    pub(crate) fn layout(self) -> (&'static str, Dimensions, usize) {
        match self {
            Self::Translation => ("translation", Dimensions::Vec3, 1),
            Self::Rotation => ("rotation", Dimensions::Vec4, 1),
            Self::Scale => ("scale", Dimensions::Vec3, 1),
            Self::Weights(n) => ("weights", Dimensions::Scalar, n),
        }
    }
}
