// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Isolate allocator instrumentation from the latency benchmark.
use std::hint::black_box;
use inlay::{GeometryReader, Metadata, Parsed};
mod fixtures;

fn measure<T>(name: &str, f: impl Fn() -> T) -> u64 {
    drop(black_box(f()));
    report(name, allocation_counter::measure(|| drop(black_box(f()))))
}

fn report(name: &str, m: allocation_counter::AllocationInfo) -> u64 {
    println!("{name:22} {:8} {:12} {:12}", m.count_total, m.bytes_total, m.bytes_max);
    m.bytes_max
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
    measure("JSON prefix", || inlay::prefix_json::<serde_json::Value>(&file, 1 << 20).unwrap());
    measure("triangle inspection", || parsed.triangles(0).unwrap());
    measure("skin read", || parsed.influence_set(0,0,0,2).unwrap());
    measure("parse + skin no-op", || edit(&rows));
    rows.joints[0][0] = 1;
    assert_eq!(edit(&rows).influence_set(0,0,0,2).unwrap(),rows);
    measure("parse + skin change", || edit(&rows));
    measure("parse + add joint", || {
        let mut p = Parsed::of(&file).unwrap();
        p.append_joints(0, &[(3,[1.,0.,0.,0.,0.,1.,0.,0.,0.,0.,1.,0.,1.,0.,0.,1.])]).unwrap();
        p
    });

    let many = fixtures::primitives(128);
    println!("128 primitives, {} bytes", many.len());
    println!("                       requests  total bytes   peak bytes");
    measure("index + positions", || GeometryReader::of(&many).unwrap().positions(0).unwrap());
    for (n, stride) in [(300,3), (60_000,3), (60_000,8)] {
        let data = fixtures::sample(n, stride);
        let parse = || Parsed::of(&data).unwrap();
        let reader = GeometryReader::of(&data).unwrap();
        let mut points = reader.positions(0).unwrap();
        points[1][0] = 4.;
        println!("{n} vertices, {} byte stride, {} bytes", stride * 4, data.len());
        println!("                       requests  total bytes   peak bytes");
        measure("metadata", || Metadata::of(&data).unwrap());
        measure("geometry index", || GeometryReader::of(&data).unwrap());
        measure("Parsed (serde_json)", parse);
        #[cfg(feature = "editable")]
        measure("Editable (sonic-rs)", || inlay::Editable::of(&data).unwrap());
        let json = std::str::from_utf8(&data[inlay::json_chunk(&data).unwrap()]).unwrap();
        let bin = parse().bin().whole().into_owned();
        let frame = || inlay::glb::Frame::new(json, &bin).unwrap();
        assert_eq!(measure("borrowed frame", frame), 0);
        measure("assemble fresh", || frame().to_vec());
        let mut owned_bin = Vec::with_capacity(data.len());
        owned_bin.extend_from_slice(&bin);
        let wrapped = allocation_counter::measure(|| inlay::glb::wrap_bin(json, &mut owned_bin).unwrap());
        assert_eq!(owned_bin, data);
        assert_eq!(wrapped.count_total, 0);
        report("wrap reserved BIN", wrapped);
        measure("validate", || Parsed::validated(&data).unwrap());
        measure("positions", || reader.positions(0).unwrap());
        measure("sparse to dense", || reader.accessor(2).unwrap().values().unwrap());
        let owned = measure("owned edit", || parse().with_positions(0,&points).unwrap().to_bytes().unwrap());
        let direct = measure("direct edit", || parse().positions_to_bytes(0,&points).unwrap());
        let streamed = measure("stream edit", || parse().write_positions(0,&points,&mut std::io::sink()).unwrap());
        for p in &mut points { p[1] = 0.125; }
        let full = measure("stream all XYZ", || parse().write_positions(0,&points,&mut std::io::sink()).unwrap());
        if n >= 60_000 {
            assert!(full < data.len() as u64);
            assert!(streamed < data.len() as u64 && direct < owned);
        }
    }
}
