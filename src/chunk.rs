// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Borrow contiguous or segmented BIN data.
//!
//! [Chunk::at] borrows a range within one piece. [Chunk::runs] iterates over all
//! pieces and padding. [Chunk::whole] copies segmented data into a single buffer.

use std::borrow::Cow;
use std::ops::Range;

/// A borrowed or owned run of little-endian binary data.
pub enum Piece<'a> {
    /// Native words with four-byte alignment.
    Words(Cow<'a, [u32]>),
    /// Raw bytes with implicit trailing padding.
    Bytes(Cow<'a, [u8]>),
}

const PAD: [u8; 3] = [0; 3];

impl Piece<'_> {
    pub(crate) fn bytes(&self) -> &[u8] {
        match self {
            Piece::Words(words) => bytemuck::cast_slice(words),
            Piece::Bytes(bytes) => bytes,
        }
    }

    pub(crate) fn length(&self) -> usize {
        self.bytes().len().next_multiple_of(4)
    }

    pub(crate) fn padded(&self) -> [&[u8]; 2] {
        let bytes = self.bytes();
        [bytes, &PAD[..self.length() - bytes.len()]]
    }

    pub(crate) fn lent(&self) -> Piece<'_> {
        match self {
            Piece::Words(words) => Piece::Words(Cow::Borrowed(words)),
            Piece::Bytes(bytes) => Piece::Bytes(Cow::Borrowed(bytes)),
        }
    }
}

pub(crate) enum Held<'a> {
    Whole(Cow<'a, [u8]>),
    Pieces { starts: Vec<usize>, pieces: Vec<Piece<'a>>, length: usize },
}

impl<'a> Held<'a> {
    pub(crate) fn pieces(pieces: Vec<Piece<'a>>) -> Held<'a> {
        let mut length = 0;
        let started = |piece: &Piece| {
            let start = length;
            length += piece.length();
            start
        };
        let starts = pieces.iter().map(started).collect();
        Held::Pieces { starts, pieces, length }
    }

    pub(crate) fn chunk(&self) -> Chunk<'_> {
        Chunk(match self {
            Held::Whole(bytes) => Of::Whole(bytes),
            Held::Pieces { starts, pieces, length } => Of::Pieces { starts, pieces, length: *length },
        })
    }

    pub(crate) fn append(&mut self, tail: Vec<Piece<'a>>) {
        if let Held::Whole(bytes) = self {
            let first = Piece::Bytes(std::mem::take(bytes));
            *self = Self::pieces(vec![first]);
        }
        if let Held::Pieces { starts, pieces, length } = self {
            for piece in tail {
                starts.push(*length);
                *length += piece.length();
                pieces.push(piece);
            }
        }
    }

    pub(crate) fn to_mut(&mut self) -> &mut Vec<u8> {
        if let Held::Pieces { .. } = self {
            *self = Held::Whole(Cow::Owned(self.chunk().whole().into_owned()));
        }
        match self {
            Held::Whole(bytes) => bytes.to_mut(),
            Held::Pieces { .. } => unreachable!("joined above"),
        }
    }
}

/// A borrowed binary chunk. Each buffer view must fit within one piece.
#[derive(Clone, Copy)]
pub struct Chunk<'a>(Of<'a>);

#[derive(Clone, Copy)]
enum Of<'a> {
    Whole(&'a [u8]),
    Pieces { starts: &'a [usize], pieces: &'a [Piece<'a>], length: usize },
}

impl<'a, B: AsRef<[u8]> + ?Sized> From<&'a B> for Chunk<'a> {
    fn from(bytes: &'a B) -> Self {
        Chunk(Of::Whole(bytes.as_ref()))
    }
}

impl<'a> Chunk<'a> {
    /// Length in bytes, including padding.
    pub fn len(self) -> usize {
        match self.0 {
            Of::Whole(bytes) => bytes.len(),
            Of::Pieces { length, .. } => length,
        }
    }

    /// Whether the binary chunk has zero length.
    pub fn is_empty(self) -> bool {
        self.len() == 0
    }

    /// Borrow a byte range. Returns `None` for reversed ranges, out-of-bounds reads,
    /// or data that spans pieces or requires implicit padding.
    pub fn at(self, range: Range<usize>) -> Option<&'a [u8]> {
        match self.0 {
            Of::Whole(bytes) => bytes.get(range),
            Of::Pieces { length, .. } if range.start == range.end => (range.end <= length).then_some(&[][..]),
            Of::Pieces { starts, pieces, .. } => {
                if range.start > range.end { return None; }
                let k = starts.partition_point(|&start| start <= range.start).checked_sub(1)?;
                pieces[k].bytes().get(range.start - starts[k]..range.end - starts[k])
            }
        }
    }

    /// Iterate over byte slices in file order, including padding.
    pub fn runs(self) -> impl Iterator<Item = &'a [u8]> {
        let (whole, pieces) = match self.0 {
            Of::Whole(bytes) => (Some(bytes), &[][..]),
            Of::Pieces { pieces, .. } => (None, pieces),
        };
        whole.into_iter().chain(pieces.iter().flat_map(Piece::padded))
    }

    /// Borrow contiguous data or copy segmented data into one vector.
    pub fn whole(self) -> Cow<'a, [u8]> {
        match self.0 {
            Of::Whole(bytes) => Cow::Borrowed(bytes),
            Of::Pieces { length, .. } => {
                let mut out = Vec::with_capacity(length);
                self.runs().for_each(|run| out.extend_from_slice(run));
                Cow::Owned(out)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use super::{Held, Piece};

    #[test]
    fn a_chunk_in_pieces_gives_each_range_a_whole_one_does_but_across_two_and_joins_once_written() {
        let words = |w: &[u32]| Piece::Words(Cow::Owned(w.to_vec()));
        let mut held = Held::pieces(vec![words(&[]), words(&[1, 2]), Piece::Bytes(Cow::Owned(vec![7, 8, 9, 10, 11])), words(&[3])]);
        let whole = [1, 0, 0, 0, 2, 0, 0, 0, 7, 8, 9, 10, 11, 0, 0, 0, 3, 0, 0, 0];
        let chunk = held.chunk();
        assert_eq!((chunk.len(), &chunk.whole()[..]), (20, &whole[..]));
        for range in [0..8, 4..8, 8..13, 9..11, 16..20, 20..20] {
            assert_eq!(chunk.at(range.clone()), Some(&whole[range]));
        }
        assert_eq!([4..12, 16..24, 21..21].map(|range| chunk.at(range)), [None; 3]);
        for start in 1..=whole.len()+1 {
            assert_eq!(chunk.at(start..start-1), None);
        }
        held.to_mut()[6] = 5;
        assert_eq!(held.chunk().at(4..12), Some(&[2, 0, 5, 0, 7, 8, 9, 10][..]));
    }
}
