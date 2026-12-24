// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{ReadError, invalid};

/// Shape of one glTF accessor element in a supported binary layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dimensions {
    /// One component.
    Scalar,
    /// Two components.
    Vec2,
    /// Three components.
    Vec3,
    /// Four components.
    Vec4,
    /// Sixteen components in column-major order.
    Mat4,
}

impl Dimensions {
    /// Component count per element.
    pub const fn width(self) -> usize {
        match self {
            Self::Scalar => 1, Self::Vec2 => 2, Self::Vec3 => 3, Self::Vec4 => 4, Self::Mat4 => 16,
        }
    }

    /// The glTF accessor type string.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Scalar => "SCALAR", Self::Vec2 => "VEC2", Self::Vec3 => "VEC3",
            Self::Vec4 => "VEC4", Self::Mat4 => "MAT4",
        }
    }
}

impl TryFrom<&str> for Dimensions {
    type Error = ReadError;

    fn try_from(kind: &str) -> Result<Self, ReadError> {
        match kind {
            "SCALAR" => Ok(Self::Scalar), "VEC2" => Ok(Self::Vec2), "VEC3" => Ok(Self::Vec3),
            "VEC4" => Ok(Self::Vec4), "MAT4" => Ok(Self::Mat4),
            other => Err(ReadError::Malformed(format!("accessor type {other}"))),
        }
    }
}

/// Supported glTF accessor component codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Component {
    /// Signed byte.
    I8 = 5120,
    /// Unsigned byte.
    U8 = 5121,
    /// Signed little-endian short.
    I16 = 5122,
    /// Unsigned little-endian short.
    U16 = 5123,
    /// Unsigned little-endian integer.
    U32 = 5125,
    /// IEEE 754 single-precision number.
    F32 = 5126,
}

impl Component {
    /// Storage width in bytes.
    pub const fn bytes(self) -> usize {
        match self {
            Self::I8 | Self::U8 => 1,
            Self::I16 | Self::U16 => 2,
            Self::U32 | Self::F32 => 4,
        }
    }
}

impl TryFrom<u64> for Component {
    type Error = ReadError;

    fn try_from(code: u64) -> Result<Self, ReadError> {
        match code {
            5120 => Ok(Self::I8), 5121 => Ok(Self::U8), 5122 => Ok(Self::I16),
            5123 => Ok(Self::U16), 5125 => Ok(Self::U32), 5126 => Ok(Self::F32),
            _ => Err(invalid("/accessors/componentType", format!("unknown component {code}"))),
        }
    }
}
