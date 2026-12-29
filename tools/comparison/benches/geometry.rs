// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use std::{hint::black_box, time::Instant};
#[cfg(feature = "editable")]
use inlay::Parsed;
#[path="../../../benches/fixtures/mod.rs"]
#[allow(dead_code)]
mod fixtures;
use fixtures::sample;

fn main() {
    let many = fixtures::primitives(128);
    println!("128 primitives, {} bytes", many.len());
    compare_editable(&many);
    pair("index + positions", || inlay::GeometryReader::of(&many).unwrap().positions(0).unwrap(), || {
        let glb = gltf::binary::Glb::from_slice(&many).unwrap();
        let doc = gltf::Document::from_json_without_validation(serde_json::from_slice(&glb.json).unwrap());
        let mut xyz = Vec::with_capacity(128 * 3);
        for p in doc.meshes().next().unwrap().primitives() {
            xyz.extend(p.reader(|_| glb.bin.as_deref()).read_positions().unwrap());
        }
        xyz
    });
    for (n, stride) in [(300,3), (60_000,3), (60_000,8)] {
        let file = sample(n, stride);
        let bytes = file.len();
        println!("{n} vertices, {} byte stride, {bytes} bytes", stride * 4);
        compare_editable(&file);
        compare(&file);
    }
}

fn batch<T>(f: &mut impl FnMut() -> T) -> f64 {
    let start = Instant::now();
    let mut count = 0;
    while start.elapsed().as_millis() < 5 {
        black_box(f());
        count += 1;
    }
    start.elapsed().as_secs_f64() * 1e6 / count as f64
}

fn pair<T: PartialEq>(name: &str, mut ours: impl FnMut() -> T, mut other: impl FnMut() -> T) {
    assert!(ours() == other(), "{name} outputs differ");
    let (mut a, mut b) = ([0.; 15], [0.; 15]);
    for i in 0..15 {
        if i % 2 == 0 {
            a[i] = batch(&mut ours);
            b[i] = batch(&mut other);
        } else {
            b[i] = batch(&mut other);
            a[i] = batch(&mut ours);
        }
    }
    a.sort_by(f64::total_cmp);
    b.sort_by(f64::total_cmp);
    println!("{name:22} {:10.2} us {:10.2} us {:6.2}x", a[7], b[7], b[7] / a[7]);
}

fn compare(data: &[u8]) {
    use inlay::GeometryReader;
    use gltf::{binary::Glb, Document};
    let read = || GeometryReader::of(black_box(data)).unwrap();
    let typed = || {
        let g = Glb::from_slice(black_box(data)).unwrap();
        let doc = Document::from_json_without_validation(serde_json::from_slice(&g.json).unwrap());
        (doc, g.bin.unwrap())
    };
    let (doc, bin) = typed();
    let reader = read();
    let xyz = |d: &Document, b: &[u8]| {
        d.meshes().next().unwrap().primitives().next().unwrap()
            .reader(|_| Some(b)).read_positions().unwrap().collect::<Vec<_>>()
    };
    let glb = Glb::from_slice(data).unwrap();
    let json = std::str::from_utf8(&glb.json).unwrap();
    println!("                        Inlay          gltf 1.4.1       ratio");
    pair("index + positions", || read().positions(0).unwrap(), || {
        let (doc, bin) = typed();
        xyz(&doc, &bin)
    });
    pair("read positions", || reader.positions(0).unwrap(), || xyz(&doc, &bin));
    pair("read indices", || reader.triangle_indices(0,0).unwrap(), || {
        doc.meshes().next().unwrap().primitives().next().unwrap()
            .reader(|_| Some(&bin)).read_indices().unwrap().into_u32().collect::<Vec<_>>()
    });
    pair("expand morph", || reader.accessor(2).unwrap().values().unwrap(), || {
        gltf::accessor::Iter::<[f32;3]>::new(doc.accessors().nth(2).unwrap(), |_| Some(&bin))
            .unwrap().collect::<Vec<_>>().into_flattened()
    });
    let frame = || inlay::glb::Frame::new(black_box(json), black_box(&bin)).unwrap();
    pair("assemble fresh", || frame().to_vec(), || black_box(&glb).to_vec().unwrap());
    let mut left = Vec::with_capacity(data.len());
    let mut right = Vec::with_capacity(data.len());
    if std::env::var_os("INLAY_SWAP_BUFFERS").is_some() { std::mem::swap(&mut left,&mut right); }
    pair("assemble reused", || {
        frame().assemble_into(&mut left);
        black_box(&left).len()
    }, || {
        right.clear();
        black_box(&glb).to_writer(&mut right).unwrap();
        black_box(&right).len()
    });
    assert_eq!(left, right);
    assert_eq!(left, data);
    let stage = || {
        let mut v = Vec::with_capacity(data.len());
        v.extend_from_slice(black_box(bin.as_ref()));
        black_box(v)
    };
    pair("stage BIN + assemble", || {
        let mut v = stage();
        inlay::glb::wrap_bin(black_box(json), &mut v).unwrap();
        v
    }, || {
        let mut file = glb.clone();
        file.bin = Some(std::borrow::Cow::Owned(stage()));
        black_box(&file).to_vec().unwrap()
    });
}

#[cfg(feature = "editable")]
fn compare_editable(data: &[u8]) {
    use inlay::{Editable, editable::JsonValueTrait};
    let ours = || {
        let mut file = Editable::of(black_box(data)).unwrap();
        file.document_mut()["meshes"][0]["name"] = "Renamed".into();
        file
    };
    let other = || {
        let glb = gltf::binary::Glb::from_slice(black_box(data)).unwrap();
        let mut root: gltf::json::Root = serde_json::from_slice(&glb.json).unwrap();
        root.meshes[0].name = Some("Renamed".into());
        root
    };
    let written = ours().to_bytes().unwrap();
    let result = Parsed::validated(&written).unwrap();
    assert_eq!(result.document()["meshes"][0]["name"], "Renamed");
    assert_eq!(result.bin().whole(), Parsed::of(data).unwrap().bin().whole());
    pair("parse + rename", || {
        let file = black_box(ours());
        file.document()["meshes"][0]["name"].as_str().unwrap() == "Renamed"
    }, || {
        let root = black_box(other());
        root.meshes[0].name.as_deref() == Some("Renamed")
    });
}

#[cfg(not(feature = "editable"))]
fn compare_editable(_: &[u8]) {}
