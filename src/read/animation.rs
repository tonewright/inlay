// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Check animation references and sample times. The caller evaluates interpolation.

use crate::model::format::FLOAT;
use crate::model::{Clip, document::{array, array_at, index}};
use crate::{Parsed, Property, ReadError, invalid};

/// A checked channel with accessor indices and a node target.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Channel<'a> {
    /// Sampler index within the animation.
    pub sampler: usize,
    /// Target node.
    pub node: usize,
    /// Translation, rotation, scale or weights, with glTF spelling.
    pub path: &'a str,
    /// Time accessor in seconds.
    pub input: usize,
    /// Value accessor, including both tangents for cubic interpolation.
    pub output: usize,
    /// LINEAR, STEP or CUBICSPLINE.
    pub interpolation: &'a str,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Check { Finite, Clock }

pub(crate) struct AnimationChecks {
    streams: std::collections::BTreeMap<usize, Check>,
    budget: usize,
}

impl AnimationChecks {
    pub(crate) fn new(budget: usize) -> Self {
        Self { streams: Default::default(), budget }
    }

    fn check(&mut self, file: &Parsed<'_>, id: usize, required: Check) -> crate::Result<()> {
        use std::collections::btree_map::Entry;
        let slot = self.streams.entry(id);
        if let Entry::Occupied(done) = &slot
            && (required == Check::Finite || *done.get() == Check::Clock) {
            return Ok(());
        }
        let stream = file.accessor(id).map_err(|e| e.in_accessor(id))?;
        let first = matches!(slot, Entry::Vacant(_));
        if first {
            self.budget = self.budget.checked_sub(stream.count())
                .ok_or(ReadError::ValidationLimit { limit: file.limits().validation_elements })?;
        }
        if required == Check::Clock {
            check_clock(&stream, &file.document()["accessors"][id], id)?;
        }
        // A sparse clock can hide nonfinite base rows behind finite overrides.
        if first && (required == Check::Finite || (stream.is_sparse() && stream.has_base())) {
            stream.check_finite().map_err(|e| e.in_accessor(id))?;
        }
        slot.insert_entry(required);
        Ok(())
    }
}

fn check_clock(times: &crate::Accessor<'_>, value: &serde_json::Value, id: usize) -> crate::Result<()> {
    if times.width() != 1 || times.component_type() != FLOAT
        || ["min", "max"].iter().any(|&k| value[k].as_array()
            .is_none_or(|v| v.len() != 1 || !v[0].is_number())) {
        return Err(invalid(format!("/accessors/{id}"), "expected float32 SCALAR key times with min and max"));
    }
    let mut last = -1.;
    let mut block = [[0.]; 256];
    for at in (0..times.count()).step_by(block.len()) {
        let end = at.saturating_add(block.len()).min(times.count());
        times.floats(at..end, &mut block[..end-at]).map_err(|e| e.in_accessor(id))?;
        for &[time] in &block[..end-at] {
            if !time.is_finite() || time < 0. || time <= last {
                return Err(invalid(format!("/accessors/{id}"), "key times must be finite, nonnegative and strictly increasing"));
            }
            last = time;
        }
    }
    Ok(())
}

impl Parsed<'_> {
    /// Resolve a core animation. Checks monotonically increasing finite times,
    /// output widths, count, interpolation and targets. Does not sample a pose.
    pub fn animation_channels(&self, animation:usize) -> Result<Vec<Channel<'_>>,ReadError> {
        self.checked_channels(animation, &mut AnimationChecks::new(self.limits().validation_elements))
    }

    pub(crate) fn checked_channels(&self, animation: usize, checks: &mut AnimationChecks)
        -> Result<Vec<Channel<'_>>, ReadError> {
        let doc = self.document();
        let clip = Clip::get(doc, animation)?;
        let samplers = clip.samplers()?;
        let channels = clip.channels()?;
        let count = array(doc,"accessors")?.len();
        let nodes = array(doc,"nodes")?;
        if samplers.is_empty() {
            return Err(invalid(format!("/animations/{animation}/samplers"), "expected at least one sampler"));
        }
        if channels.is_empty() {
            return Err(invalid(format!("/animations/{animation}/channels"), "expected at least one channel"));
        }
        let mut targets = std::collections::BTreeSet::new();
        let mut tracks = Vec::with_capacity(samplers.len());
        for (i, s) in samplers.iter().enumerate() {
            let (input, output) = clip.streams(i, s, count)?;
            let interpolation = crate::Interpolation::read(s, format_args!("/animations/{animation}/samplers/{i}/interpolation"))?;
            checks.check(self, input, Check::Clock)?;
            checks.check(self, output, Check::Finite)?;
            tracks.push((input,output,interpolation));
        }
        let mut result = Vec::with_capacity(channels.len());
        for (i, channel) in channels.iter().enumerate() {
            let sampler = clip.sampler(i, channel, tracks.len())?;
            let (input,output,interpolation) = tracks[sampler];
            let t=&channel["target"];
            let node = clip.node(i, t, nodes.len())?;
            let bad_path = || invalid(format!("/animations/{animation}/channels/{i}/target/path"),
                "expected translation, rotation, scale or weights");
            let path = t["path"].as_str().ok_or_else(bad_path)?;
            if !targets.insert((node, path)) {
                return Err(invalid(format!("/animations/{animation}/channels/{i}/target"), "duplicate node and path"));
            }
            if path != "weights" && nodes[node].get("matrix").is_some() {
                return Err(invalid(format!("/nodes/{node}/matrix"), "cannot animate a transform on a node with a matrix"));
            }
            let value = &doc["accessors"][output];
            let property = if path == "weights" {
                let meshes = array(doc, "meshes")?;
                let mesh = index(&nodes[node]["mesh"], meshes.len(), format_args!("/nodes/{node}/mesh"))?;
                let primitive = &meshes[mesh]["primitives"][0];
                let targets = array_at(primitive, "targets", || format!("/meshes/{mesh}/primitives/0/targets"))?;
                if targets.is_empty() {
                    return Err(invalid(format!("/meshes/{mesh}/primitives/0/targets"), "animated weights require morph targets"));
                }
                Property::Weights(targets.len())
            } else {
                Property::transform(path).ok_or_else(bad_path)?
            };
            let component = value["componentType"].as_u64();
            if !component.is_some_and(|c| property.accepts(c, value["normalized"] == true)) {
                if component.is_some_and(|c| property.accepts(c, true)) {
                    return Err(invalid(format!("/accessors/{output}/normalized"), "integer animation output must be normalized"));
                }
                return Err(invalid(format!("/accessors/{output}/componentType"), "incompatible animation output component"));
            }
            let (_,kind,lanes)=property.layout();
            let n=crate::model::document::number(&doc["accessors"][input]["count"],"input count")?;
            let expected = n.checked_mul(lanes).and_then(|n| n.checked_mul(interpolation.rows()))
                .ok_or_else(|| invalid(format!("/accessors/{output}/count"), "key count overflow"))?;
            if value["type"] != kind.as_str() {
                return Err(invalid(format!("/accessors/{output}/type"), format!("expected {} for {path}", kind.as_str())));
            }
            if value["count"] != expected {
                return Err(invalid(format!("/accessors/{output}/count"), format!("expected {expected} elements for {path}")));
            }
            result.push(Channel{sampler,node,path,input,output,interpolation:interpolation.as_str()});
        }
        Ok(result)
    }
}
