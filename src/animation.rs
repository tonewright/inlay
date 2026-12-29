// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Check animation references and sample times. The caller evaluates interpolation.

use crate::format::FLOAT;
use crate::{Parsed, ReadError, invalid, document::{array,index}};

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
        let bad = || invalid(format!("/animations/{animation}"),"invalid sampler, target, time or output");
        if samplers.is_empty() || channels.is_empty() {return Err(bad());}
        let mut targets = std::collections::BTreeSet::new();
        let mut tracks = Vec::with_capacity(samplers.len());
        for s in samplers {
            let input = index(&s["input"],count,"/animations/samplers/input")?;
            let output = index(&s["output"],count,"/animations/samplers/output")?;
            let interpolation = crate::Interpolation::read(s)?;
            for id in [input,output] {
                if checks.checked.insert(id) {
                    let stream=self.accessor(id)?;
                    checks.budget = checks.budget.checked_sub(stream.count()).ok_or(ReadError::ValidationLimit {limit:self.limits().validation_elements})?;
                    if id != input { stream.check_finite()?; }
                }
            }
            if doc["accessors"][input]["type"]!="SCALAR" || doc["accessors"][input]["componentType"]!=FLOAT
                || ["min","max"].iter().any(|&k| doc["accessors"][input][k].as_array()
                    .is_none_or(|v| v.len() != 1 || !v[0].is_number())) { return Err(bad()); }
            if checks.timed.insert(input) {
                let times=self.accessor(input)?;
                let mut last=-1.;
                let mut block=[[0.];256];
                for at in (0..times.count()).step_by(block.len()) {
                    let end=at.saturating_add(block.len()).min(times.count());
                    times.floats(at..end,&mut block[..end-at])?;
                    for &[time] in &block[..end-at] {
                        if !time.is_finite() || time<0. || time<=last {return Err(bad());}
                        last=time;
                    }
                }
            }
            tracks.push((input,output,interpolation));
        }
        let mut result = Vec::with_capacity(channels.len());
        for channel in channels {
            let sampler=index(&channel["sampler"],tracks.len(),"/animations/sampler")?;
            let (input,output,interpolation) = tracks[sampler];
            let t=&channel["target"];
            let node=index(&t["node"],nodes.len(),"/animations/target/node")?;
            let path=t["path"].as_str().ok_or_else(bad)?;
            if !targets.insert((node,path)) {return Err(bad());}
            if path != "weights" && nodes[node].get("matrix").is_some() { return Err(bad()); }
            let value = &doc["accessors"][output];
            let property = if path=="weights" {
                let mesh=index(&nodes[node]["mesh"],array(doc,"meshes")?.len(),"/nodes/mesh")?;
                crate::Property::Weights(array(&doc["meshes"][mesh]["primitives"][0],"targets")?.len())
            } else {crate::Property::transform(path).ok_or_else(bad)?};
            if !property.accepts(value["componentType"].as_u64().ok_or_else(bad)?,value["normalized"]==true) {
                return Err(bad());
            }
            let (_,kind,lanes)=property.layout();
            let n=crate::document::number(&doc["accessors"][input]["count"],"input count")?;
            let expected=n.checked_mul(lanes).and_then(|n| n.checked_mul(interpolation.rows())).ok_or_else(bad)?;
            if doc["accessors"][output]["type"]!=kind.as_str() || doc["accessors"][output]["count"]!=expected {return Err(bad());}
            result.push(Channel{sampler,node,path,input,output,interpolation:interpolation.as_str()});
        }
        Ok(result)
    }
}
