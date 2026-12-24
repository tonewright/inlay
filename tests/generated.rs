// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reproducible, bounded layout and mutation tests. Increase INLAY_CASES for extended runs.

use inlay::{Bin, Parsed, bin::{ARRAY_BUFFER, FLOAT}, bounds};
use serde_json::json;
use std::borrow::Cow;

fn cases() -> usize {
    std::env::var("INLAY_CASES").map_or(128, |v| v.parse::<usize>().unwrap().min(100_000))
}

#[test]
fn generated_edits_preserve_all_other_bytes_and_sparse_deltas() {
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
        });
        b.views[view]["byteStride"] = json!(width * 4);
        let pos = b.accessor(view, FLOAT, "VEC3", n);
        b.accessors[pos]["byteOffset"] = json!(offset * 4);
        let (lo, hi) = bounds(&data).unwrap();
        b.bound(pos, &lo, &hi).unwrap();
        let doc = json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":b.byte_length()}],
            "accessors":b.accessors,"bufferViews":b.views,
            "meshes":[{"extras":{"custom":seed},"primitives":[{"attributes":{"POSITION":pos}}]}]});
        let bytes = Parsed::built(Cow::Owned(doc), b.into_pieces()).to_bytes().unwrap();
        let mut p = Parsed::validated(&bytes).unwrap();
        assert_eq!(p.positions(0).unwrap(), data);
        let fast = inlay::GeometryReader::of(&bytes).unwrap();
        assert_eq!(fast.positions(0).unwrap(), data);
        let glb = gltf::binary::Glb::from_slice(&bytes).unwrap();
        let typed = gltf::Document::from_json(serde_json::from_slice(&glb.json).unwrap()).unwrap();
        let primitive = typed.meshes().next().unwrap().primitives().next().unwrap();
        let native = primitive.reader(|_| glb.bin.as_deref()).read_positions().unwrap().collect::<Vec<_>>();
        assert_eq!(native, data, "seed {seed}");
        let mut delta = vec![[0.;3]; n];
        for i in (0..n).step_by(1 + seed % 17) { delta[i] = [1.,-0.125,0.]; }
        p.append_position_morph(0, "Test", -1., &delta).unwrap();
        let appended = p.to_bytes().unwrap();
        let source = Parsed::validated(&appended).unwrap();
        let fast = inlay::GeometryReader::of(&appended).unwrap();
        assert_eq!(fast.morph_positions(0,0,0).unwrap().values().unwrap(), delta.concat());
        let glb = gltf::binary::Glb::from_slice(&appended).unwrap();
        let typed = gltf::Document::from_json(serde_json::from_slice(&glb.json).unwrap()).unwrap();
        let target = typed.meshes().next().unwrap().primitives().next().unwrap().morph_targets().next().unwrap();
        let expected = gltf::accessor::Iter::<[f32;3]>::new(target.positions().unwrap(), |_| glb.bin.as_deref())
            .unwrap().collect::<Vec<_>>();
        assert_eq!(expected, delta, "sparse seed {seed}");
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

#[path="../examples/triangle.rs"]
mod sample;

#[test]
fn accepted_mutations_round_trip_exactly() {
    let mut p = sample::triangle();
    p.append_position_morph(0, "Test", 0., &[[1.;3];3]).unwrap();
    let mut bytes = p.to_bytes().unwrap();
    for seed in 0..cases() * 4 {
        let at = (seed * 7919) % bytes.len();
        let mask = 1 << (seed % 8);
        bytes[at] ^= mask;
        if let Ok(model) = Parsed::validated(&bytes) {
            assert_eq!(model.to_bytes().unwrap(), bytes, "seed {seed}");
            if let Ok(points) = model.positions(0)
                && model.check_position_edit(0).is_ok() {
                assert_eq!(model.positions_to_bytes(0, &points).unwrap(), bytes, "seed {seed}");
            }
        }
        bytes[at] ^= mask;
    }
}
