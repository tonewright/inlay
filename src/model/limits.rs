// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Resource limits for callers handling large or untrusted files.

use crate::ReadError;
use serde_json::Value;

/// Default cap for each materialized numeric array, in bytes. Use range reads for larger arrays.
pub const DEFAULT_DECODE_BYTES: usize = 256 * 1024 * 1024;

pub(crate) fn budget(count: usize, element: usize, limit: usize) -> crate::Result<()> {
    let requested = count.saturating_mul(element);
    if requested > limit || requested > isize::MAX as usize {
        return Err(ReadError::Limit { requested, limit: limit.min(isize::MAX as usize) });
    }
    Ok(())
}

/// Limits applied by the bounded reader constructors. All limits are inclusive.
///
/// ```
/// use inlay::{Limits, Parsed, ReadError};
/// fn inspect(input: &[u8]) -> Result<(), ReadError> {
///     let limits = Limits { json_bytes: 1 << 20, decoded_bytes: 16 << 20, validation_elements: 500_000 };
///     Parsed::of_with_limits(input, limits)?.validate()
/// }
/// ```
///
/// Limit the input file separately. These counters do not measure total process memory or elapsed time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Maximum padded JSON length in bytes, checked before deserialization.
    pub json_bytes: usize,
    /// Maximum bytes per materialized numeric output. Caller-provided slices are independent.
    pub decoded_bytes: usize,
    /// Maximum logical accessor elements plus referenced index and skin rows per validation pass.
    pub validation_elements: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self { json_bytes: usize::MAX, decoded_bytes: DEFAULT_DECODE_BYTES, validation_elements: usize::MAX }
    }
}

impl Limits {
    pub(crate) fn json(self, json: &[u8]) -> Result<(), ReadError> {
        budget(json.len(), 1, self.json_bytes)
    }

    pub(crate) fn check_work(self, count:usize) -> Result<(),ReadError> {
        let limit = self.validation_elements;
        if count > limit { return Err(ReadError::ValidationLimit {limit}); }
        Ok(())
    }

    pub(crate) fn validation(self, doc: &Value, full: bool) -> Result<(), ReadError> {
        let mut left = self.validation_elements;
        let mut charge = |a:&Value, i:usize| {
            let count = super::document::accessor_count(a,i)?;
            if self.validation_elements != usize::MAX {
                left = left.checked_sub(count).ok_or(ReadError::ValidationLimit { limit:self.validation_elements })?;
            }
            Ok::<_, ReadError>(())
        };
        let accessors = super::document::array(doc, "accessors")?;
        for (i,a) in accessors.iter().enumerate() { charge(a,i)?; }
        if full && self.validation_elements != usize::MAX {
            for mesh in super::document::array(doc, "meshes")? {
                for p in super::document::array(mesh, "primitives")? {
                    let mut reference = |v: &Value| {
                        if let Some(i) = v.as_u64().and_then(|n| usize::try_from(n).ok()).filter(|&i| i<accessors.len()) {
                            charge(&accessors[i],i)?;
                        }
                        Ok::<_, ReadError>(())
                    };
                    reference(&p["indices"])?;
                    for id in super::document::joint_attributes(&p["attributes"]) { reference(id)?; }
                }
            }
        }
        Ok(())
    }
}
