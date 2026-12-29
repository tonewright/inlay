// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Check animation references and sample times. The caller evaluates interpolation.

use crate::model::format::FLOAT;
use crate::{Parsed, ReadError, invalid, model::document::{array,index}};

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

pub(crate) struct AnimationChecks {
    checked: std::collections::BTreeSet<usize>,
    timed: std::collections::BTreeSet<usize>,
    budget: usize,
}

impl AnimationChecks {
    pub(crate) fn new(budget: usize) -> Self {
        Self { checked: Default::default(), timed: Default::default(), budget }
    }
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
        let a = &doc["animations"][animation];
        let samplers = array(a,"samplers")?;
        let channels = array(a,"channels")?;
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
            let input = index(&s["input"],count,format_args!("/animations/{animation}/samplers/{i}/input"))?;
            let output = index(&s["output"],count,format_args!("/animations/{animation}/samplers/{i}/output"))?;
            let interpolation = crate::Interpolation::read(s, format_args!("/animations/{animation}/samplers/{i}/interpolation"))?;
            for id in [input,output] {
                if checks.checked.insert(id) {
                    let stream=self.accessor(id)?;
                    checks.budget = checks.budget.checked_sub(stream.count()).ok_or(ReadError::ValidationLimit {limit:self.limits().validation_elements})?;
                    if id != input {
                        stream.check_finite().map_err(|e| e.at(format!("/accessors/{id}")))?;
                    }
                }
            }
            if doc["accessors"][input]["type"]!="SCALAR" || doc["accessors"][input]["componentType"]!=FLOAT
                || ["min","max"].iter().any(|&k| doc["accessors"][input][k].as_array()
                    .is_none_or(|v| v.len() != 1 || !v[0].is_number())) {
                return Err(invalid(format!("/accessors/{input}"), "expected float32 SCALAR key times with min and max"));
            }
            if checks.timed.insert(input) {
                let times=self.accessor(input)?;
                let mut last=-1.;
                let mut block=[[0.];256];
                for at in (0..times.count()).step_by(block.len()) {
                    let end=at.saturating_add(block.len()).min(times.count());
                    times.floats(at..end,&mut block[..end-at])?;
                    for &[time] in &block[..end-at] {
                        if !time.is_finite() || time < 0. || time <= last {
                            return Err(invalid(format!("/accessors/{input}"), "key times must be finite, nonnegative and strictly increasing"));
                        }
                        last=time;
                    }
                }
            }
            tracks.push((input,output,interpolation));
        }
        let mut result = Vec::with_capacity(channels.len());
        for (i, channel) in channels.iter().enumerate() {
            let sampler=index(&channel["sampler"],tracks.len(),format_args!("/animations/{animation}/channels/{i}/sampler"))?;
            let (input,output,interpolation) = tracks[sampler];
            let t=&channel["target"];
            let node=index(&t["node"],nodes.len(),format_args!("/animations/{animation}/channels/{i}/target/node"))?;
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
            let property = if path=="weights" {
                let mesh=index(&nodes[node]["mesh"],array(doc,"meshes")?.len(),format_args!("/nodes/{node}/mesh"))?;
                crate::Property::Weights(array(&doc["meshes"][mesh]["primitives"][0],"targets")?.len())
            } else {crate::Property::transform(path).ok_or_else(bad_path)?};
            if !value["componentType"].as_u64().is_some_and(|c| property.accepts(c, value["normalized"] == true)) {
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
