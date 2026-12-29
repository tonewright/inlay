// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Compare consumer builds on identical inputs.
#[allow(dead_code)]
mod fixtures;
mod parts;
use std::{hint::black_box,time::Instant};
fn batch<T>(f: &mut impl FnMut() -> T) -> f64 {
    let start = Instant::now();
    let mut count = 0;
    while start.elapsed().as_millis() < 5 {
        black_box(f());
        count += 1;
    }
    start.elapsed().as_secs_f64() * 1e6 / count as f64
}

fn timing(name:&str, current:f64, baseline:f64) {
    println!("{name:22} {current:>12} us {baseline:>12} us {:6.2}x", baseline/current);
}

fn pair<T: PartialEq>(name: &str, mut ours: impl FnMut() -> T, mut other: impl FnMut() -> T) {
    assert!(ours() == other(), "{name} outputs differ");
    if cfg!(feature="allocation-counter") {
        #[cfg(feature="allocation-counter")]
        {
            let a = allocation_counter::measure(|| drop(black_box(ours())));
            let b = allocation_counter::measure(|| drop(black_box(other())));
            println!("heap|{name}|{}|{}",i128::from(a.count_total)-i128::from(b.count_total),
                i128::from(a.bytes_max)-i128::from(b.bytes_max));
        }
        return;
    }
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
    timing(name,a[7],b[7]);
}


fn main() {
    println!("                             current         baseline       old/new");
    for n in [1,100,400] {
        let model = parts::model(n,true);
        let mut bytes = Vec::new();
        model.write_to(&mut bytes).unwrap();
        let a = inlay::Parsed::of(&bytes).unwrap();
        let b = oldinlay::Parsed::of(&bytes).unwrap();
        let mut points = a.positions(0).unwrap();
        points[0][0] = 0.5;
        println!("60000 vertices, {n} primitives");
        pair("preflight", || a.check_position_edit(0).unwrap(), || b.check_position_edit(0).unwrap());
        pair("edit + output", || inlay::Parsed::of(&bytes).unwrap().positions_to_bytes(0,&points).unwrap(),
            || oldinlay::Parsed::of(&bytes).unwrap().positions_to_bytes(0,&points).unwrap());
    }
    for (n,stride) in [(300,3),(60000,3),(60000,8)] {
        let f = fixtures::sample(n,stride);
        println!("{} vertices, {} byte stride, {} bytes",n,stride*4,f.len());
        let a = inlay::Parsed::validated(&f).unwrap();
        let b = oldinlay::Parsed::validated(&f).unwrap();
        assert_eq!(a.document(),b.document());
        let mut points = a.positions(0).unwrap();
        for v in &mut points {v[1]=0.5;}
        let mut morph = vec![[0.;3];n];
        for i in (0..n).step_by(13) {morph[i][0] = 1.;}
        macro_rules! both {
            ($name:literal,$model:ident,$arg:ident,$op:expr) => {
                pair($name,|| {use inlay as $model; let $arg=&a; $op},|| {use oldinlay as $model; let $arg=&b; $op});
            }
        }
        both!("parse",lib,_p,lib::Parsed::of(black_box(&f)).unwrap().bin().len());
        both!("validate",lib,_p,lib::Parsed::validated(black_box(&f)).unwrap().bin().len());
        both!("index + positions",lib,_p,lib::GeometryReader::of(black_box(&f)).unwrap().positions(0).unwrap());
        pair("positions",||a.positions(0).unwrap(),||b.positions(0).unwrap());
        pair("triangle indices",||a.triangle_indices(0,0).unwrap(),||b.triangle_indices(0,0).unwrap());
        pair("sparse to dense",||a.accessor(2).unwrap().values().unwrap(),||b.accessor(2).unwrap().values().unwrap());
        pair("sparse moved",||a.accessor(2).unwrap().moved(|i,d| Some((i,d))).unwrap(),||b.accessor(2).unwrap().moved(|i,d| Some((i,d))).unwrap());
        both!("stream all XYZ",lib,_p,{let mut out=Vec::with_capacity(f.len()+64);lib::Parsed::of(&f).unwrap().write_positions(0,&points,&mut out).unwrap();out});
        both!("direct edit",lib,_p,lib::Parsed::of(&f).unwrap().positions_to_bytes(0,&points).unwrap());
        both!("morph append",lib,_p,{let mut p=lib::Parsed::of(&f).unwrap();p.append_position_morph(0,"Added",1.,&morph).unwrap();p.to_bytes().unwrap()});
        let mut current = [0.;31];
        let mut baseline = [0.;31];
        for i in 0..current.len() {
            macro_rules! isolated {
                ($lib:ident,$results:ident) => {{
                    let mut p=$lib::Parsed::of(&f).unwrap();
                    let begin=Instant::now();
                    p.append_position_morph(0,"Added",1.,black_box(&morph)).unwrap();
                    $results[i]=begin.elapsed().as_secs_f64()*1e6;
                    black_box(p);
                }}
            }
            if i%2==0 { isolated!(inlay,current); isolated!(oldinlay,baseline); }
            else { isolated!(oldinlay,baseline); isolated!(inlay,current); }
        }
        current.sort_by(f64::total_cmp);
        baseline.sort_by(f64::total_cmp);
        timing("append only",current[15],baseline[15]);
        let (doc,bin)=inlay::chunks(&f).unwrap();
        let cut=doc["bufferViews"][1]["byteOffset"].as_u64().unwrap() as usize;
        macro_rules! segmented {
            ($lib:ident) => {{
                use std::borrow::Cow::Borrowed;
                use $lib::chunk::Piece::Bytes;
                $lib::Parsed::built(Borrowed(&doc),vec![Bytes(Borrowed(&bin[..cut])),Bytes(Borrowed(&bin[cut..]))])
            }}
        }
        let split_a=segmented!(inlay);
        let split_b=segmented!(oldinlay);
        let edited=segmented!(inlay).positions_to_bytes(0,&points).unwrap();
        let ea=inlay::Parsed::of(&edited).unwrap();
        let eb=oldinlay::Parsed::of(&edited).unwrap();
        pair("compare edit",||a.check_position_changes(&ea,0).unwrap(),||b.check_position_changes(&eb,0).unwrap());
        pair("compare pieces",||split_a.check_position_changes(&ea,0).unwrap(),||split_b.check_position_changes(&eb,0).unwrap());
        both!("edit pieces",lib,_p,segmented!(lib).positions_to_bytes(0,&points).unwrap());
        #[cfg(feature="recent")]
        {
            let ga=inlay::GeometryReader::of(&f).unwrap();
            let gb=oldinlay::GeometryReader::of(&f).unwrap();
            pair("open positions",||ga.positions(0).unwrap(),||gb.positions(0).unwrap());
            pair("open indices",||ga.triangle_indices(0,0).unwrap(),||gb.triangle_indices(0,0).unwrap());
            pair("open expand",||ga.accessor(2).unwrap().values().unwrap(),||gb.accessor(2).unwrap().values().unwrap());
            pair("visit positions",||a.visit_positions(0,0,|_,v|{black_box(v);Ok(())}).unwrap(),
                ||b.visit_positions(0,0,|_,v|{black_box(v);Ok(())}).unwrap());
            pair("storage checks",||a.validate_storage().unwrap(),||b.validate_storage().unwrap());
            pair("document checks",||a.validate_document().unwrap(),||b.validate_document().unwrap());
        }
        let text=std::str::from_utf8(&f[inlay::json_chunk(&f).unwrap()]).unwrap();
        both!("assemble fresh",lib,_p,lib::glb::Frame::new(black_box(text),black_box(bin)).unwrap().to_vec());
        let mut left = Vec::with_capacity(f.len());
        let mut right = Vec::with_capacity(f.len());
        if std::env::var_os("INLAY_SWAP_BUFFERS").is_some() { std::mem::swap(&mut left,&mut right); }
        pair("assemble reused", || {
            inlay::glb::Frame::new(black_box(text),black_box(bin)).unwrap().assemble_into(&mut left);
            black_box(&left).len()
        }, || {
            oldinlay::glb::Frame::new(black_box(text),black_box(bin)).unwrap().assemble_into(&mut right);
            black_box(&right).len()
        });
        assert_eq!(left,right);
        assert_eq!(left,f);
        both!("owned wrap",lib,_p,{let mut bytes=Vec::with_capacity(f.len()+64);bytes.extend_from_slice(bin);lib::glb::wrap_bin(text,&mut bytes).unwrap();bytes});
    }
    let skin=fixtures::skin(60000);
    println!("60000 skinned vertices, {} bytes",skin.len());
    let a = inlay::Parsed::of(&skin).unwrap();
    let b = oldinlay::Parsed::of(&skin).unwrap();
    let mut x=a.influence_set(0,0,0,2).unwrap();
    let mut y=b.influence_set(0,0,0,2).unwrap();
    pair("read skin",||{let r=a.influence_set(0,0,0,2).unwrap();(r.joints,r.weights)},||{let r=b.influence_set(0,0,0,2).unwrap();(r.joints,r.weights)});
    x.joints[0][0]=1;y.joints[0][0]=1;
    pair("replace + output",||{let mut p=inlay::Parsed::of(&skin).unwrap();p.replace_influences(0,0,0,std::slice::from_ref(&x)).unwrap();p.to_bytes().unwrap()},||{let mut p=oldinlay::Parsed::of(&skin).unwrap();p.replace_influences(0,0,0,std::slice::from_ref(&y)).unwrap();p.to_bytes().unwrap()});
}
