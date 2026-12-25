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
    let file = fixtures::skin(60_000);
    let parsed = Parsed::validated(&file).unwrap();
    let mut rows = parsed.influence_set(0,0,0,2).unwrap();
    let edit = |rows: &inlay::InfluenceSet| {
        let mut p = Parsed::of(&file).unwrap();
        p.replace_influences(0,0,0,std::slice::from_ref(rows)).unwrap();
        p
    };
    println!("60000 skinned vertices, {} bytes", file.len());
    bench("JSON prefix", inlay::json_chunk(&file).unwrap().len(), || inlay::prefix_json::<serde_json::Value>(&file, 1 << 20).unwrap());
    bench("triangle inspection", inlay::json_chunk(&file).unwrap().len(), || parsed.triangles(0).unwrap());
    bench("skin read", file.len(), || parsed.influence_set(0,0,0,2).unwrap());
    bench("parse + skin no-op", file.len(), || edit(&rows));
    rows.joints[0][0] = 1;
    assert_eq!(edit(&rows).influence_set(0,0,0,2).unwrap(),rows);
    bench("parse + skin change", file.len(), || edit(&rows));
    bench("parse + add joint", inlay::json_chunk(&file).unwrap().len(), || {
        let mut p = Parsed::of(&file).unwrap();
        p.append_joints(0, &[(3,[1.,0.,0.,0.,0.,1.,0.,0.,0.,0.,1.,0.,1.,0.,0.,1.])]).unwrap();
        p
    });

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
        let parse = || Parsed::of(black_box(&file)).unwrap();
        let p = Parsed::validated(&file).unwrap();
        let mut points = p.positions(0).unwrap();
        points[1][0] = 4.;
        let stream = || parse().positions_to_bytes(0, black_box(&points)).unwrap();
        let owned = || parse().with_positions(0, black_box(&points)).unwrap().to_bytes().unwrap();
        assert_eq!(stream(), owned());
        let json = inlay::json_chunk(&file).unwrap().len();
        bench("metadata", json, || Metadata::of(black_box(&file)).unwrap());
        bench("Parsed (serde_json)", json, parse);
        #[cfg(feature = "editable")]
        bench("Editable (sonic-rs)", json, || inlay::Editable::of(black_box(&file)).unwrap());
        bench("validate", bytes, || Parsed::validated(black_box(&file)).unwrap());
        bench("positions", n * 12, || p.positions(0).unwrap());
        bench("sparse to dense", n * 12, || p.accessor(2).unwrap().values().unwrap());
        bench("sparse moved", n.div_ceil(13) * 16, || p.accessor(2).unwrap().moved(|i,d| Some((i,d))).unwrap());
        bench("owned edit", bytes, owned);
        bench("direct edit", bytes, stream);
        for point in &mut points { point[1] = 0.125; }
        let dense = || parse().positions_to_bytes(0, black_box(&points)).unwrap();
        let writer = || {
            let mut out = Vec::with_capacity(file.len() + 64);
            parse().write_positions(0, black_box(&points), &mut out).unwrap();
            out
        };
        assert_eq!(dense(), writer());
        assert_eq!(dense(), parse().with_positions(0, &points).unwrap().to_bytes().unwrap());
        bench("replace all XYZ", bytes, writer);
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
