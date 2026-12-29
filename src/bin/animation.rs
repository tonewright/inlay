// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{Bin, Component, Dimensions, Interpolation, Property, Result, invalid};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// A float32 channel for [Bin::animation]. Supply cubic rows in tangent, value, tangent order.
pub struct AnimationChannel<'a> {
    /// Target node index. The caller supplies the corresponding node table.
    pub node: usize,
    /// Property and output shape.
    pub property: Property,
    /// Key record layout.
    pub interpolation: Interpolation,
    /// Packed components in glTF order.
    pub values: &'a [f32],
}

impl Bin<'_> {
    /// Append an animation with one shared clock, returning its JSON object.
    /// Rejects duplicate targets, unordered or negative times, nonfinite floats and wrong counts.
    /// Errors leave the builder untouched. Check node references on the finished document.
    pub fn animation(&mut self, name: &str, times: &[f32], tracks: &[AnimationChannel<'_>]) -> Result<Value> {
        if times.is_empty() || times[0] < 0. || times.windows(2).any(|p| p[0] >= p[1]) {
            return Err(invalid("/samplers", "expected nonnegative, strictly increasing key times"));
        }
        if tracks.is_empty() { return Err(invalid("/channels", "expected at least one channel")); }
        let mut part = Bin::default();
        let base = self.accessors().len();
        let clock = part.view_f32(times.len(), None, |out| out.copy_from_slice(times))?;
        let clock = part.accessor(clock, Component::F32, Dimensions::Scalar, times.len(), 0)?;
        part.bound(clock, &times[..1], &times[times.len() - 1..])?;
        let mut used = BTreeSet::new();
        let mut samplers = Vec::new();
        let mut channels = Vec::new();
        for (i, t) in tracks.iter().enumerate() {
            let (path, kind, lanes) = t.property.layout();
            let count = times.len().checked_mul(t.interpolation.rows()).and_then(|n| n.checked_mul(lanes))
                .ok_or_else(|| invalid(format!("/samplers/{i}/output"), "key count overflow"))?;
            if count == 0 || count.checked_mul(kind.width()) != Some(t.values.len()) {
                return Err(invalid(format!("/samplers/{i}/output"), "value count does not match the key layout"));
            }
            if t.node > u32::MAX as usize {
                return Err(invalid(format!("/channels/{i}/target/node"), "node index exceeds u32"));
            }
            if !used.insert((t.node, path)) {
                return Err(invalid(format!("/channels/{i}/target"), "duplicate node and path"));
            }
            let v = part.view_f32(t.values.len(), None, |out| out.copy_from_slice(t.values))?;
            let output = part.accessor(v, Component::F32, kind, count, 0)?;
            channels.push(json!({"sampler": samplers.len(), "target": {"path": path, "node": t.node}}));
            samplers.push(json!({"input": base + clock, "output": base + output, "interpolation": t.interpolation.as_str()}));
        }
        self.append(part)?;
        Ok(json!({"name": name, "samplers": samplers, "channels": channels}))
    }
}
