// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Run with cargo bench --locked --bench geometry.
use std::{borrow::Cow, hint::black_box, time::Instant};
use inlay::{Parsed, Metadata, Bin, bin::{ARRAY_BUFFER, FLOAT}};
use serde_json::json;

fn sample(n: usize, stride: usize) -> Vec<u8> {
    let mut b = Bin::default();
    let v = b.view_f32(n * stride, Some(ARRAY_BUFFER), |out| {
        for (i, row) in out.chunks_mut(stride).enumerate() { row[0] = i as f32; }
    });
    if stride > 3 { b.views[v]["byteStride"] = json!(stride * 4); }
    let pos = b.accessor(v, FLOAT, "VEC3", n);
    b.bound(pos, &[0.;3], &[(n-1) as f32,0.,0.]).unwrap();
    let doc = json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":b.byte_length()}],
        "accessors":b.accessors,"bufferViews":b.views,
        "meshes":[{"name":"Sample","primitives":[{"attributes":{"POSITION":pos}}]}]});
    let mut p = Parsed::built(Cow::Owned(doc), b.into_pieces());
    let mut deltas = vec![[0.;3];n];
    for i in (0..n).step_by(13) { deltas[i][0] = -1.; }
    for i in 0..10 { p.append_position_morph(0,&format!("Target{i}"),0.,&deltas).unwrap(); }
    p.to_bytes().unwrap()
}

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
        bench("sparse to dense", n * 12, || p.accessor(1).unwrap().values().unwrap());
        bench("sparse moved", n.div_ceil(13) * 16, || p.accessor(1).unwrap().moved(|i,d| Some((i,d))).unwrap());
        bench("owned edit", bytes, owned);
        bench("direct edit", bytes, stream);
    }
}
