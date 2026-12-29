// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Measure fixed-size geometry across primitive and piece counts.

#[path="fixtures/parts.rs"]
mod parts;
use parts::model;
#[allow(dead_code)]
mod fixtures;
use inlay::{MorphIndices, Parsed};
use serde_json::json;
use std::{hint::black_box, time::Instant};

fn time<T>(mut f: impl FnMut() -> T) -> f64 {
    black_box(f());
    let mut batch = [0.; 7];
    for t in &mut batch {
        let start = Instant::now();
        let mut n = 0;
        loop {
            black_box(f());
            n += 1;
            if start.elapsed().as_millis() >= 12 {
                break;
            }
        }
        *t = start.elapsed().as_secs_f64() * 1e6 / (n as f64);
    }
    batch.sort_by(f64::total_cmp);
    batch[3]
}

fn morph(n: usize) {
    let f = model(1, false);
    let mut v = vec![];
    f.write_to(&mut v).unwrap();
    let keys: Vec<_> = (0..n).map(|k| (format!("key{k}"), [(k as u32, [1.,0.,0.])])).collect();
    let run = |batch| {
        let mut p = Parsed::of(&v).unwrap();
        let inputs = keys.iter().map(|(key, rows)| (key.as_str(), 0., &rows[..]));
        let begin = Instant::now();
        if batch {
            p.append_sparse_morphs(0, inputs, MorphIndices::U32).unwrap();
        } else {
            for (name, weight, rows) in inputs {
                p.append_sparse_morph(0, name, weight, rows, MorphIndices::U32).unwrap();
            }
        }
        let us = begin.elapsed().as_secs_f64() * 1e6;
        black_box(&p);
        (p, us)
    };
    let (one, _) = run(false);
    one.validate().unwrap();
    assert_eq!(one.to_bytes().unwrap(),run(true).0.to_bytes().unwrap());
    let mut singles = [0.; 7];
    let mut batches = [0.; 7];
    for i in 0..7 {
        for batch in [i % 2 == 0, i % 2 == 1] {
            let time = run(batch).1;
            if batch { batches[i] = time; } else { singles[i] = time; }
        }
    }
    singles.sort_by(f64::total_cmp);
    batches.sort_by(f64::total_cmp);
    println!("morphs {n} single_us {:.2} batch_us {:.2}", singles[3], batches[3]);
}

fn skin(parts:usize, count:usize) {
    use inlay::JointPolicy::Preserve;
    let file=fixtures::skinned(60_000,parts,count);
    let p=Parsed::validated(&file).unwrap();
    let sets:Vec<Vec<_>>=(0..parts).map(|i| (0..count).map(|s| {
        let mut set=p.influence_set(0,i,s,2).unwrap();
        for row in &mut set.joints { row[0]=1; }
        set
    }).collect()).collect();
    let separate=|| {
        let mut p=Parsed::of(&file).unwrap();
        for (i,s) in sets.iter().enumerate() { p.replace_influences(0,i,0,s).unwrap(); }
        p.to_bytes().unwrap()
    };
    let batch=|| {
        let mut p=Parsed::of(&file).unwrap();
        p.replace_mesh_influences(0,0,&sets,Preserve).unwrap();
        p.to_bytes().unwrap()
    };
    let direct=|| Parsed::of(&file).unwrap().mesh_influences_to_bytes(0,0,&sets,Preserve).unwrap();
    let expected=separate();
    assert_eq!(batch(),expected);
    assert_eq!(direct(),expected);
    Parsed::validated(&expected).unwrap();
    let pre=time(|| p.check_skin_edit(0,0).unwrap());
    println!("skin,{parts},{count},{pre:.2},{:.2},{:.2},{:.2}",time(separate),time(batch),time(direct));
}

fn selection() {
    let file = fixtures::skin(60_000);
    let p = Parsed::validated(&file).unwrap();
    let primitive = &p.triangles(0).unwrap()[0];
    let j = primitive.attribute("JOINTS_0").unwrap().unwrap();
    let w = primitive.attribute("WEIGHTS_0").unwrap().unwrap();
    let morph = fixtures::sample(60_000,3);
    let source = Parsed::of(&morph).unwrap();
    let a = source.accessor(2).unwrap();
    let all = a.values().unwrap();
    let columns = p.influence_set(0,0,0,2).unwrap();
    println!("selection,rows,full_skin_us,gather_skin_us,gather_sparse_us");
    for selected in [(0..60_000).collect::<Vec<u32>>(), (0..60_000).step_by(4).collect(),
        (0..60_000).step_by(8).flat_map(|i| [i,i]).collect(), (0..60_000).step_by(4).rev().collect()] {
        let n = selected.len();
        let mut ids = vec![[0;4];n];
        let mut weights = vec![[0.;4];n];
        let mut moved = vec![[0.;3];n];
        let full = time(|| {
            let mut x = vec![[0;4];j.count()];
            let mut y = vec![[0.;4];w.count()];
            j.influence_rows(&w,0..j.count(),&mut x,&mut y).unwrap();
            for (i,&id) in selected.iter().enumerate() {
                ids[i]=x[id as usize];
                weights[i]=y[id as usize];
            }
            black_box((&ids,&weights));
        });
        let gather = time(|| {
            j.gather_influences(&w,black_box(&selected),&mut ids,&mut weights).unwrap();
            black_box((&ids,&weights));
        });
        let sparse = time(|| {
            a.gather_floats(black_box(&selected),&mut moved).unwrap();
            black_box(&moved);
        });
        for (i,&id) in selected.iter().enumerate() {
            let k=id as usize;
            assert_eq!(ids[i],columns.joints[k].map(u32::from));
            assert_eq!(weights[i],columns.weights[k]);
            assert_eq!(moved[i],all[k*3..][..3]);
        }
        let order = if !selected.is_sorted() {"reverse"} else if selected[0]==selected[1] {"repeated"} else {"sorted"};
        println!("{order},{n},{full:.2},{gather:.2},{sparse:.2}");
    }
}

fn animation() {
    for mode in ["LINEAR","CUBICSPLINE"] {
        let source = fixtures::animated(mode);
        for shared in [true,false] {
            let left = [(1,"B"),(0,"A")];
            let right = [(0,"A")];
            let edits = [inlay::MorphRemap {mesh:0,keep:&left},
                inlay::MorphRemap {mesh:1,keep:if shared {&left} else {&right}}];
            let run = || {
                let mut p = Parsed::of(&source).unwrap();
                p.remap_animated_morph_targets(&edits).unwrap();
                p
            };
            let output = run();
            output.validate().unwrap();
            output.validate_references().unwrap();
            let channels = &output.document()["animations"][0]["channels"];
            assert_eq!(channels[0]["sampler"]==channels[1]["sampler"],shared);
            println!("remap,{mode},shared={shared},{:.2} us",time(run));
        }
    }
}

fn main() {
    selection();
    animation();
    println!("prims,bin_runs,read_us,validate_us,preflight_us,write_us,one_mesh_preflight_us");
    for n in [1, 10, 50, 100, 200, 400] {
        let mut expected = vec![];
        for seg in [false, true] {
            let f = model(n, seg);
            let _ = f.size().unwrap();
            let p = f.parsed();
            let runs = p.bin().runs().filter(|x| !x.is_empty()).count();
            let mut rows = p.positions(0).unwrap();
            assert_eq!(rows.len(), 60000);
            rows[0][0] = 0.5;
            let write = || f.parsed().positions_to_bytes(0, &rows).unwrap();
            let out = write();
            let check = Parsed::of(&out).unwrap();
            assert_eq!(check.positions(0).unwrap(), rows);
            check.validate().unwrap();
            if seg {
                assert_eq!(out, expected)
            } else {
                expected = out
            }
            let rd = time(|| p.positions(0).unwrap());
            let val = time(|| p.validate().unwrap());
            let pre = time(|| p.check_position_edit(0).unwrap());
            let wr = time(write);
            // Control: keep the same accessors, views and vertices. Give each primitive its own mesh.
            let mut many = f.parsed();
            let ps = many.document_mut()["meshes"][0]["primitives"].take();
            many.document_mut()["meshes"] = ps
                .as_array()
                .unwrap()
                .iter()
                .map(|p| json!({"primitives":[p]}))
                .collect();
            many.document_mut()["nodes"] = (0..n).map(|id| json!({"mesh":id})).collect();
            many.validate().unwrap();
            let single = time(|| many.check_position_edit(0).unwrap());
            println!("{n},{runs},{rd:.2},{val:.2},{pre:.2},{wr:.2},{single:.2}");
        }
    }
    for n in [10, 100, 200, 400] { morph(n); }
    println!("skin,primitives,sets,preflight_us,separate_us,batch_us,direct_us");
    for n in [1,10,50,100,200,400] { skin(n,1); }
    for n in [1,100,400] { skin(n,2); }
}
