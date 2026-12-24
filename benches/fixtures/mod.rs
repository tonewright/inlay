// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use inlay::{Bin, Parsed, bin::{ARRAY_BUFFER, FLOAT}};
use std::borrow::Cow;
use serde_json::json;

pub fn sample(n: usize, stride: usize) -> Vec<u8> {
    let mut b = Bin::default();
    let v = b.view_f32(n * stride, Some(ARRAY_BUFFER), |out| {
        for (i, row) in out.chunks_mut(stride).enumerate() { row[0] = i as f32; }
    });
    if stride > 3 { b.views[v]["byteStride"] = json!(stride * 4); }
    let pos = b.accessor(v, FLOAT, "VEC3", n);
    b.bound(pos, &[0.;3], &[(n-1) as f32,0.,0.]).unwrap();
    let indices = b.indices(n, &(0..n as u32).collect::<Vec<_>>()).unwrap();
    let doc = json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":b.byte_length()}],
        "accessors":b.accessors,"bufferViews":b.views,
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
        let id = b.floats("VEC3", 3, 3, |raw| raw[0] = i as f32);
        b.bound(id, &[0.;3], &[i as f32,0.,0.]).unwrap();
        primitives.push(json!({"attributes":{"POSITION":id}}));
    }
    let doc = json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":b.byte_length()}],
        "accessors":b.accessors,"bufferViews":b.views,"meshes":[{"primitives":primitives}]});
    Parsed::built(Cow::Owned(doc), b.into_pieces()).to_bytes().unwrap()
}
