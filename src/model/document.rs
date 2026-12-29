// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Read typed fields from a glTF JSON document without resolving scene objects.

use serde_json::Value;
use crate::{invalid, ReadError, Result};

pub(crate) fn array<'a>(parent: &'a Value, key: &str) -> Result<&'a [Value]> {
    array_at(parent, key, || format!("/{key}"))
}

pub(crate) fn array_at<'a>(parent: &'a Value, key: &str, path: impl FnOnce() -> String) -> Result<&'a [Value]> {
    match parent.get(key) {
        None => Ok(&[]),
        Some(Value::Array(a)) => Ok(a),
        _ => Err(invalid(path(), "expected an array")),
    }
}

pub(crate) fn index(v: &Value, size: usize, path: impl ToString) -> Result<usize> {
    v.as_u64().and_then(|i| usize::try_from(i).ok()).filter(|&i| i < size)
        .ok_or_else(|| invalid(path.to_string(), format!("invalid index {v} for {size} entries")))
}

pub(crate) fn number(v: &Value, what: &str) -> Result<usize> {
    v.as_u64().and_then(|n| usize::try_from(n).ok()).ok_or_else(|| ReadError::Malformed(format!("{what} must be a nonnegative integer")))
}

pub(crate) fn byte_field(value: &Value, key: &str) -> Result<usize> {
    value.get(key).map_or(Ok(0), |v| number(v, key))
}

pub(crate) fn attribute_id(primitive: &Value, semantic: &str) -> Result<usize> {
    let value = primitive["attributes"].get(semantic)
        .ok_or_else(|| ReadError::Malformed(format!("missing {semantic}")))?;
    number(value, semantic)
}

pub(crate) fn pointer_token(s:&str) -> std::borrow::Cow<'_,str> {
    if s.contains(['~','/']) { s.replace('~',"~0").replace('/',"~1").into() } else { s.into() }
}

pub(crate) fn accessor_count(a:&Value, index:usize) -> Result<usize> {
    a["count"].as_u64().filter(|&n| n!=0 && n<=u32::MAX as u64).map(|n| n as usize)
        .ok_or_else(|| invalid(format!("/accessors/{index}/count"),"expected a positive u32 count"))
}

pub(crate) fn joint_attributes(attributes:&Value) -> impl Iterator<Item=&Value> {
    attributes.as_object().into_iter().flatten().filter_map(|(name,id)| name.starts_with("JOINTS_").then_some(id))
}

#[derive(Default)]
pub(crate) struct InfluenceSets {
    fields: usize,
    highest: usize,
}

impl InfluenceSets {
    pub(crate) fn observe(&mut self, name:&str) -> std::result::Result<bool,&'static str> {
        let Some(s) = name.strip_prefix("JOINTS_").or_else(|| name.strip_prefix("WEIGHTS_")) else { return Ok(false) };
        let bad = "expected a canonical skin set index";
        if s.starts_with(['+', '0']) && s != "0" { return Err(bad); }
        self.highest = self.highest.max(s.parse::<usize>().map_err(|_| bad)?);
        self.fields += 1;
        Ok(true)
    }

    pub(crate) fn count(self) -> std::result::Result<usize,&'static str> {
        // With unique canonical keys there are exactly two slots at each index.
        if self.fields != 0 && (!self.fields.is_multiple_of(2) || self.highest != self.fields/2-1) {
            return Err("expected consecutive JOINTS and WEIGHTS pairs");
        }
        Ok(self.fields/2)
    }
}

/// Count consecutive JOINTS_n and WEIGHTS_n pairs in a primitive's attributes.
/// Returns zero for unskinned attributes. Rejects gaps, unmatched sets and
/// noncanonical suffixes. Only the names are checked. Use [crate::Parsed::visit_influences]
/// to check accessor layouts, weights and palette bounds.
///
/// ```
/// let attrs = serde_json::json!({"POSITION":0,"JOINTS_0":1,"WEIGHTS_0":2});
/// assert_eq!(inlay::influence_set_count(&attrs).unwrap(),1);
/// ```
pub fn influence_set_count(attributes:&Value) -> Result<usize> {
    influence_sets_at(attributes, String::new)
}

pub(crate) fn influence_sets_at(attributes:&Value, path:impl Fn()->String) -> Result<usize> {
    let attrs = attributes.as_object().ok_or_else(|| invalid(path(),"expected an attribute object"))?;
    let mut sets = InfluenceSets::default();
    for name in attrs.keys() {
        sets.observe(name).map_err(|reason| invalid(format!("{}/{}",path(),pointer_token(name)),reason))?;
    }
    sets.count().map_err(|reason| invalid(path(),reason))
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
