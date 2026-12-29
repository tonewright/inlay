// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Resource limits for callers handling large or untrusted files.

use crate::{ReadError, budget};
use serde_json::Value;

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
        Self { json_bytes: usize::MAX, decoded_bytes: crate::DEFAULT_DECODE_BYTES, validation_elements: usize::MAX }
    }
}

impl Limits {
    pub(crate) fn json(self, json: &[u8]) -> Result<(), ReadError> {
        budget(json.len(), 1, self.json_bytes)
    }

    pub(crate) fn validation(self, doc: &Value, full: bool) -> Result<(), ReadError> {
        if self.validation_elements == usize::MAX { return Ok(()); }
        let mut left = self.validation_elements;
        let mut charge = |a: &Value| {
            let count = a["count"].as_u64().unwrap_or(0);
            left = usize::try_from(count).ok().and_then(|n| left.checked_sub(n))
                .ok_or(ReadError::ValidationLimit { limit: self.validation_elements })?;
            Ok::<_, ReadError>(())
        };
        let accessors = crate::document::array(doc, "accessors")?;
        for a in accessors { charge(a)?; }
        if full {
            for mesh in crate::document::array(doc, "meshes")? {
                for p in crate::document::array(mesh, "primitives")? {
                    let mut reference = |v: &Value| {
                        if let Some(a) = v.as_u64().and_then(|n| usize::try_from(n).ok()).and_then(|i| accessors.get(i)) {
                            charge(a)?;
                        }
                        Ok::<_, ReadError>(())
                    };
                    reference(&p["indices"])?;
                    if let Some(attrs) = p["attributes"].as_object() {
                        for (name, id) in attrs {
                            if name.starts_with("JOINTS_") { reference(id)?; }
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
