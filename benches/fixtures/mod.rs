// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use inlay::{Bin, Parsed, bin::ARRAY_BUFFER, Component, Dimensions};
use std::borrow::Cow;
use serde_json::json;

pub fn sample(n: usize, stride: usize) -> Vec<u8> {
    let mut b = Bin::default();
    let v = b.view_f32(n * stride, Some(ARRAY_BUFFER), |out| {
        for (i, row) in out.chunks_mut(stride).enumerate() { row[0] = i as f32; }
    }).unwrap();
    if stride > 3 { b.set_stride(v, stride * 4).unwrap(); }
    let pos = b.accessor(v, Component::F32, Dimensions::Vec3, n, 0).unwrap();
    b.bound(pos, &[0.;3], &[(n-1) as f32,0.,0.]).unwrap();
    let indices = b.indices(n, &(0..n as u32).collect::<Vec<_>>()).unwrap();
    let doc = json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":b.byte_length()}],
        "accessors":b.accessors(),"bufferViews":b.views(),
        "meshes":[{"name":"Sample","primitives":[{"attributes":{"POSITION":pos},"indices":indices}]}]});
    let mut p = Parsed::built(Cow::Owned(doc), b.into_pieces());
    let mut deltas = vec![[0.;3];n];
    for i in (0..n).step_by(13) { deltas[i][0] = -1.; }
    for i in 0..10 { p.append_position_morph(0,&format!("Target{i}"),0.,&deltas).unwrap(); }
    p.to_bytes().unwrap()
}

pub fn primitives(count: usize) -> Vec<u8> {
    let mut b = Bin::default();
    let mut primitives = Vec::new();
    for i in 0..count {
        let id = b.floats(Dimensions::Vec3, 3, |raw| raw[0] = i as f32).unwrap();
        b.bound(id, &[0.;3], &[i as f32,0.,0.]).unwrap();
        primitives.push(json!({"attributes":{"POSITION":id}}));
    }
    let doc = json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":b.byte_length()}],
        "accessors":b.accessors(),"bufferViews":b.views(),"meshes":[{"primitives":primitives}]});
    Parsed::built(Cow::Owned(doc), b.into_pieces()).to_bytes().unwrap()
}

pub fn skin(n:usize) -> Vec<u8> { skinned(n,1,1) }

pub fn skinned(vertices:usize, parts:usize, sets:usize) -> Vec<u8> {
    let n=vertices/parts;
    let mut b=Bin::default();
    let mut primitives=Vec::new();
    let mut weights = vec![0f32;sets*4];
    weights[0]=1.;
    let weights = weights.repeat(n);
    let joints = vec![0;weights.len()];
    for _ in 0..parts {
        let pos=b.floats(Dimensions::Vec3,n, |_| {}).unwrap();
        b.bound(pos,&[0.;3],&[0.;3]).unwrap();
        let mut attrs=serde_json::Map::new();
        attrs.insert("POSITION".into(),json!(pos));
        b.influences(&mut attrs,&joints,&weights,sets*4,inlay::bin::JointWidth::Narrowest).unwrap();
        primitives.push(json!({"attributes":attrs}));
    }
    let doc=json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":b.byte_length()}],
        "accessors":b.accessors(), "bufferViews":b.views(), "nodes":[{"mesh":0,"skin":0},{"children":[2,3]}, {}, {}],
        "skins":[{"joints":[1,2]}],"meshes":[{"primitives":primitives}]});
    Parsed::built(Cow::Owned(doc), b.into_pieces()).to_bytes().unwrap()
}

pub fn finished(count: usize) -> inlay::Glb<'static> {
    let mut b=Bin::default();
    let mut meshes=Vec::new();
    for _ in 0..count {
        let mut part=Bin::default();
        let pos=part.floats(Dimensions::Vec3,3,|p| {p[3]=1.;p[7]=1.;}).unwrap();
        part.bound(pos,&[0.;3],&[1.,1.,0.]).unwrap();
        let mut mesh=json!({"primitives":[{"attributes":{"POSITION":pos}}]});
        b.append_mesh(&mut mesh,part).unwrap();
        meshes.push(mesh);
    }
    b.finish_glb(json!({"asset":{"version":"2.0"},"meshes":meshes})).unwrap()
}

#[allow(dead_code)]
pub fn animated(mode:&str) -> Vec<u8> {
    const KEYS: usize = 1_000;
    const TARGETS: usize = 32;
    let mut b = Bin::default();
    let pos = b.floats(Dimensions::Vec3,3,|_| {}).unwrap();
    b.bound(pos,&[0.;3],&[0.;3]).unwrap();
    let delta = b.morph(3,&[(1,[1.;3])]).unwrap();
    let clock = b.floats(Dimensions::Scalar,KEYS,|rows| {
        for (i,v) in rows.iter_mut().enumerate() { *v=i as f32; }
    }).unwrap();
    b.bound(clock,&[0.],&[(KEYS-1) as f32]).unwrap();
    let rows = KEYS*TARGETS*if mode=="CUBICSPLINE" {3} else {1};
    let values = b.floats(Dimensions::Scalar,rows,|data| {
        for (i,v) in data.iter_mut().enumerate() { *v=(i%TARGETS) as f32; }
    }).unwrap();
    let names = (0..TARGETS).map(|i| format!("Target{i}")).collect::<Vec<_>>();
    let mesh = json!({"extras":{"targetNames":names},"primitives":[{"attributes":{"POSITION":pos},
        "targets":vec![json!({"POSITION":delta});TARGETS]}]});
    let doc = json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":b.byte_length()}],
        "accessors":b.accessors(),"bufferViews":b.views(),"nodes":[{"mesh":0},{"mesh":1}],
        "meshes":[mesh,mesh],"animations":[{"samplers":[{"input":clock,"output":values,"interpolation":mode}],
        "channels":[{"sampler":0,"target":{"node":0,"path":"weights"}},{"sampler":0,"target":{"node":1,"path":"weights"}}]}]});
    Parsed::built(Cow::Owned(doc),b.into_pieces()).to_bytes().unwrap()
}
