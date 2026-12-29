// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Check embedded storage, geometry and scene references.

use crate::model::format::{UNSIGNED_BYTE, UNSIGNED_SHORT, FLOAT, JOINT_CAPACITY, mode};
use std::collections::BTreeSet;
use serde_json::Value;
use crate::{Accessor, Parsed, Result, invalid};
use crate::model::document::{array, byte_field, index, number};
use crate::model::Clip;

mod checked;
mod references;

pub use checked::{CheckedGeometry, CheckedPrimitive, SkinInfo};

fn field<'a>(v: &Value, a: &'a [Accessor<'a>], path: &str) -> Result<&'a Accessor<'a>> {
    Ok(&a[index(v, a.len(), path)?])
}

fn bounds(a: &Value, width: usize, path: &str) -> Result<()> {
    for k in ["min", "max"] {
        if let Some(v) = a.get(k) && !v.as_array().is_some_and(|v| v.len() == width &&
            v.iter().all(|n| n.as_f64().is_some_and(|f|(f as f32).is_finite()))) {
            return Err(invalid(format!("{path}/{k}"), "invalid bounds"));
        }
    }
    if (0..width).any(|i| matches!((a["min"][i].as_f64(), a["max"][i].as_f64()), (Some(lo), Some(hi)) if lo>hi)) {
        return Err(invalid(path, "minimum exceeds maximum"));
    }
    Ok(())
}

fn hierarchy(model: &Parsed<'_>, accessors: &[Accessor<'_>]) -> Result<Vec<Option<usize>>> {
    let d = model.document();
    let nodes = array(d, "nodes")?;
    let skins = array(d, "skins")?;
    let mut palettes = vec![None; array(d, "meshes")?.len()];
    let parent = crate::node_parents(nodes)?;
    for (i, s) in skins.iter().enumerate() {
        let path = format!("/skins/{i}/joints");
        let mut seen = BTreeSet::new();
        let joints = array(s, "joints")?;
        if joints.is_empty() { return Err(invalid(path, "empty skin")); }
        for j in joints {
            if !seen.insert(index(j, nodes.len(), &path)?) { return Err(invalid(path, "duplicate joint")); }
        }
        if let Some(root) = s.get("skeleton") { index(root, nodes.len(), format_args!("/skins/{i}/skeleton"))?; }
        if let Some(id) = s.get("inverseBindMatrices") {
            let a = field(id, accessors, &format!("/skins/{i}/inverseBindMatrices"))?;
            crate::read::geometry::check_bind(a, joints.len(), i)?;
        }
    }
    for (i, n) in nodes.iter().enumerate() {
        let path = format!("/nodes/{i}");
        if !n.is_object() { return Err(invalid(path, "expected node object")); }
        crate::read::scene::transform(n, &path)?;
        let mesh = n.get("mesh").map(|v| index(v, palettes.len(), format_args!("{path}/mesh"))).transpose()?;
        if let Some(s) = n.get("skin") {
            let skin = index(s, skins.len(), format_args!("{path}/skin"))?;
            let mesh = mesh.ok_or_else(|| invalid(&path, "skin without mesh"))?;
            let len = array(&skins[skin], "joints")?.len();
            palettes[mesh] = Some(palettes[mesh].map_or(len, |old: usize|old.min(len)));
        }
        if let Some(weights) = n.get("weights") {
            let mesh = mesh.ok_or_else(|| invalid(&path, "weights without mesh"))?;
            let count = array(&d["meshes"][mesh]["primitives"][0], "targets")?.len();
            check_defaults(weights, count, &path)?;
        }
    }
    let scenes = array(d, "scenes")?;
    if let Some(s) = d.get("scene") { index(s, scenes.len(), "/scene")?; }
    for s in scenes {
        for root in array(s, "nodes")? {
            let i = index(root, nodes.len(), "/scenes/nodes")?;
            if parent[i].is_some() { return Err(invalid("/scenes/nodes", "expected a root node")); }
        }
    }
    Ok(palettes)
}

fn check_defaults(weights: &Value, count: usize, path: &str) -> Result<()> {
    if !weights.as_array().is_some_and(|v| v.len() == count &&
        v.iter().all(|w| w.as_f64().is_some_and(|f|(f as f32).is_finite()))) {
        return Err(invalid(format!("{path}/weights"), "invalid morph weights"));
    }
    Ok(())
}

fn primitive(model: &Parsed<'_>, mesh: usize, prim: usize, palette: Option<usize>, accessors: &[Accessor<'_>]) -> Result<()> {
    let p = &model.document()["meshes"][mesh]["primitives"][prim];
    let path = format!("/meshes/{mesh}/primitives/{prim}");
    let attrs = p["attributes"].as_object().ok_or_else(|| invalid(&path, "missing attributes"))?;
    let pos_index = index(&p["attributes"]["POSITION"], accessors.len(), &path)
        .map_err(|_| invalid(format!("{path}/attributes/POSITION"), "invalid mesh attribute index"))?;
    let pos = &accessors[pos_index];
    let position = &model.document()["accessors"][pos_index];
    if position.get("min").is_none() || position.get("max").is_none() {
        return Err(invalid(format!("/accessors/{pos_index}"), "POSITION needs min and max"));
    }
    if let Some(material) = p.get("material") {
        index(material, array(model.document(), "materials")?.len(), format_args!("{path}/material"))?;
    }
    if pos.component_type() != FLOAT || pos.width() != 3 { return Err(invalid(path, "invalid POSITION format")); }
    let n = pos.count();
    let mut sets = crate::model::document::InfluenceSets::default();
    for (name, v) in attrs {
        let at = format!("{path}/attributes/{}",crate::model::document::pointer_token(name));
        let id = index(v, accessors.len(), &at)?;
        let a = &accessors[id];
        let record = &model.document()["accessors"][id];
        if a.has_base() && (!byte_field(record, "byteOffset")?.is_multiple_of(4) || !a.stride().is_multiple_of(4)) {
            return Err(invalid(at, "vertex data must be four-byte aligned"));
        }
        let float = a.component_type() == FLOAT;
        let normalized = matches!(a.component_type(), UNSIGNED_BYTE | UNSIGNED_SHORT) && a.normalized();
        let good = match name.as_str() {
            "NORMAL" => float && a.width() == 3,
            "TANGENT" => float && a.width() == 4,
            _ if name.starts_with("TEXCOORD_") => (float || normalized) && a.width() == 2,
            _ if name.starts_with("COLOR_") => (float || normalized) && matches!(a.width(), 3|4),
            _ => name == "POSITION" || name.starts_with('_') || sets.observe(name).map_err(|reason| invalid(&at,reason))?,
        };
        if !good || a.count() != n { return Err(invalid(at, "invalid attribute format or count")); }
    }
    let pairs = sets.count().map_err(|reason| invalid(format!("{path}/attributes"),reason))?;
    if palette.is_some() && pairs == 0 { return Err(invalid(path, "missing paired skin attributes")); }
    for set in 0..pairs {
        let j = field(&p["attributes"][format!("JOINTS_{set}")], accessors, &path)?;
        let w = field(&p["attributes"][format!("WEIGHTS_{set}")], accessors, &path)?;
        crate::read::geometry::influences(j, w, n, palette.unwrap_or(JOINT_CAPACITY), &path, None)?;
    }
    let corners = if let Some(id) = p.get("indices") {
        let a = field(id, accessors, &format!("{path}/indices"))?;
        if a.has_base() && a.stride() != crate::model::layout::size_of(a.component_type())? {
            return Err(invalid(format!("{path}/indices"), "expected packed indices"));
        }
        crate::read::geometry::indices(a, n, &format!("{path}/indices"), None)?;
        a.count()
    } else { n };
    if !match p.get("mode").map_or(Some(mode::TRIANGLES), Value::as_u64) {
        Some(mode::POINTS) => true,
        Some(mode::LINES) => corners.is_multiple_of(2),
        Some(mode::LINE_LOOP | mode::LINE_STRIP) => corners >= 2,
        Some(mode::TRIANGLES) => corners.is_multiple_of(3),
        Some(mode::TRIANGLE_STRIP | mode::TRIANGLE_FAN) => corners >= 3,
        _ => false,
    } { return Err(invalid(path, "invalid primitive mode or index count")); }
    for (i, target) in array(p, "targets")?.iter().enumerate() {
        let path = format!("{path}/targets/{i}");
        let fields = target.as_object().filter(|v| !v.is_empty()).ok_or_else(|| invalid(&path, "empty morph target"))?;
        for (semantic, id) in fields {
            let a = field(id, accessors, &format!("{path}/{}",crate::model::document::pointer_token(semantic)))?;
            if !matches!(semantic.as_str(), "POSITION"|"NORMAL"|"TANGENT") || !attrs.contains_key(semantic)
                || a.width() != 3 || a.count() != n || a.component_type() != FLOAT {
                return Err(invalid(&path, "invalid morph data"));
            }
        }
    }
    Ok(())
}

impl<'a> Parsed<'a> {
    /// Parse and validate embedded geometry, including unused views and accessors.
    /// See [Self::validate] for the scope of validation.
    pub fn validated(bytes: &'a [u8]) -> Result<Self> {
        let model = Self::of(bytes)?;
        model.validate()?;
        Ok(model)
    }

    /// Check supported core geometry, finite attributes, references, topology, palettes and morph counts.
    /// Checks the shape and order of bounds. Verify exact extrema and weight sums separately.
    /// This does not certify materials, animation semantics, extensions or authoring policy.
    pub fn validate(&self) -> Result<()> {
        self.checked_geometry().map(drop)
    }

    /// Run [Self::validate] and retain the resolved table. Storage is proportional to accessor count.
    /// Repeated primitive reads reuse the table without copying the BIN.
    pub fn checked_geometry(&self) -> Result<crate::CheckedGeometry<'_>> {
        self.limits().validation(self.document(), true)?;
        let accessors = self.storage()?;
        let doc = self.document();
        let palettes = hierarchy(self, &accessors)?;
        self.validate_meshes(doc, &palettes, &accessors)?;
        animation_links(doc, accessors.len())?;
        Ok(crate::CheckedGeometry {document:doc,accessors})
    }

    /// Check the embedded buffer, every view and accessor, including sparse indices and
    /// mesh attribute references. Suitable before passing the document to a separate schema reader.
    pub fn validate_storage(&self) -> Result<()> {
        self.limits().validation(self.document(), false)?;
        self.storage().map(drop)
    }

    fn storage(&self) -> Result<Vec<Accessor<'_>>> {
        let doc = self.document();
        if doc["asset"]["version"] != "2.0" { return Err(invalid("/asset/version", "expected glTF 2.0")); }
        let buffers = array(doc, "buffers")?;
        let size = self.bin().len();
        let declared = if size != 0 || !buffers.is_empty() {
            if buffers.len() != 1 || buffers[0].get("uri").is_some() { return Err(invalid("/buffers", "expected one embedded buffer")); }
            let n = number(&buffers[0]["byteLength"], "buffer length")
                .map_err(|_| invalid("/buffers/0/byteLength", "missing buffer length"))?;
            if n == 0 || !crate::glb::matches_bin_length(n as u64, size) { return Err(invalid("/buffers/0/byteLength", "invalid BIN length")); }
            n
        } else { 0 };
        let views = array(doc, "bufferViews")?;
        for (i, view) in views.iter().enumerate() {
            if view["buffer"] != 0 || view["byteLength"] == 0 || buffers.is_empty() {
                return Err(invalid(format!("/bufferViews/{i}"), "invalid buffer or view length"));
            }
            crate::accessor::whole_view(view, self.bin(), i, declared)
                .map_err(|e| e.at(format!("/bufferViews/{i}")))?;
        }
        for image in array(doc, "images")? {
            if let Some(id) = image.get("bufferView") { index(id, views.len(), "/images/bufferView")?; }
        }
        let records = array(doc,"accessors")?;
        let mut accessors = Vec::new();
        accessors.try_reserve_exact(records.len()).map_err(|_| invalid("/accessors","cannot allocate accessor table"))?;
        for (i, a) in records.iter().enumerate() {
            let path = format!("/accessors/{i}");
            crate::model::layout::validate_layout(doc, a, &path).map_err(|e| e.at(&path))?;
            let acc = self.accessor(i).map_err(|e| e.at(&path))?;
            bounds(a, acc.width(), &path)?;
            acc.check_finite().map_err(|e| e.at(&path))?;
            accessors.push(acc);
        }
        for (i, m) in array(doc, "meshes")?.iter().enumerate() {
            for (j, p) in array(m, "primitives")?.iter().enumerate() {
                let attrs = p["attributes"].as_object().ok_or_else(|| invalid("/meshes", "missing attributes"))?;
                for (semantic, id) in attrs {
                    if id.as_u64().is_none_or(|n| n >= accessors.len() as u64) {
                        return Err(invalid(format!("/meshes/{i}/primitives/{j}/attributes/{}",crate::model::document::pointer_token(semantic)), "invalid mesh attribute index"));
                    }
                }
            }
        }
        Ok(accessors)
    }

    fn validate_meshes(&self, doc: &Value, palettes: &[Option<usize>], accessors: &[Accessor<'_>]) -> Result<()> {
        for (i, m) in array(doc, "meshes")?.iter().enumerate() {
            let primitives = array(m, "primitives")?;
            let path = format!("/meshes/{i}");
            if primitives.is_empty() { return Err(invalid(path, "missing primitive")); }
            let count = array(&primitives[0], "targets")?.len();
            for (j, p) in primitives.iter().enumerate() {
                if array(p, "targets")?.len() != count { return Err(invalid(path, "inconsistent morph count")); }
                primitive(self, i, j, palettes[i], accessors)?;
            }
            if let Some(w) = m.get("weights") { check_defaults(w, count, &path)?; }
            self.target_names(i)?;
        }
        Ok(())
    }
}

fn animation_links(doc: &Value, accessors: usize) -> Result<()> {
    for (id, value) in array(doc, "animations")?.iter().enumerate() {
        let clip = Clip::new(id, value);
        let samplers = clip.samplers()?;
        for (i, sampler) in samplers.iter().enumerate() {
            clip.streams(i, sampler, accessors)?;
        }
        for (i, channel) in clip.channels()?.iter().enumerate() {
            clip.sampler(i, channel, samplers.len())?;
            let target = &channel["target"];
            if target.get("node").is_some() {
                clip.node(i, target, array(doc, "nodes")?.len())?;
            }
        }
    }
    Ok(())
}
