// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Decode selected rows into caller-owned storage.

use super::{Accessor, FLOAT};
use crate::{Result, budget, invalid};

#[derive(PartialEq)]
enum Plan { Contiguous(usize), Dense, Expand, Sorted, Random }

impl Accessor<'_> {
    fn plan(&self, indices:&[u32], width:usize, consecutive:Option<usize>) -> Result<Plan> {
        if let Some(first) = consecutive { return Ok(Plan::Contiguous(first)); }
        let Some(sparse) = &self.sparse else { return Ok(Plan::Dense) };
        if indices.is_empty() || width == 0 { return Ok(Plan::Dense); }
        if self.unordered_sparse {
            budget(self.count,width,self.limit)?;
            return Ok(Plan::Expand);
        }
        // Avoid walking a large overlay for a handful of distant selections.
        let searches = sparse.count.max(1).ilog2() as usize + 1;
        if indices.len() >= sparse.count.div_ceil(searches) && indices.is_sorted() {
            return Ok(Plan::Sorted);
        }
        // Prefer one dense pass when independent searches would probe more rows.
        if indices.len() >= self.count.div_ceil(searches) && budget(self.count,width,self.limit).is_ok() {
            return Ok(Plan::Expand);
        }
        Ok(Plan::Random)
    }

    fn check_selection(&self, indices:&[u32], length:usize) -> Result<Option<usize>> {
        let bad = || invalid("/indices","invalid gather length or vertex index");
        if indices.len()!=length { return Err(bad()); }
        let Some(&first) = indices.first() else { return Ok(None) };
        let start = first as usize;
        if let Some(end) = start.checked_add(length)
            && end <= self.count && indices.last().copied() == Some((end-1) as u32)
            && indices.iter().enumerate().all(|(i,&id)| id as usize == start+i) {
            return Ok(Some(start));
        }
        if indices.iter().max().is_some_and(|&i| i as usize >= self.count) { return Err(bad()); }
        Ok(None)
    }

    fn gather<const W:usize,T:Copy+Default>(&self, indices:&[u32], out:&mut [[T;W]], plan:Plan,
        expand:impl FnOnce(&mut [[T;W]])->Result<()>, decode:impl Fn(&[u8],&mut [T;W])) -> Result<()> {
        if indices.is_empty() || W==0 { return Ok(()); }
        if plan == Plan::Expand {
            let mut rows = vec![[T::default();W]; self.count];
            if self.has_base() {
                expand(&mut rows)?;
            } else {
                self.each_sparse(0..self.count, |i,raw| decode(raw,&mut rows[i]));
            }
            for (dst,&id) in out.iter_mut().zip(indices) { *dst = rows[id as usize]; }
            return Ok(());
        }
        if !self.has_base() || self.width < W { out.fill([T::default();W]); }
        if self.has_base() {
            for (dst,&id) in out.iter_mut().zip(indices) {
                decode(&self.bytes[id as usize*self.stride..], dst);
            }
        }
        if plan == Plan::Sorted {
            let first = indices[0] as usize;
            let mut next = 0;
            self.each_sparse(first..indices[indices.len()-1] as usize+1, |offset,raw| {
                let id = (first+offset) as u32;
                while next < indices.len() && indices[next] < id { next += 1; }
                while next < indices.len() && indices[next] == id {
                    decode(raw,&mut out[next]);
                    next += 1;
                }
            });
        } else if plan == Plan::Random {
            for (dst,&id) in out.iter_mut().zip(indices) {
                let at = id as usize;
                self.each_sparse(at..at+1, |_, raw| decode(raw, dst));
            }
        }
        Ok(())
    }

    fn selected_floats<const W:usize>(&self, indices:&[u32], out:&mut [[f32;W]], plan:Plan) -> Result<()> {
        if let Plan::Contiguous(i) = plan { return self.floats(i..i+indices.len(),out); }
        if self.component == FLOAT && self.width == W {
            self.gather(indices,out,plan,|rows| self.floats(0..self.count,rows),
                |raw,row| bytemuck::bytes_of_mut(row).copy_from_slice(&raw[..W*4]))
        } else {
            self.gather(indices,out,plan,|rows| self.floats(0..self.count,rows),
                |raw,row| self.decode_floats(raw,row))
        }
    }

    fn selected_integers<const W:usize>(&self, indices:&[u32], out:&mut [[u32;W]], plan:Plan) -> Result<()> {
        if let Plan::Contiguous(i) = plan { return self.integers(i..i+indices.len(),out); }
        self.gather(indices,out,plan,|rows| self.integers(0..self.count,rows),|raw,row| {
            for (c,v) in row.iter_mut().enumerate().take(self.width) {
                *v = Self::integer_at(raw,self.component,c);
            }
        })
    }

    /// Gather rows in index order, including repeated corners. Uses the same normalization,
    /// padding, truncation and sparse overrides as [Self::floats]. Invalid indices or a
    /// length mismatch leave the output unchanged. Dense input needs no scratch.
    /// Random sparse gathers can use a bounded dense array. Noncontiguous unordered sparse input
    /// requires this array even for partial gathers.
    ///
    /// ```
    /// # fn read(uv: &inlay::Accessor<'_>) -> Result<(),inlay::ReadError> {
    /// let mut corners = [[0.;2];3];
    /// uv.gather_floats(&[2,0,1], &mut corners)?;
    /// # Ok(()) }
    /// ```
    pub fn gather_floats<const W:usize>(&self, indices:&[u32], out:&mut [[f32;W]]) -> Result<()> {
        let consecutive = self.check_selection(indices,out.len())?;
        self.selected_floats(indices,out,self.plan(indices,size_of::<[f32;W]>(),consecutive)?)
    }

    /// Gather unsigned components without normalization in the requested order.
    /// Uses the padding and truncation rules of [Self::integers] and the scratch
    /// limits of [Self::gather_floats]. On error the destination is unchanged.
    pub fn gather_integers<const W:usize>(&self, indices:&[u32], out:&mut [[u32;W]]) -> Result<()> {
        if !self.integral() { return Err(invalid("/accessors","expected unsigned integer components")); }
        let consecutive = self.check_selection(indices,out.len())?;
        self.selected_integers(indices,out,self.plan(indices,size_of::<[u32;W]>(),consecutive)?)
    }

    /// Gather matching JOINTS and WEIGHTS rows, including repeated vertices.
    /// Check both outputs, indices and scratch budgets before writing either slice.
    /// Palette bounds and unused lanes remain caller decisions, as in [Self::influence_rows].
    ///
    /// ```
    /// # fn read(j: &inlay::Accessor<'_>, w: &inlay::Accessor<'_>) -> Result<(),inlay::ReadError> {
    /// let mut ids = [[0;4];2];
    /// let mut weights = [[0.;4];2];
    /// j.gather_influences(w,&[3,1],&mut ids,&mut weights)?;
    /// # Ok(()) }
    /// ```
    pub fn gather_influences(&self, weights:&Accessor<'_>, indices:&[u32],
        ids:&mut [[u32;4]], values:&mut [[f32;4]]) -> Result<()> {
        self.check_influence_layout(weights)?;
        let consecutive = self.check_selection(indices,ids.len())?;
        if values.len()!=ids.len() { return Err(invalid("/indices","wrong weight output length")); }
        let joints = self.plan(indices,size_of::<[u32;4]>(),consecutive)?;
        let floats = weights.plan(indices,size_of::<[f32;4]>(),consecutive)?;
        self.selected_integers(indices,ids,joints)?;
        weights.selected_floats(indices,values,floats)
    }
}
