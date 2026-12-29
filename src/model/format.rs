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

    pub(crate) fn parse(kind: &str) -> Option<Self> {
        match kind {
            "SCALAR" => Some(Self::Scalar),
            "VEC2" => Some(Self::Vec2),
            "VEC3" => Some(Self::Vec3),
            "VEC4" => Some(Self::Vec4),
            "MAT4" => Some(Self::Mat4),
            _ => None,
        }
    }
}

impl TryFrom<&str> for Dimensions {
    type Error = ReadError;

    fn try_from(kind: &str) -> Result<Self, ReadError> {
        Self::parse(kind).ok_or_else(|| ReadError::Malformed(format!("unknown accessor type {kind:?}")))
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

pub(crate) const BYTE: u64 = Component::I8 as u64;
pub(crate) const UNSIGNED_BYTE: u64 = Component::U8 as u64;
pub(crate) const SHORT: u64 = Component::I16 as u64;
pub(crate) const UNSIGNED_SHORT: u64 = Component::U16 as u64;
pub(crate) const UNSIGNED_INT: u64 = Component::U32 as u64;
pub(crate) const FLOAT: u64 = Component::F32 as u64;

impl TryFrom<u64> for Component {
    type Error = ReadError;

    fn try_from(code: u64) -> Result<Self, ReadError> {
        Self::checked(code, || "/accessors/componentType".into())
    }
}

impl Component {
    pub(crate) fn checked(code: u64, path: impl FnOnce() -> String) -> Result<Self, ReadError> {
        match code {
            BYTE => Ok(Self::I8), UNSIGNED_BYTE => Ok(Self::U8), SHORT => Ok(Self::I16),
            UNSIGNED_SHORT => Ok(Self::U16), UNSIGNED_INT => Ok(Self::U32), FLOAT => Ok(Self::F32),
            _ => Err(invalid(path(), format!("unknown component {code}"))),
        }
    }
}

pub(crate) mod mode {
    pub(crate) const POINTS: u64 = 0;
    pub(crate) const LINES: u64 = 1;
    pub(crate) const LINE_LOOP: u64 = 2;
    pub(crate) const LINE_STRIP: u64 = 3;
    pub(crate) const TRIANGLES: u64 = 4;
    pub(crate) const TRIANGLE_STRIP: u64 = 5;
    pub(crate) const TRIANGLE_FAN: u64 = 6;
}

pub(crate) const F32_VEC3_BYTES: usize = size_of::<[f32; 3]>();
pub(crate) const F32_MAT4_BYTES: usize = size_of::<[f32; 16]>();
pub(crate) const JOINTS_U8_BYTES: usize = size_of::<[u8; 4]>();
pub(crate) const JOINTS_U16_BYTES: usize = size_of::<[u16; 4]>();
pub(crate) const WEIGHTS_BYTES: usize = size_of::<[f32; 4]>();
pub(crate) const JOINT_CAPACITY: usize = u16::MAX as usize + 1;

/// Index storage for a new morph. Existing accessors are never re-encoded.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum MorphIndices {
    /// Preserve the original encoder and stable output hashes.
    #[default]
    U32,
    /// Use one, two or four bytes per stored index.
    Compact,
}

impl MorphIndices {
    pub(crate) fn width(self, last: u32) -> u64 {
        match self {
            Self::Compact if last <= u8::MAX as u32 => 1,
            Self::Compact if last <= u16::MAX as u32 => 2,
            _ => 4,
        }
    }
}
