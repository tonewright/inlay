// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Run with cargo bench --locked --bench geometry.
use std::{hint::black_box, time::Instant};
use inlay::{Parsed, Metadata};
mod fixtures;
use fixtures::sample;

fn bench<T>(name: &str, bytes: usize, f: impl Fn() -> T) {
    black_box(f());
    let mut samples = [0.; 11];
    for time in &mut samples {
        let start = Instant::now();
        let mut count = 0;
        while start.elapsed().as_millis() < 8 {
            black_box(f());
            count += 1;
        }
        *time = start.elapsed().as_secs_f64() / count as f64;
    }
    samples.sort_by(f64::total_cmp);
    let secs = samples[5];
    println!("{name:22} {:10.2} us {:10.1} MiB/s", secs * 1e6, bytes as f64 / secs / 1048576.);
}

fn main() {
    let many = fixtures::primitives(128);
    println!("128 primitives, {} bytes", many.len());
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
        let parse = || Parsed::of(black_box(&file)).unwrap();
        let p = Parsed::validated(&file).unwrap();
        let mut points = p.positions(0).unwrap();
        points[1][0] = 4.;
        let stream = || parse().positions_to_bytes(0, black_box(&points)).unwrap();
        let owned = || parse().with_positions(0, black_box(&points)).unwrap().to_bytes().unwrap();
        assert_eq!(stream(), owned());
        let json = inlay::json_chunk(&file).unwrap().len();
        bench("metadata", json, || Metadata::of(black_box(&file)).unwrap());
        bench("editable JSON", json, parse);
        bench("validate", bytes, || Parsed::validated(black_box(&file)).unwrap());
        bench("positions", n * 12, || p.positions(0).unwrap());
        bench("sparse to dense", n * 12, || p.accessor(2).unwrap().values().unwrap());
        bench("sparse moved", n.div_ceil(13) * 16, || p.accessor(2).unwrap().moved(|i,d| Some((i,d))).unwrap());
        bench("owned edit", bytes, owned);
        bench("direct edit", bytes, stream);
        compare(&file);
    }
}

fn batch<T>(f: &impl Fn() -> T) -> f64 {
    let start = Instant::now();
    let mut count = 0;
    while start.elapsed().as_millis() < 5 {
        black_box(f());
        count += 1;
    }
    start.elapsed().as_secs_f64() * 1e6 / count as f64
}

fn pair<T: PartialEq>(name: &str, ours: impl Fn() -> T, other: impl Fn() -> T) {
    assert!(ours() == other(), "{name} outputs differ");
    let (mut a, mut b) = ([0.; 15], [0.; 15]);
    for i in 0..15 {
        if i % 2 == 0 {
            a[i] = batch(&ours);
            b[i] = batch(&other);
        } else {
            b[i] = batch(&other);
            a[i] = batch(&ours);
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
    pair("assemble GLB", || {
        let mut out = Vec::with_capacity(data.len());
        inlay::glb::write(&mut out, json, bin.len(), std::iter::once(bin.as_ref())).unwrap();
        out
    }, || glb.to_vec().unwrap());
}
