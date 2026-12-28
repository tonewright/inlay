// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::geometry::{XYZ_BLOCK_ROWS, PAIR_BLOCK_ROWS};
use crate::format::{FLOAT, F32_VEC3_BYTES};
use crate::{Accessor, ReadError, invalid};
use std::ops::Range;

type Result<T> = std::result::Result<T,ReadError>;

impl Accessor<'_> {
    /// Visit each nonzero float VEC3, including sparse overrides of a dense base.
    /// Pure sparse rows retain storage order, including legacy unordered input.
    /// Mixed and dense rows use vertex order. Scratch space is constant
    /// except for legacy unordered overrides on a dense base, which need
    /// a single full-size decode within the accessor's allocation budget.
    /// Explicit zeros and signed zeros are skipped. Discard partial results on error.
    ///
    /// ```
    /// # use inlay::{Accessor, ReadError};
    /// fn changed(rows: &Accessor<'_>) -> Result<usize, ReadError> {
    ///     let mut n = 0;
    ///     rows.visit_moved(|_, _| { n += 1; Ok(()) })?;
    ///     Ok(n)
    /// }
    /// ```
    pub fn visit_moved(&self, mut visit: impl FnMut(u32,[f32;3])->Result<()>) -> Result<()> {
        if self.component_type()!=FLOAT || self.width()!=3 {
            return Err(invalid("/accessors","expected float VEC3 deltas"));
        }
        let mut emit = |id, row:[f32;3]| {
            if !row.iter().all(|v|v.is_finite()) { return Err(invalid("/accessors","nonfinite delta")); }
            if row != [0.;3] { visit(id,row)?; }
            Ok(())
        };
        if !self.has_base() { return self.sparse_xyz(emit); }
        if self.unordered_sparse {
            crate::budget(self.count(),F32_VEC3_BYTES,self.limit)?;
            let mut rows=vec![[0.;3];self.count()];
            self.floats(0..self.count(),&mut rows)?;
            for (i,row) in rows.into_iter().enumerate() {emit(i as u32,row)?;}
            return Ok(());
        }
        let mut block = [[0.;3]; XYZ_BLOCK_ROWS];
        for start in (0..self.count()).step_by(block.len()) {
            let end = start.saturating_add(block.len()).min(self.count());
            let rows = &mut block[..end-start];
            self.floats(start..end,rows)?;
            for (i,&row) in rows.iter().enumerate() { emit((start+i) as u32,row)?; }
        }
        Ok(())
    }

    /// Decode two matching attributes in blocks of up to 256 rows. Each block
    /// starts at the given vertex. Both widths must match exactly and be 1..=16.
    /// Normalized integers are scaled. Discard partial results on a nonfinite value or callback error.
    pub fn visit_pairs<const A:usize,const B:usize>(&self, other:&Accessor<'_>,
        mut visit:impl FnMut(usize,&[[f32;A]],&[[f32;B]])->Result<()>) -> Result<()> {
        if self.count()!=other.count() || self.width()!=A || other.width()!=B ||
            !(1..=16).contains(&A) || !(1..=16).contains(&B) {
            return Err(invalid("/attributes","mismatched vertex counts or widths"));
        }
        let mut left = [[0.;A]; PAIR_BLOCK_ROWS];
        let mut right = [[0.;B]; PAIR_BLOCK_ROWS];
        for start in (0..self.count()).step_by(left.len()) {
            let end = start.saturating_add(left.len()).min(self.count());
            let (a,b) = (&mut left[..end-start],&mut right[..end-start]);
            self.floats(start..end,a)?;
            other.floats(start..end,b)?;
            if !a.as_flattened().iter().chain(b.as_flattened()).all(|v|v.is_finite()) {
                return Err(invalid("/attributes","nonfinite row"));
            }
            visit(start,a,b)?;
        }
        Ok(())
    }

    /// Check that the joint and weight streams are a matched glTF VEC4 pair.
    /// No data is read. Palette and value checks are separate.
    pub fn check_influence_layout(&self, weights:&Accessor<'_>) -> Result<()> {
        if !crate::geometry::check_joints(self,weights,self.count()) {
            return Err(invalid("/attributes","invalid joint and weight layout"));
        }
        Ok(())
    }

    /// Decode paired joint indices and weights into caller-owned slices.
    /// Checks layout and range before writing. Palette selection, unused lanes
    /// and weight repair belong to the caller. For strict checks see [crate::Parsed::visit_influences].
    pub fn influence_rows(&self, weights:&Accessor<'_>, range:Range<usize>,
        ids:&mut [[u32;4]], values:&mut [[f32;4]]) -> Result<()> {
        self.check_influence_layout(weights)?;
        if range.start>range.end ||
            range.end>self.count() || ids.len()!=range.len() || values.len()!=range.len() {
            return Err(invalid("/attributes","invalid joint and weight rows"));
        }
        self.integers(range.clone(),ids)?;
        weights.floats(range,values)
    }
}
