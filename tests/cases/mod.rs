// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reproducible, bounded layout and mutation tests. Increase INLAY_CASES for extended runs.

use inlay::{Bin, Parsed, bin::ARRAY_BUFFER, Component, Dimensions, bounds};
use serde_json::json;
use std::borrow::Cow;

pub fn cases() -> usize {
    std::env::var("INLAY_CASES").map_or(128, |v| v.parse::<usize>().unwrap().min(100_000))
}

pub fn generated(compare: impl Fn(usize, &[u8], &[[f32;3]], &[u8], &[[f32;3]])) {
    for seed in 0..cases() {
        let n = 3 * (1 + (seed * 17) % 31);
        let width = 4 + seed % 60;
        let offset = (seed / 3) % (width - 2);
        let mut b = Bin::default();
        let data: Vec<_> = (0..n).map(|i| [i as f32, -(i as f32), 0.125]).collect();
        let view = b.view_f32(n * width, Some(ARRAY_BUFFER), |raw| {
            raw.fill(-7.5);
            for (record, point) in raw.chunks_mut(width).zip(&data) {
                record[offset..offset+3].copy_from_slice(point);
            }
        }).unwrap();
        b.set_stride(view, width * 4).unwrap();
        let pos = b.accessor(view, Component::F32, Dimensions::Vec3, n, offset * 4).unwrap();
        let (lo, hi) = bounds(&data).unwrap();
        b.bound(pos, &lo, &hi).unwrap();
        let doc = json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":b.byte_length()}],
            "accessors":b.accessors(),"bufferViews":b.views(),
            "meshes":[{"extras":{"custom":seed},"primitives":[{"attributes":{"POSITION":pos}}]}]});
        let bytes = Parsed::built(Cow::Owned(doc), b.into_pieces()).to_bytes().unwrap();
        let mut p = Parsed::validated(&bytes).unwrap();
        assert_eq!(p.positions(0).unwrap(), data);
        let fast = inlay::GeometryReader::of(&bytes).unwrap();
        assert_eq!(fast.positions(0).unwrap(), data);
        let mut delta = vec![[0.;3]; n];
        for i in (0..n).step_by(1 + seed % 17) { delta[i] = [1.,-0.125,0.]; }
        let moved: Vec<_> = delta.iter().copied().enumerate().filter(|(_, row)| *row != [0.;3])
            .map(|(i,row)| (i as u32,row)).collect();
        p.append_sparse_morphs(0, [("Test",-1.,moved.as_slice())], inlay::MorphIndices::U32).unwrap();
        let mut direct = Parsed::of(&bytes).unwrap();
        direct.append_position_morph(0, "Test", -1., &delta).unwrap();
        assert_eq!(p.to_bytes().unwrap(),direct.to_bytes().unwrap(), "seed {seed}");
        let appended = p.to_bytes().unwrap();
        let source = Parsed::validated(&appended).unwrap();
        let ids = [(n-1) as u32, 0, (seed%n) as u32, 0];
        for (accessor,expected) in [(0,&data),(1,&delta)] {
            let mut rows = [[-1.;3];4];
            source.accessor(accessor).unwrap().gather_floats(&ids,&mut rows).unwrap();
            assert_eq!(rows,ids.map(|i| expected[i as usize]));
            let repeat:Vec<_> = (0..n as u32).rev().chain([0,0]).collect();
            let mut corners = vec![[0.;3];repeat.len()];
            source.accessor(accessor).unwrap().gather_floats(&repeat,&mut corners).unwrap();
            assert!(corners.iter().zip(repeat).all(|(v,i)| v==&expected[i as usize]));
        }
        let fast = inlay::GeometryReader::of(&appended).unwrap();
        assert_eq!(fast.morph_positions(0,0,0).unwrap().values().unwrap(), delta.concat());
        compare(seed, &bytes, &data, &appended, &delta);
        assert_eq!(source.morph_positions(0,0,0).unwrap().values().unwrap(), delta.concat());
        let mut points = data;
        let changed = seed % n;
        points[changed][1] += 3.;
        let out = p.positions_to_bytes(0, &points).unwrap();
        let q = Parsed::validated(&out).unwrap();
        source.check_position_changes(&q, 0).unwrap();
        let mut expected = source.bin().whole().into_owned();
        let start = (changed * width + offset + 1) * 4;
        expected[start..start+4].copy_from_slice(&points[changed][1].to_le_bytes());
        assert_eq!(&*q.bin().whole(), expected, "seed {seed}");
        assert_eq!(q.document()["meshes"][0]["extras"]["custom"], seed);
        assert_eq!(q.to_bytes().unwrap(), out);
    }
}
