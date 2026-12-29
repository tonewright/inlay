// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::format::mode;
use crate::{Accessor, Parsed, ReadError, Result, invalid, document::{array, index}, geometry::{index_blocks, influence_blocks}};
use serde_json::Value;

/// Geometry validation with resolved accessors retained for repeated reads.
/// Borrows the model, so edits require dropping this index first.
/// Does not check materials or animations. Use [Parsed::validate_references] as needed.
pub struct CheckedGeometry<'a> {
    pub(super) document: &'a Value,
    pub(super) accessors: Vec<Accessor<'a>>,
}

/// Primitive attributes backed by the validated accessor table.
pub struct CheckedPrimitive<'a> {
    source: &'a Value,
    table: &'a [Accessor<'a>],
    /// Number of vertices.
    vertices: usize,
    /// Primitive mode, with the glTF default applied.
    mode: u32,
    /// Number of morph targets.
    targets: usize,
}

/// Skin palette metadata. Explicit inverse bind streams may contain extra matrices.
pub struct SkinInfo {
    /// Number of joints in palette order.
    pub joints: usize,
    /// Stored matrix count or None for implicit identities.
    pub matrices: Option<usize>,
}

impl Parsed<'_> {
    /// Reject any missing, zero or oversized accessor count before validation or decoding.
    /// The inclusive limit applies independently to each accessor, including implicit rows.
    pub fn check_accessor_counts(&self, maximum:usize) -> Result<()> {
        for (i,a) in array(self.document(),"accessors")?.iter().enumerate() {
            if a["count"].as_u64().is_none_or(|n| n==0 || n>maximum as u64 || n>u32::MAX as u64) {
                return Err(invalid(format!("/accessors/{i}/count"),"invalid accessor count"));
            }
        }
        Ok(())
    }
}

impl CheckedGeometry<'_> {
    /// Borrow an accessor by index without resolving its storage again.
    pub fn accessor(&self, id:usize) -> Result<&Accessor<'_>> {
        self.accessors.get(id).ok_or_else(||invalid("/accessors","missing accessor"))
    }

    /// Return all skin sizes in document order without decoding matrices.
    pub fn skins(&self) -> Result<Vec<SkinInfo>> {
        array(self.document,"skins")?.iter().map(|s| {
            let joints=array(s,"joints")?.len();
            let matrices=s.get("inverseBindMatrices").map(|v| {
                Ok::<_,ReadError>(self.accessor(index(v,self.accessors.len(),"inverseBindMatrices")?)?.count())
            }).transpose()?;
            Ok(SkinInfo {joints,matrices})
        }).collect()
    }

    /// Resolve a mesh's primitive descriptions in document order.
    pub fn primitives(&self, mesh:usize) -> Result<Vec<CheckedPrimitive<'_>>> {
        let list=array(&self.document["meshes"][mesh],"primitives")?;
        if list.is_empty() {return Err(invalid("/meshes","missing mesh or primitives"));}
        list.iter().map(|p|{
            let pos=index(&p["attributes"]["POSITION"],self.accessors.len(),"POSITION")?;
            Ok(CheckedPrimitive {source:p,table:&self.accessors,vertices:self.accessors[pos].count(),
                mode:crate::scene::primitive_mode(p)?,targets:array(p,"targets")?.len()})
        }).collect()
    }
}

impl CheckedPrimitive<'_> {
    /// Number of vertices.
    pub fn vertices(&self) -> usize { self.vertices }

    /// Primitive mode with the glTF default applied.
    pub fn mode(&self) -> u32 { self.mode }

    /// Number of morph targets.
    pub fn targets(&self) -> usize { self.targets }

    /// Number of validated JOINTS_n and WEIGHTS_n pairs, starting at set zero.
    pub fn influence_set_count(&self) -> usize {
        self.source["attributes"].as_object().into_iter().flat_map(|m| m.keys()).filter(|k| k.starts_with("JOINTS_")).count()
    }

    /// Look up a vertex attribute, including custom semantics.
    pub fn attribute(&self, name:&str) -> Option<&Accessor<'_>> {
        self.table.get(self.source["attributes"][name].as_u64()? as usize)
    }

    /// Look up a target's displacement stream by semantic.
    pub fn target(&self, target:usize, name:&str) -> Option<&Accessor<'_>> {
        self.table.get(self.source["targets"][target][name].as_u64()? as usize)
    }

    /// Borrow the explicit corner stream, if present.
    pub fn indices(&self) -> Option<&Accessor<'_>> {
        self.table.get(self.source["indices"].as_u64()? as usize)
    }

    /// Visit float XYZ rows using bounded scratch space.
    pub fn visit_positions(&self, visit:impl FnMut(usize,&[[f32;3]])->Result<()>) -> Result<usize> {
        self.attribute("POSITION").ok_or_else(||invalid("/POSITION","missing positions"))?.position_blocks(visit)
    }

    /// Visit explicit triangle indices in storage order, returning the corner count.
    pub fn visit_indices(&self, visit:impl FnMut(&[u32])->Result<()>) -> Result<usize> {
        let a=self.indices().ok_or_else(||invalid("/indices","missing indices"))?;
        if self.mode != mode::TRIANGLES as u32 || !a.count().is_multiple_of(3) {return Err(invalid("/indices","expected triangles"));}
        index_blocks(a,self.vertices,"/indices",visit)?;
        Ok(a.count())
    }

    /// Visit joint and weight blocks with palette checks. Returns an error for a missing set.
    pub fn visit_influences(&self, set:usize, palette:usize,
        visit:impl FnMut(usize,&[[u32;4]],&[[f32;4]])->Result<()>) -> Result<()> {
        let missing=||invalid("/attributes","missing joint or weight stream");
        let j=self.attribute(&format!("JOINTS_{set}")).ok_or_else(missing)?;
        let w=self.attribute(&format!("WEIGHTS_{set}")).ok_or_else(missing)?;
        influence_blocks(j,w,self.vertices,palette,"/attributes",visit)
    }
}
