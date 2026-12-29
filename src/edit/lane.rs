// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Exclusive storage checks for dense attribute edits.

use std::ops::Range;
use serde_json::Value;
use crate::{ReadError, Result, invalid, model::document::{array, byte_field}};

pub(super) struct Span {
    pub(super) accessor: usize,
    pub(super) view: usize,
    pub(super) bytes: Range<usize>,
    pub(super) stride: usize,
    pub(super) count: usize,
}

fn items(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

fn refers(v: &Value, id: usize) -> bool {
    v.as_u64() == Some(id as u64)
}

#[derive(Default)]
pub(super) struct View {
    pub(super) shared: bool,
    image: bool,
    first: Option<usize>,
    other: Vec<usize>,
    pub(super) sparse: usize,
}

impl View {
    pub(super) fn rows(&self) -> impl Iterator<Item = usize> + '_ {
        self.first.into_iter().chain(self.other.iter().copied())
    }
}

pub(super) struct Storage {
    pub(super) views: Vec<View>,
    ranges: Vec<Prefix>,
}

struct Prefix {
    start: usize,
    end: usize,
    id: usize,
    second: usize,
}

impl Storage {
    pub(super) fn new(doc: &Value, bin: usize) -> Result<Self> {
        let table = array(doc, "bufferViews")?;
        let accessors = array(doc, "accessors")?;
        let mut views: Vec<_> = (0..table.len()).map(|_| View::default()).collect();
        let mut ranges = Vec::with_capacity(table.len());
        let declared = crate::model::layout::declared(doc,bin)?;
        for (i, v) in table.iter().enumerate() {
            if v.get("extensions").is_some() { return Err(invalid("/bufferViews","extended storage")); }
            let r = crate::model::layout::View::extent(v,i,declared)?;
            ranges.push(Prefix {start:r.start,end:r.end,id:i,second:0});
        }
        ranges.sort_unstable_by_key(|r| (r.start,r.end,r.id));
        let mut longest = (0, 0);
        let mut second = 0;
        // Keep both furthest ends in each prefix so a query can exclude its own view.
        for r in &mut ranges {
            let Prefix { start, end, id:i, .. } = *r;
            if start < longest.0 {
                views[i].shared = true;
                views[longest.1].shared = true;
            }
            if end > longest.0 {
                second = longest.0;
                longest = (end, i);
            } else {
                second = second.max(end);
            }
            *r = Prefix { start, end: longest.0, id: longest.1, second };
        }
        let view = |v:&Value| -> Result<usize> {
            crate::model::document::index(&v["bufferView"], table.len(), "/bufferViews")
        };
        for image in array(doc, "images")? {
            if image.get("bufferView").is_some() { let v = &mut views[view(image)?]; v.image = true; v.shared = true; }
        }
        for (i, a) in accessors.iter().enumerate() {
            if a.get("bufferView").is_some() {
                let v = &mut views[view(a)?];
                if v.first.is_none() { v.first = Some(i); } else { v.other.push(i); }
            }
            if let Some(s) = a.get("sparse") {
                for k in ["indices","values"] { views[view(&s[k])?].sparse += 1; }
            }
        }
        Ok(Self { views, ranges })
    }

    fn overlaps(&self, span: &Span) -> bool {
        let n = self.ranges.partition_point(|r| r.start < span.bytes.end);
        let Some(last) = self.ranges[..n].last() else { return false };
        let other = if last.id == span.view { last.second } else { last.end };
        other > span.bytes.start
    }
}

pub(super) struct Exclusive {
    storage: Storage,
    uses: Vec<u8>,
}

impl Exclusive {
    pub(super) fn new(doc: &Value, bin: usize) -> Result<Self> {
        let mut uses = vec![0u8; array(doc, "accessors")?.len()];
        crate::accessor_uses(doc, |id, _| {
            uses[id] = uses[id].saturating_add(1);
            Ok(())
        })?;
        Ok(Self { storage: Storage::new(doc, bin)?, uses })
    }

    pub(super) fn check(&self, span: &Span, size: usize, subject: &str, doc: &Value) -> Result<()> {
        let v = &self.storage.views[span.view];
        if self.uses[span.accessor] != 1 || v.image || v.sparse != 0 || (v.shared && self.storage.overlaps(span)) {
            return Err(ReadError::Unsupported(format!("shared {subject} storage")));
        }
        for id in v.rows() {
            if id != span.accessor { span.disjoint(size, subject, doc, &doc["accessors"][id])?; }
        }
        Ok(())
    }
}

impl Span {
    pub(super) fn exclusive(&self, size: usize, subject: &str, doc: &Value, bin: usize) -> Result<()> {
        let alias = || ReadError::Unsupported(format!("shared {subject} storage"));
        let mut uses = 0usize;
        crate::accessor_uses(doc, |id, _| {
            uses += usize::from(id == self.accessor);
            Ok(())
        })?;
        if uses != 1 || items(&doc["images"]).any(|i| refers(&i["bufferView"], self.view)) {
            return Err(alias());
        }
        let declared = crate::model::layout::declared(doc,bin)?;
        for (i, v) in items(&doc["bufferViews"]).enumerate() {
            if i == self.view { continue; }
            let other = crate::model::layout::View::extent(v,i,declared)?;
            if other.start < self.bytes.end && other.end > self.bytes.start { return Err(alias()); }
        }
        for (i, a) in items(&doc["accessors"]).enumerate() {
            if a.get("sparse").is_some_and(|s| ["indices", "values"].iter().any(|k| refers(&s[*k]["bufferView"], self.view))) {
                return Err(alias());
            }
            if i == self.accessor || !refers(&a["bufferView"], self.view) { continue; }
            self.disjoint(size, subject, doc, a)?;
        }
        Ok(())
    }

    fn disjoint(&self, size: usize, subject: &str, doc: &Value, a: &Value) -> Result<()> {
        let alias = || ReadError::Unsupported(format!("shared {subject} storage"));
        // Disjoint lanes in a single interleaved record may share a view.
        let view = &doc["bufferViews"][self.view];
        if view.get("byteStride").is_none() { return Err(alias()); }
        let width = crate::model::layout::element_size(a)?;
        if !disjoint_lanes(&doc["accessors"][self.accessor], size, a, width, self.stride)? {
            return Err(alias());
        }
        Ok(())
    }
}

pub(super) fn editable(doc: &Value, mesh: Option<usize>) -> Result<()> {
    if doc.get("extensionsUsed").is_some_and(|v| v.as_array().is_none_or(|a| !a.is_empty()))
        || doc.get("extensionsRequired").is_some_and(|v| v.as_array().is_none_or(|a| !a.is_empty()))
        || items(&doc["bufferViews"]).any(|v| v.get("extensions").is_some())
        || mesh.is_some_and(|m| items(&doc["meshes"][m]["primitives"]).any(|v| v.get("extensions").is_some())) {
        return Err(ReadError::Unsupported("editing extended geometry".into()));
    }
    Ok(())
}

pub(super) fn disjoint_lanes(a: &Value, size: usize, b: &Value, width: usize, stride: usize) -> Result<bool> {
    let x = byte_field(a, "byteOffset")? % stride;
    let y = byte_field(b, "byteOffset")? % stride;
    Ok(x + size <= stride && y + width <= stride && (x + size <= y || y + width <= x))
}
