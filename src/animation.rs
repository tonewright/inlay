// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Checked animation references. Hosts select tracks and evaluate interpolation.

use crate::{Parsed, ReadError, invalid, scene::{array,index}};

/// A checked channel with accessor indices and a node target.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Channel<'a> {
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
        self.checked_channels(animation, &mut AnimationChecks::new(self.limits.validation_elements))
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
            let interpolation = s.get("interpolation").map_or(Some("LINEAR"),|v| v.as_str()).ok_or_else(bad)?;
            if !matches!(interpolation,"LINEAR"|"STEP"|"CUBICSPLINE") {return Err(bad());}
            for id in [input,output] {
                if checks.checked.insert(id) {
                    let stream=self.accessor(id)?;
                    checks.budget = checks.budget.checked_sub(stream.count()).ok_or(ReadError::ValidationLimit {limit:self.limits.validation_elements})?;
                    if id != input { stream.check_finite()?; }
                }
            }
            if doc["accessors"][input]["type"]!="SCALAR" || doc["accessors"][input]["componentType"]!=5126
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
            let (input,output,interpolation) = tracks[index(&channel["sampler"],tracks.len(),"/animations/sampler")?];
            let t=&channel["target"];
            let node=index(&t["node"],nodes.len(),"/animations/target/node")?;
            let path=t["path"].as_str().ok_or_else(bad)?;
            if !targets.insert((node,path)) {return Err(bad());}
            if path != "weights" && nodes[node].get("matrix").is_some() { return Err(bad()); }
            let value = &doc["accessors"][output];
            if value["componentType"] != 5126 && !(matches!(path,"weights"|"rotation")
                && value["normalized"] == true && matches!(value["componentType"].as_u64(), Some(5120..=5123))) {
                return Err(bad());
            }
            let (kind,lanes) = match path {
                "translation"|"scale"=>("VEC3",1),
                "rotation"=>("VEC4",1),
                "weights"=>{
                    let mesh=index(&nodes[node]["mesh"],array(doc,"meshes")?.len(),"/nodes/mesh")?;
                    let n=array(&doc["meshes"][mesh]["primitives"][0],"targets")?.len();
                    ("SCALAR",n)
                }
                _=>return Err(bad()),
            };
            let n=crate::accessor::number(&doc["accessors"][input]["count"],"input count")?;
            let expected=n.checked_mul(lanes).and_then(|n| n.checked_mul(if interpolation=="CUBICSPLINE" {3} else {1})).ok_or_else(bad)?;
            if doc["accessors"][output]["type"]!=kind || doc["accessors"][output]["count"]!=expected {return Err(bad());}
            result.push(Channel{node,path,input,output,interpolation});
        }
        Ok(result)
    }
}
