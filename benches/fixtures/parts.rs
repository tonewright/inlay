// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use inlay::{Bin, Dimensions, Glb};
use serde_json::json;

pub fn model(parts: usize, seg: bool) -> Glb<'static> {
    let mut b = Bin::default();
    let mut ps = Vec::new();
    for _ in 0..parts {
        let mut local = Bin::default();
        let dst = if seg { &mut local } else { &mut b };
        let pos = dst
            .floats(Dimensions::Vec3, 60000 / parts, |x| {
                for p in x.chunks_mut(9) {
                    p[3] = 1.;
                    p[7] = 1.;
                }
            })
            .unwrap();
        dst.bound(pos, &[0.; 3], &[1., 1., 0.]).unwrap();
        let i = if seg { b.append(local).unwrap() } else { pos };
        ps.push(json!({"attributes":{"POSITION":i}}));
    }
    b.finish_glb(
        json!({"asset":{"version":"2.0"},"meshes":[{"primitives":ps}],"nodes":[{"mesh":0}]}),
    )
    .unwrap()
}

#[allow(dead_code)]
pub fn move_all(rows:&mut [[f32;3]]) {
    for row in rows { row[2]=0.5; }
}
