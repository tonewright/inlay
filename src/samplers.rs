// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::format::{BYTE, UNSIGNED_BYTE, SHORT, UNSIGNED_SHORT, FLOAT};
use crate::{Bin, Component, Dimensions, Parsed, ReadError, invalid, scene::{array,index}};
use serde_json::{Value,json};
use std::collections::{BTreeMap,BTreeSet};

type Result<T> = std::result::Result<T,ReadError>;
fn bad() -> ReadError { invalid("/animations/samplers","invalid clock, interpolation, layout or key count") }

/// glTF interpolation record layout. Evaluation belongs to the caller.
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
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
        match self { Self::Step=>"STEP", Self::Linear=>"LINEAR", Self::CubicSpline=>"CUBICSPLINE" }
    }
    pub(crate) fn read(s:&Value) -> Result<Self> {
        match s.get("interpolation").map_or(Some("LINEAR"),Value::as_str) {
            Some("STEP")=>Ok(Self::Step), Some("LINEAR")=>Ok(Self::Linear),
            Some("CUBICSPLINE")=>Ok(Self::CubicSpline), _=>Err(bad()),
        }
    }
    pub(crate) fn rows(self) -> usize { if self==Self::CubicSpline {3} else {1} }
}

/// Target property and number of morph weights per key where applicable.
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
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
    pub fn transform(path:&str) -> Option<Self> {
        match path {
            "translation"=>Some(Self::Translation), "rotation"=>Some(Self::Rotation),
            "scale"=>Some(Self::Scale), _=>None,
        }
    }

    pub(crate) fn accepts(self,component:u64,normalized:bool) -> bool {
        component==FLOAT || (normalized && matches!(self,Self::Weights(_)|Self::Rotation)
            && matches!(component, BYTE | UNSIGNED_BYTE | SHORT | UNSIGNED_SHORT))
    }

    pub(crate) fn layout(self) -> (&'static str,Dimensions,usize) {
        match self {
            Self::Translation=>("translation",Dimensions::Vec3,1),
            Self::Rotation=>("rotation",Dimensions::Vec4,1),
            Self::Scale=>("scale",Dimensions::Vec3,1),
            Self::Weights(n)=>("weights",Dimensions::Scalar,n),
        }
    }
}

/// A decoded key. Tangents are present only for cubic tracks.
pub struct Key<'a> {
    /// Time in seconds.
    pub time:f32,
    /// Components in file order.
    pub value:&'a [f32],
    /// Incoming and outgoing derivatives per second.
    pub tangents:Option<(&'a [f32],&'a [f32])>,
}

/// One borrowed sampler. Keys and lookup allocate nothing.
#[derive(Clone,Copy)]
pub struct Track<'a> {
    times:&'a [f32],
    values:&'a [f32],
    interpolation:Interpolation,
    width:usize,
    ordered:bool,
}

impl<'a> Track<'a> {
    /// Sample times in seconds.
    pub fn times(self) -> &'a [f32] { self.times }
    /// The interpolation specified in the file, defaulting to LINEAR.
    pub fn interpolation(self) -> Interpolation { self.interpolation }

    /// Borrow a key by ordinal, or None past the last key.
    pub fn key(self, at:usize) -> Option<Key<'a>> {
        let time=*self.times.get(at)?;
        let w=self.width;
        let row=&self.values[at*w*self.interpolation.rows()..];
        let (value,tangents)=if self.interpolation==Interpolation::CubicSpline {
            (&row[w..2*w],Some((&row[..w],&row[2*w..3*w])))
        } else { (&row[..w],None) };
        Some(Key {time,value,tangents})
    }

    /// Iterate over the stored keys without evaluating interpolation.
    pub fn keys(self) -> impl ExactSizeIterator<Item=Key<'a>> {
        (0..self.times.len()).map(move |i|self.key(i).unwrap())
    }

    /// Find the preceding or exact key in logarithmic time, clamping to the endpoints.
    /// Rejects unordered clocks and nonfinite queries. No pose interpolation is performed.
    pub fn key_at(self, seconds:f32) -> Result<Key<'a>> {
        if !self.ordered || !seconds.is_finite() { return Err(bad()); }
        self.key(self.times.partition_point(|&v|v<=seconds).saturating_sub(1)).ok_or_else(bad)
    }
}

struct Stream { values:Vec<f32>, width:usize, component:u64, normalized:bool }
struct Layout { input:usize, output:usize, interpolation:Interpolation }

/// Selected animation streams. Shared clocks and outputs are decoded once per reader.
/// Call [Parsed::animation_channels] first for strict whole-clip and target validation.
pub struct Samplers<'a> {
    file:&'a Parsed<'a>,
    sources:&'a [Value],
    inputs:BTreeMap<usize,usize>,
    layouts:BTreeMap<usize,Layout>,
    streams:BTreeMap<usize,Stream>,
    ordered:BTreeMap<usize,bool>,
    remaining:usize,
}

impl Parsed<'_> {
    /// Start a selective sampler reader with an aggregate decoded byte budget.
    /// Individual accessor limits also apply. No arrays are decoded until [Samplers::load_clock] or [Samplers::load].
    pub fn samplers(&self, animation:usize, bytes:usize) -> Result<Samplers<'_>> {
        let sources=array(&self.document()["animations"][animation],"samplers")?;
        if sources.is_empty() {return Err(bad());}
        Ok(Samplers {file:self,sources,inputs:BTreeMap::new(),layouts:BTreeMap::new(),streams:BTreeMap::new(),
            ordered:BTreeMap::new(),remaining:bytes})
    }
}

impl Samplers<'_> {
    fn resolve(&mut self, id:usize) -> Result<()> {
        if let std::collections::btree_map::Entry::Vacant(slot)=self.streams.entry(id) {
            let a=self.file.accessor(id)?;
            let width=a.width();
            crate::budget(a.count(),width*4,self.remaining)?;
            let values=a.values()?;
            if !values.iter().all(|v|v.is_finite()) {return Err(bad());}
            slot.insert(Stream {values,width,component:a.component_type(),normalized:a.normalized()});
            self.remaining-=a.count()*width*4;
        }
        Ok(())
    }

    /// Cache only the input clock. Unselected output streams consume no budget.
    pub fn load_clock(&mut self, sampler:usize) -> Result<()> {
        if self.inputs.contains_key(&sampler) {return Ok(());}
        let s=self.sources.get(sampler).ok_or_else(bad)?;
        let n=array(self.file.document(),"accessors")?.len();
        let input=index(&s["input"],n,"/animations/samplers/input")?;
        self.resolve(input)?;
        let clock=&self.streams[&input];
        if clock.width!=1 || clock.component!=FLOAT { return Err(bad()); }
        self.ordered.entry(input).or_insert_with(||clock.values[0]>=0. && clock.values.windows(2).all(|p|p[0]<p[1]));
        self.inputs.insert(sampler,input);
        Ok(())
    }

    /// Decode this sampler's input and output, checking finite values and storage.
    /// Use [Self::track] for the property-specific count and shape checks.
    /// Loaded streams remain cached, including on a later error.
    pub fn load(&mut self, sampler:usize) -> Result<()> {
        if self.layouts.contains_key(&sampler) {return Ok(());}
        self.load_clock(sampler)?;
        let s=&self.sources[sampler];
        let n=array(self.file.document(),"accessors")?.len();
        let output=index(&s["output"],n,"/animations/samplers/output")?;
        let interpolation=Interpolation::read(s)?;
        self.resolve(output)?;
        self.layouts.insert(sampler,Layout {input:self.inputs[&sampler],output,interpolation});
        Ok(())
    }

    /// Bytes still available for decoded float arrays.
    pub fn remaining(&self) -> usize { self.remaining }

    /// Borrow a loaded sampler's time stream in file order, including legacy unordered clocks.
    pub fn times(&self, sampler:usize) -> Result<&[f32]> {
        let input=self.inputs.get(&sampler).ok_or_else(bad)?;
        Ok(&self.streams[input].values)
    }

    /// Check the exact output length and component format for a selected property.
    /// Legacy unordered clocks can be iterated in storage order but cannot use [Track::key_at].
    pub fn track(&self, sampler:usize, property:Property) -> Result<Track<'_>> {
        let times=self.times(sampler)?;
        let layout=self.layouts.get(&sampler).ok_or_else(bad)?;
        let stream=&self.streams[&layout.output];
        let (_,kind,lanes)=property.layout();
        let width=kind.width().checked_mul(lanes).ok_or_else(bad)?;
        if stream.width!=kind.width() || !property.accepts(stream.component,stream.normalized) ||
            times.len().checked_mul(width).and_then(|n|n.checked_mul(layout.interpolation.rows()))!=Some(stream.values.len()) {
            return Err(bad());
        }
        Ok(Track {times,values:&stream.values,interpolation:layout.interpolation,width,ordered:self.ordered[&layout.input]})
    }
}

/// A float32 channel for [Bin::animation]. Supply cubic rows in tangent, value, tangent order.
pub struct AnimationChannel<'a> {
    /// Target node index. The caller supplies the corresponding node table.
    pub node:usize,
    /// Property and output shape.
    pub property:Property,
    /// Key record layout.
    pub interpolation:Interpolation,
    /// Packed components in glTF order.
    pub values:&'a [f32],
}

impl Bin<'_> {
    /// Append an animation with one shared clock, returning its JSON object.
    /// Rejects duplicate targets, unordered or negative times, nonfinite floats and wrong counts.
    /// Errors leave the builder untouched. Check node references on the finished document.
    pub fn animation(&mut self, name:&str, times:&[f32], tracks:&[AnimationChannel<'_>]) -> Result<Value> {
        if times.is_empty() || tracks.is_empty() || times[0]<0. || times.windows(2).any(|p|p[0]>=p[1]) {return Err(bad());}
        let mut part=Bin::default();
        let base=self.accessors().len();
        let clock=part.view_f32(times.len(),None,|out|out.copy_from_slice(times))?;
        let clock=part.accessor(clock,Component::F32,Dimensions::Scalar,times.len(),0)?;
        part.bound(clock,&times[..1],&times[times.len()-1..])?;
        let mut used=BTreeSet::new();
        let mut samplers=Vec::new();
        let mut channels=Vec::new();
        for t in tracks {
            let (path,kind,lanes)=t.property.layout();
            let count=times.len().checked_mul(t.interpolation.rows()).and_then(|n|n.checked_mul(lanes)).ok_or_else(bad)?;
            if count==0 || count.checked_mul(kind.width())!=Some(t.values.len()) || t.node>u32::MAX as usize ||
                !used.insert((t.node,path)) {return Err(bad());}
            let v=part.view_f32(t.values.len(),None,|out|out.copy_from_slice(t.values))?;
            let output=part.accessor(v,Component::F32,kind,count,0)?;
            channels.push(json!({"sampler":samplers.len(),"target":{"path":path,"node":t.node}}));
            samplers.push(json!({"input":base+clock,"output":base+output,"interpolation":t.interpolation.as_str()}));
        }
        self.append(part)?;
        Ok(json!({"name":name,"samplers":samplers,"channels":channels}))
    }
}
