// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Cross-table and typed field checks for embedded core assets.

use crate::bin::{ARRAY_BUFFER, ELEMENT_ARRAY_BUFFER};
use crate::model::format::FLOAT;
use crate::{Parsed, ReadError, Result, invalid, model::document::{array,index}};
use serde_json::Value;

fn object(v:&Value) -> Result<()> {
    if !v.is_object() || v.get("name").is_some_and(|n|!n.is_string())
        || v.get("extensions").is_some_and(|x|!x.is_object()) {
        return Err(invalid("","expected object with optional name and extensions"));
    }
    Ok(())
}

fn numeric(v:&Value, fields:&[&str]) -> Result<()> {
    for &k in fields {
        if v.get(k).is_some_and(|x| x.as_f64().is_none_or(|n|!(n as f32).is_finite())) {
            return Err(invalid(format!("/{k}"),"expected finite number"));
        }
    }
    Ok(())
}

fn link(doc:&Value,v:&Value,k:&str,table:&str) -> Result<()> {
    if let Some(id)=v.get(k) {index(id,array(doc,table)?.len(),format_args!("/{k}"))?;}
    Ok(())
}

fn texture(doc:&Value,v:&Value,key:&str) -> Result<()> {
    if let Some(t)=v.get(key) {
        object(t)?;
        index(&t["index"],array(doc,"textures")?.len(),format_args!("/{key}/index"))?;
        if t.get("texCoord").is_some_and(|x| x.as_u64().is_none_or(|n| n > u32::MAX as u64)) {
            return Err(invalid(format!("/{key}/texCoord"), "expected unsigned 32-bit index"));
        }
        numeric(t,&["scale","strength"])?;
    }
    Ok(())
}

fn factors(v:&Value,k:&str,n:usize) -> Result<()> {
    if let Some(a)=v.get(k) && a.as_array().is_none_or(|xs| xs.len()!=n ||
        xs.iter().any(|x|x.as_f64().is_none_or(|f|!(f as f32).is_finite()))) {
        return Err(invalid(format!("/{k}"),"invalid factor"));
    }
    Ok(())
}

fn resources(doc:&Value) -> Result<()> {
    // Mipmap filters are valid only for minification.
    const MIN_FILTERS: &[u64] = &[9728, 9729, 9984, 9985, 9986, 9987];
    const MAG_FILTERS: &[u64] = &[9728, 9729];
    const WRAP_MODES: &[u64] = &[33071, 33648, 10497]; // Clamp to edge, mirrored repeat, repeat.
    for s in array(doc,"samplers")? {
        for (k,allowed) in [("minFilter",MIN_FILTERS),("magFilter",MAG_FILTERS),
            ("wrapS",WRAP_MODES),("wrapT",WRAP_MODES)] {
            if s.get(k).is_some_and(|v|v.as_u64().is_none_or(|n|!allowed.contains(&n))) {
                return Err(invalid(format!("/{k}"),"unknown sampler parameter"));
            }
        }
    }
    for t in array(doc,"textures")? {
        link(doc,t,"sampler","samplers")?;
        index(&t["source"],array(doc,"images")?.len(),"/source")?;
    }
    for image in array(doc,"images")? {
        let embedded=image.get("bufferView").is_some();
        if embedded==image.get("uri").is_some() || image.get("uri").is_some_and(|v|!v.is_string())
            || image.get("mimeType").is_some_and(|v|!v.is_string()) || (embedded && image.get("mimeType").is_none()) {
            return Err(invalid("/images","invalid image source"));
        }
        link(doc,image,"bufferView","bufferViews")?;
    }
    for m in array(doc,"materials")? {
        if m.get("doubleSided").is_some_and(|d| !d.is_boolean())
            || m.get("alphaMode").is_some_and(|v|!matches!(v.as_str(),Some("OPAQUE"|"MASK"|"BLEND"))) {
            return Err(invalid("/materials","invalid material option"));
        }
        for k in ["normalTexture","occlusionTexture","emissiveTexture"] {texture(doc,m,k)?;}
        factors(m,"emissiveFactor",3)?;
        numeric(m,&["alphaCutoff"])?;
        if let Some(p)=m.get("pbrMetallicRoughness") {
            object(p)?;
            for k in ["baseColorTexture","metallicRoughnessTexture"] {texture(doc,p,k)?;}
            numeric(p,&["metallicFactor","roughnessFactor"])?;
            factors(p,"baseColorFactor",4)?;
        }
    }
    for camera in array(doc,"cameras")? {
        let (key,fields)=match camera["type"].as_str() {
            Some("perspective")=>("perspective",&["yfov","znear"][..]),
            Some("orthographic")=>("orthographic",&["xmag","ymag","zfar","znear"][..]),
            _=>return Err(invalid("/cameras","unknown type"))
        };
        let v=&camera[key];
        object(v)?;
        if fields.iter().any(|&k|v.get(k).is_none()) {return Err(invalid("/cameras","missing projection field"));}
        numeric(v,&["xmag","ymag","yfov","aspectRatio","znear","zfar"])?;
    }
    Ok(())
}

impl Parsed<'_> {
    /// Check embedded storage, core table references and supported field types.
    /// Use for import before selective geometry reads. Add [Self::validate] for all
    /// vertex values, palettes and topology. Required extensions are refused.
    /// This does not resolve URIs or certify the entire glTF schema.
    pub fn validate_document(&self) -> Result<()> {
        self.validate_storage()?;
        self.validate_references()
    }

    /// Check metadata references and supported core field types after [Self::validate]
    /// or [Self::validate_storage]. Does not re-decode mesh attributes or validate extensions.
    pub fn validate_references(&self) -> Result<()> {
        let d=self.document();
        object(d)?;
        object(&d["asset"])?;
        for k in ["version","minVersion","copyright","generator"] {
            if d["asset"].get(k).is_some_and(|v|!v.is_string()) {return Err(invalid("/asset","expected string"));}
        }
        if !array(d,"extensionsRequired")?.is_empty() || array(d,"extensionsUsed")?.iter().any(|v| !v.is_string()) {
            return Err(ReadError::Unsupported("required or invalid extensions".into()));
        }
        for k in ["buffers","bufferViews","accessors","meshes","nodes","skins","scenes","images",
            "materials","textures","samplers","cameras","animations"] {
            for item in array(d,k)? {object(item)?;}
        }
        for v in array(d,"bufferViews")? {
            if v.get("target").is_some_and(|n|n != ARRAY_BUFFER && n != ELEMENT_ARRAY_BUFFER) {
                return Err(invalid("/bufferViews/target","unknown target"));
            }
        }
        let nodes=self.nodes()?;
        for n in array(d,"nodes")? {link(d,n,"camera","cameras")?;}
        link(d,d,"scene","scenes")?;
        for s in array(d,"scenes")? {
            for node in array(s,"nodes")? { index(node,nodes.len(),"/scenes/nodes")?; }
        }
        for (i,s) in array(d,"skins")?.iter().enumerate() {
            self.skin_joints(i)?;
            link(d,s,"skeleton","nodes")?;
            link(d,s,"inverseBindMatrices","accessors")?;
        }
        let accessors=array(d,"accessors")?;
        for (i,m) in array(d,"meshes")?.iter().enumerate() {
            self.mesh_weights(i)?;
            let primitives=array(m,"primitives")?;
            if primitives.is_empty() {return Err(invalid("/meshes","no primitives"));}
            for p in primitives {
                object(p)?;
                link(d,p,"indices","accessors")?;
                link(d,p,"material","materials")?;
                crate::read::scene::primitive_mode(p)?;
                let pos=index(&p["attributes"]["POSITION"],accessors.len(),"/attributes/POSITION")?;
                if accessors[pos]["type"] != "VEC3" || accessors[pos]["componentType"] != FLOAT {
                    return Err(invalid("/accessors", "expected float32 VEC3 positions"));
                }
                for k in ["min","max"] { factors(&accessors[pos],k,3)?; }
                if accessors[pos].get("min").is_none() || accessors[pos].get("max").is_none() {
                    return Err(invalid("/accessors","missing POSITION bounds"));
                }
                for name in p["attributes"].as_object().ok_or_else(||invalid("/attributes","expected object"))?.keys() {
                    if !(matches!(name.as_str(),"POSITION"|"NORMAL"|"TANGENT") || name.starts_with('_')
                        || ["TEXCOORD_","COLOR_","JOINTS_","WEIGHTS_"].iter().any(|prefix|
                        name.strip_prefix(prefix).is_some_and(|s|s.parse::<u32>().is_ok()))) {
                        return Err(invalid("/attributes","invalid semantic"));
                    }
                }
                for target in array(p,"targets")? {
                    object(target)?;
                    for id in target.as_object().unwrap().values() {index(id,accessors.len(),"/targets")?;}
                }
            }
        }
        let mut checks = crate::read::animation::AnimationChecks::new(self.limits().validation_elements);
        for i in 0..array(d,"animations")?.len() { self.checked_channels(i, &mut checks)?; }
        resources(d)
    }
}
