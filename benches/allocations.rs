// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Isolate allocator instrumentation from the latency benchmark.
use std::hint::black_box;
use inlay::{GeometryReader, Metadata, Parsed};
mod fixtures;
#[path="fixtures/parts.rs"]
mod parts;

fn measure<T>(name: &str, f: impl Fn() -> T) -> u64 {
    drop(black_box(f()));
    report(name, allocation_counter::measure(|| drop(black_box(f()))))
}

fn report(name: &str, m: allocation_counter::AllocationInfo) -> u64 {
    println!("{name:22} {:8} {:12} {:12}", m.count_total, m.bytes_total, m.bytes_max);
    m.bytes_max
}

fn main() {
    for segmented in [false,true] {
        let model = parts::model(400, segmented);
        let p = model.parsed();
        println!("400 primitives, segmented = {segmented}");
        measure("preflight", || p.check_position_edit(0).unwrap());
        let peak = measure("plan mesh", || p.mesh_copy(0).unwrap());
        measure("copy mesh", || p.mesh_copy(0).unwrap().into_parts().unwrap());
        assert!(peak < p.bin().len() as u64);
    }
    for count in [400,4000] {
        for segmented in [false,true] {
            let file=parts::model(count,segmented);
            let _=file.size().unwrap();
            let mut rows=file.parsed().positions(0).unwrap();
            parts::move_all(&mut rows);
            println!("{count} primitives, segmented = {segmented}");
            measure("edit all + output",|| file.parsed().positions_to_bytes(0,&rows).unwrap());
            measure("edit all + stream",|| file.parsed().write_positions(0,&rows,&mut std::io::sink()).unwrap());
        }
    }
    let skinned = fixtures::skinned(60_000,400,1);
    let file = Parsed::of(&skinned).unwrap();
    let sets:Vec<_> = (0..400).map(|i| vec![file.influence_set(0,i,0,2).unwrap()]).collect();
    measure("400 skin preflight",|| file.check_skin_edit(0,0).unwrap());
    measure("400 direct skin",|| file.mesh_influences_to_bytes(0,0,&sets,inlay::JointPolicy::Preserve).unwrap());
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
    let primitive = &parsed.triangles(0).unwrap()[0];
    let j = primitive.attribute("JOINTS_0").unwrap().unwrap();
    let w = primitive.attribute("WEIGHTS_0").unwrap().unwrap();
    let selected:Vec<_> = (0..60_000).step_by(4).collect();
    let mut ids = vec![[0;4];selected.len()];
    let mut weights = vec![[0.;4];selected.len()];
    let m = allocation_counter::measure(|| j.gather_influences(&w,&selected,&mut ids,&mut weights).unwrap());
    assert_eq!(report("selected skin",m),0);
    assert_eq!(measure("triangle visitor", || primitive.visit_triangles(0,|t| {black_box(t);Ok(())}).unwrap()),0);
    let animated = fixtures::animated("CUBICSPLINE");
    measure("shared cubic remap",|| {
        let mut p = Parsed::of(&animated).unwrap();
        p.remap_animated_morph_targets(&[0,1].map(|mesh| inlay::MorphRemap {mesh,keep:&[(1,"B"),(0,"A")]})).unwrap();
        p
    });
    measure("skin read", || parsed.influence_set(0,0,0,2).unwrap());
    measure("parse + skin no-op", || edit(&rows));
    rows.joints[0][0] = 1;
    assert_eq!(edit(&rows).influence_set(0,0,0,2).unwrap(),rows);
    measure("parse + skin change", || edit(&rows));
    let owned_skin = || edit(&rows).to_bytes().unwrap();
    let direct = || Parsed::of(&file).unwrap().influences_to_bytes(0,0,0,std::slice::from_ref(&rows)).unwrap();
    assert_eq!(direct(),owned_skin());
    measure("owned skin output", owned_skin);
    measure("direct skin output", direct);
    measure("visit skin", || parsed.visit_influences(0,0,0,2,|_,ids,w| { black_box((ids,w)); Ok(()) }).unwrap());
    measure("widen joints", || { let mut p = Parsed::of(&file).unwrap(); p.widen_joints(0,0,0).unwrap(); p });
    measure("parse + add joint", || {
        let mut p = Parsed::of(&file).unwrap();
        p.append_joints(0, &[(3,[1.,0.,0.,0.,0.,1.,0.,0.,0.,0.,1.,0.,1.,0.,0.,1.])]).unwrap();
        p
    });

    let done=fixtures::finished(128);
    println!("128 assembled meshes, {} bytes",done.size().unwrap());
    measure("assemble mesh parts",|| fixtures::finished(128));
    measure("borrow finished",|| done.parsed());
    assert_eq!(measure("cached size + write",|| {
        black_box(done.size().unwrap());
        done.write_to(&mut std::io::sink()).unwrap();
    }),0);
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
        let model = parse();
        let bin = model.bin().whole();
        let indices = model.triangle_indices(0,0).unwrap();
        let a = model.accessor(0).unwrap();
        let gather = allocation_counter::measure(|| a.gather_floats(&indices,&mut points).unwrap());
        assert_eq!(report("gather positions",gather),0);
        points[1][0] = 4.;
        let moved: Vec<_> = (0..n as u32).step_by(13).map(|id| (id, [1.;3])).collect();
        let append = |policy| {
            let mut p = parse();
            p.append_sparse_morph(0,"Added",0.,&moved,policy).unwrap();
            p
        };
        let compact = append(inlay::MorphIndices::Compact);
        let compact_id = compact.document()["accessors"].as_array().unwrap().len()-1;
        measure("storage checks", || model.validate_storage().unwrap());
        measure("document checks", || model.validate_document().unwrap());
        measure("visit positions", || model.visit_positions(0,0,|_,rows| { black_box(rows); Ok(()) }).unwrap());
        measure("check triangles", || model.check_triangles(0,0).unwrap());
        measure("transform XYZ", || inlay::edit_rows(model.document(),&bin,bin.len(),|r| r.transform::<3>(0,|[x,y,z]| [-x,y,z])).unwrap());
        measure("compact expand", || compact.accessor(compact_id).unwrap().values().unwrap());
        measure("compact moved", || compact.accessor(compact_id).unwrap().moved(|i,d| Some((i,d))).unwrap());
        measure("append U32", || append(inlay::MorphIndices::U32));
        measure("append Compact", || append(inlay::MorphIndices::Compact));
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
        let index = parse();
        measure("cached geometry", || index.checked_geometry().unwrap());
        let checked = index.checked_geometry().unwrap();
        let pieces = checked.primitives(0).unwrap();
        let morph = pieces[0].target(0,"POSITION").unwrap();
        let heap = measure("visit deltas", || morph.visit_moved(|i,d|{black_box((i,d)); Ok(())}).unwrap());
        assert_eq!(heap,0);
        measure("sparse to dense", || reader.accessor(2).unwrap().values().unwrap());
        let owned = measure("owned edit", || parse().with_positions(0,&points).unwrap().to_bytes().unwrap());
        let direct = measure("direct edit", || parse().positions_to_bytes(0,&points).unwrap());
        let streamed = measure("stream edit", || parse().write_positions(0,&points,&mut std::io::sink()).unwrap());
        for p in &mut points { p[1] = 0.125; }
        let full = measure("stream all XYZ", || parse().write_positions(0,&points,&mut std::io::sink()).unwrap());
        let cut = model.document()["bufferViews"][1]["byteOffset"].as_u64().unwrap() as usize;
        let pieces = || {
            use std::borrow::Cow::Borrowed;
            use inlay::chunk::Piece::Bytes;
            Parsed::built(Borrowed(model.document()), vec![Bytes(Borrowed(&bin[..cut])),Bytes(Borrowed(&bin[cut..]))])
        };
        let segmented = measure("stream pieces", || pieces().write_positions(0,&points,&mut std::io::sink()).unwrap());
        let compare = measure("compare pieces", || pieces().check_position_changes(&pieces(),0).unwrap());
        if n >= 60_000 {
            assert!(segmented < bin.len() as u64 && compare < bin.len() as u64);
            assert!(full < data.len() as u64);
            assert!(streamed < data.len() as u64 && direct < owned);
        }
    }
}
