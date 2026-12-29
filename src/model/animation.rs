// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use super::format::{BYTE, UNSIGNED_BYTE, SHORT, UNSIGNED_SHORT, FLOAT};
use super::document::{array, array_at, index};
use crate::{Dimensions, Result};
use serde_json::Value;

pub(crate) struct Clip<'a> {
    id: usize,
    value: &'a Value,
}

impl<'a> Clip<'a> {
    pub(crate) fn new(id: usize, value: &'a Value) -> Self { Self { id, value } }

    pub(crate) fn get(doc: &'a Value, id: usize) -> Result<Self> {
        let value = array(doc, "animations")?.get(id)
            .ok_or_else(|| crate::invalid(format!("/animations/{id}"), "missing animation"))?;
        Ok(Self::new(id, value))
    }

    pub(crate) fn samplers(&self) -> Result<&'a [Value]> {
        array_at(self.value, "samplers", || format!("/animations/{}/samplers", self.id))
    }

    pub(crate) fn channels(&self) -> Result<&'a [Value]> {
        array_at(self.value, "channels", || format!("/animations/{}/channels", self.id))
    }

    pub(crate) fn streams(&self, i: usize, sampler: &Value, count: usize) -> Result<(usize, usize)> {
        let field = |key: &str| index(&sampler[key], count, format_args!("/animations/{}/samplers/{i}/{key}", self.id));
        Ok((field("input")?, field("output")?))
    }

    pub(crate) fn sampler(&self, i: usize, channel: &Value, count: usize) -> Result<usize> {
        index(&channel["sampler"], count, format_args!("/animations/{}/channels/{i}/sampler", self.id))
    }

    pub(crate) fn node(&self, i: usize, target: &Value, count: usize) -> Result<usize> {
        index(&target["node"], count, format_args!("/animations/{}/channels/{i}/target/node", self.id))
    }
}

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

    pub(crate) fn read(s: &Value, path: impl ToString) -> Result<Self> {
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
