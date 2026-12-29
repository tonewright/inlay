// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Run with cargo bench --locked --bench geometry.
use std::{hint::black_box, time::Instant};
use inlay::{Parsed, Metadata};
mod fixtures;
use fixtures::sample;

fn bench<T>(name: &str, bytes: usize, mut f: impl FnMut() -> T) {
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
    let owned_skin = || edit(&rows).to_bytes().unwrap();
    let direct = || Parsed::of(&file).unwrap().influences_to_bytes(0,0,0,std::slice::from_ref(&rows)).unwrap();
    assert_eq!(direct(),owned_skin());
    bench("owned skin output", file.len(), owned_skin);
    bench("direct skin output", file.len(), direct);
    bench("visit skin", file.len(), || parsed.visit_influences(0,0,0,2,|_,ids,w| { black_box((ids,w)); Ok(()) }).unwrap());
    bench("widen joints", file.len(), || { let mut p = Parsed::of(&file).unwrap(); p.widen_joints(0,0,0).unwrap(); p });
    bench("parse + add joint", inlay::json_chunk(&file).unwrap().len(), || {
        let mut p = Parsed::of(&file).unwrap();
        p.append_joints(0, &[(3,[1.,0.,0.,0.,0.,1.,0.,0.,0.,0.,1.,0.,1.,0.,0.,1.])]).unwrap();
        p
    });

    let done=fixtures::finished(128);
    let len=done.size().unwrap();
    println!("128 assembled meshes, {len} bytes");
    bench("assemble mesh parts",len,|| fixtures::finished(128));
    bench("borrow finished",len,|| done.parsed());
    bench("write cached JSON",len,|| {
        let mut out=Vec::with_capacity(done.size().unwrap());
        done.write_to(&mut out).unwrap();
        out
    });
    let many = fixtures::primitives(128);
    println!("128 primitives, {} bytes", many.len());
    bench("read primitives", many.len(), || inlay::GeometryReader::of(&many).unwrap().positions(0).unwrap());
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
        let model = parse();
        let bin = model.bin().whole();
        let ids:Vec<_> = (0..n as u32).map(|id| (id*17)%n as u32).collect();
        let a = model.accessor(0).unwrap();
        let gather = || {
            let mut rows = vec![[0.;3];ids.len()];
            a.gather_floats(black_box(&ids),&mut rows).unwrap();
            rows
        };
        let expand = || {
            let mut rows = vec![[0.;3];n];
            a.floats(0..n,&mut rows).unwrap();
            black_box(&ids).iter().map(|&i| rows[i as usize]).collect::<Vec<_>>()
        };
        assert_eq!(gather(),expand());
        bench("gather positions",n*12,gather);
        bench("decode then gather",n*12,expand);
        let repeated = ids.repeat(3);
        let sparse = model.accessor(2).unwrap();
        let mut corners = vec![[0.;3];repeated.len()];
        bench("repeat sparse corners",corners.len()*12,|| {
            sparse.gather_floats(&repeated,&mut corners).unwrap();
            black_box(&corners);
        });
        let text = std::str::from_utf8(&file[inlay::json_chunk(&file).unwrap()]).unwrap();
        let frame = inlay::glb::Frame::new(text,&bin).unwrap();
        let mut out = Vec::with_capacity(bytes);
        frame.write_to(&mut out).unwrap();
        assert_eq!(out,file);
        bench("stream to Vec",bytes,|| {out.clear();frame.write_to(&mut out).unwrap(); black_box(&out).len()});
        bench("borrow slices",0,|| black_box(&frame).slices());
        let mut vectored = || {
            use std::io::{IoSlice,Write};
            out.clear();
            let slices = frame.slices().map(IoSlice::new);
            assert_eq!(out.write_vectored(&slices).unwrap(),bytes);
            black_box(&out).len()
        };
        vectored();
        bench("vectored to Vec",bytes,vectored);
        assert_eq!(out,file);
        let moved: Vec<_> = (0..n as u32).step_by(13).map(|id| (id, [1.;3])).collect();
        let append = |policy| {
            let mut p = parse();
            p.append_sparse_morph(0,"Added",0.,&moved,policy).unwrap();
            p
        };
        let compact = append(inlay::MorphIndices::Compact);
        let compact_id = compact.document()["accessors"].as_array().unwrap().len()-1;
        let checked = model.checked_geometry().unwrap();
        let primitives = checked.primitives(0).unwrap();
        let morph = primitives[0].target(0,"POSITION").unwrap();
        let mut total=0;
        morph.visit_moved(|_,_| {total+=1; Ok(())}).unwrap();
        assert_eq!(total,moved.len());
        bench("cached geometry",bytes,||model.checked_geometry().unwrap());
        bench("cached positions",n*12,||primitives[0].visit_positions(|_,rows|{black_box(rows); Ok(())}).unwrap());
        bench("visit deltas",total*16,||morph.visit_moved(|i,d|{black_box((i,d)); Ok(())}).unwrap());
        bench("storage checks", bytes, || model.validate_storage().unwrap());
        bench("document checks", bytes, || model.validate_document().unwrap());
        bench("visit positions", n*12, || model.visit_positions(0,0,|_,rows| { black_box(rows); Ok(()) }).unwrap());
        bench("check triangles", n*2, || model.check_triangles(0,0).unwrap());
        bench("transform XYZ", bytes, || inlay::edit_rows(model.document(),&bin,bin.len(),|r| r.transform::<3>(0,|[x,y,z]| [-x,y,z])).unwrap());
        bench("compact expand", n*12, || compact.accessor(compact_id).unwrap().values().unwrap());
        bench("compact moved", moved.len()*14, || compact.accessor(compact_id).unwrap().moved(|i,d| Some((i,d))).unwrap());
        bench("append U32", moved.len()*16, || append(inlay::MorphIndices::U32));
        bench("append Compact", moved.len()*16, || append(inlay::MorphIndices::Compact));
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
    }
}
