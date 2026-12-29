// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Read typed fields from a glTF JSON document without resolving scene objects.

use serde_json::Value;
use crate::{invalid, ReadError, Result};

pub(crate) fn array<'a>(parent: &'a Value, key: &str) -> Result<&'a [Value]> {
    match parent.get(key) {
        None => Ok(&[]),
        Some(Value::Array(a)) => Ok(a),
        _ => Err(invalid(format!("/{key}"), "expected an array")),
    }
}

pub(crate) fn index(v: &Value, size: usize, path: &str) -> Result<usize> {
    v.as_u64().and_then(|i| usize::try_from(i).ok()).filter(|&i| i < size)
        .ok_or_else(|| invalid(path, format!("invalid index {v} for {size} entries")))
}

pub(crate) fn number(v: &Value, what: &str) -> Result<usize> {
    v.as_u64().and_then(|n| usize::try_from(n).ok()).ok_or_else(|| ReadError::Malformed(format!("{what} is not a number")))
}

pub(crate) fn byte_field(value: &Value, key: &str) -> Result<usize> {
    value.get(key).map_or(Ok(0), |v| number(v, key))
}

pub(crate) fn attribute_id(primitive: &Value, semantic: &str) -> Result<usize> {
    let value = primitive["attributes"].get(semantic)
        .ok_or_else(|| ReadError::Malformed(format!("missing {semantic}")))?;
    number(value, semantic)
}

pub(crate) enum Buffer {
    Absent,
    Embedded(Option<u64>),
    Unsupported,
}

// Return the usable byte count. BIN padding belongs to the container.
pub(crate) fn check_header(version: Option<&str>, buffer: Buffer, size: usize) -> Result<usize> {
    if version != Some("2.0") {
        return Err(ReadError::Unsupported("asset version other than 2.0".into()));
    }
    let declared = match buffer {
        Buffer::Absent if size == 0 => return Ok(0),
        Buffer::Embedded(Some(n)) => n,
        Buffer::Embedded(None) => return Err(ReadError::Malformed("missing buffer length".into())),
        _ => return Err(ReadError::Unsupported("expected a single embedded buffer".into())),
    };
    if !crate::glb::matches_bin_length(declared, size) {
        return Err(ReadError::Malformed("buffer length differs from BIN".into()));
    }
    Ok(declared as usize)
}
