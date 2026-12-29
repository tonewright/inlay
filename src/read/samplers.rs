// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::model::{Clip, document::{array, index}, format::FLOAT};
use crate::{Interpolation, Parsed, Property, Result, invalid};
use serde_json::Value;
use std::collections::BTreeMap;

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
    /// Rejects negative or unordered clocks and nonfinite queries. No pose interpolation is performed.
    pub fn key_at(self, seconds:f32) -> Result<Key<'a>> {
        if !self.ordered { return Err(invalid("/input", "key lookup requires nonnegative, strictly increasing times")); }
        if !seconds.is_finite() { return Err(invalid("", "query time must be finite")); }
        self.key(self.times.partition_point(|&v|v<=seconds).saturating_sub(1))
            .ok_or_else(|| invalid("/input", "expected at least one key"))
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
        let sources = Clip::get(self.document(), animation)?.samplers()?;
        if sources.is_empty() { return Err(invalid(format!("/animations/{animation}/samplers"), "expected at least one sampler")); }
        Ok(Samplers {file:self,sources,inputs:BTreeMap::new(),layouts:BTreeMap::new(),streams:BTreeMap::new(),
            ordered:BTreeMap::new(),remaining:bytes})
    }
}

impl Samplers<'_> {
    fn resolve(&mut self, id:usize) -> Result<()> {
        if let std::collections::btree_map::Entry::Vacant(slot)=self.streams.entry(id) {
            let a=self.file.accessor(id).map_err(|e| e.in_accessor(id))?;
            let width=a.width();
            crate::budget(a.count(),width*4,self.remaining)?;
            let values=a.values()?;
            if !values.iter().all(|v| v.is_finite()) {
                return Err(invalid(format!("/accessors/{id}"), "nonfinite animation value"));
            }
            slot.insert(Stream {values,width,component:a.component_type(),normalized:a.normalized()});
            self.remaining-=a.count()*width*4;
        }
        Ok(())
    }

    /// Cache only the input clock. Unselected output streams consume no budget.
    pub fn load_clock(&mut self, sampler:usize) -> Result<()> {
        if self.inputs.contains_key(&sampler) {return Ok(());}
        let s=self.sources.get(sampler).ok_or_else(|| invalid(format!("/samplers/{sampler}"), "missing sampler"))?;
        let n=array(self.file.document(),"accessors")?.len();
        let input=index(&s["input"],n,format_args!("/samplers/{sampler}/input"))?;
        self.resolve(input)?;
        let clock=&self.streams[&input];
        if clock.width != 1 || clock.component != FLOAT {
            return Err(invalid(format!("/samplers/{sampler}/input"), "expected float32 SCALAR key times"));
        }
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
        let output=index(&s["output"],n,format_args!("/samplers/{sampler}/output"))?;
        let interpolation = Interpolation::read(s, format_args!("/samplers/{sampler}/interpolation"))?;
        self.resolve(output)?;
        self.layouts.insert(sampler,Layout {input:self.inputs[&sampler],output,interpolation});
        Ok(())
    }

    /// Bytes still available for decoded float arrays.
    pub fn remaining(&self) -> usize { self.remaining }

    /// Borrow a loaded sampler's time stream in file order, including legacy unordered clocks.
    pub fn times(&self, sampler:usize) -> Result<&[f32]> {
        let input = self.inputs.get(&sampler)
            .ok_or_else(|| invalid(format!("/samplers/{sampler}/input"), "clock has not been loaded"))?;
        Ok(&self.streams[input].values)
    }

    /// Check the exact output length and component format for a selected property.
    /// Legacy unordered clocks can be iterated in storage order but cannot use [Track::key_at].
    pub fn track(&self, sampler:usize, property:Property) -> Result<Track<'_>> {
        let times=self.times(sampler)?;
        let output_error = |reason| invalid(format!("/samplers/{sampler}/output"), reason);
        let layout = self.layouts.get(&sampler).ok_or_else(|| output_error("output has not been loaded"))?;
        let stream=&self.streams[&layout.output];
        let (_,kind,lanes)=property.layout();
        let width=kind.width().checked_mul(lanes).ok_or_else(|| output_error("key width overflow"))?;
        if stream.width!=kind.width() || !property.accepts(stream.component,stream.normalized) ||
            times.len().checked_mul(width).and_then(|n|n.checked_mul(layout.interpolation.rows()))!=Some(stream.values.len()) {
            return Err(output_error("accessor format or count does not match the key layout"));
        }
        Ok(Track {times,values:&stream.values,interpolation:layout.interpolation,width,ordered:self.ordered[&layout.input]})
    }
}
