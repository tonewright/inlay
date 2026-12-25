// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Optional checks using independently produced binary files.

use inlay::{GeometryReader, Metadata, Parsed};
use std::path::Path;

fn compare(bytes: &[u8]) {
    let model = Parsed::validated(bytes).unwrap();
    let fast = GeometryReader::of(bytes).unwrap();
    let meta = Metadata::of(bytes).unwrap();
    let gltf::Gltf { document: doc, blob } = gltf::Gltf::from_slice_without_validation(bytes).unwrap();
    let names = doc.meshes().map(|m| m.name()).collect::<Vec<_>>();
    assert_eq!(names, model.mesh_names().unwrap());
    assert!(fast.mesh_names().eq(names.iter().copied()));
    assert!(meta.meshes.iter().map(|m| m.name.as_deref()).eq(names.iter().copied()));
    assert_eq!(model.to_bytes().unwrap(), bytes);
    let nodes = model.nodes().unwrap();
    assert_eq!(nodes.len(), doc.nodes().len());
    for (n, other) in nodes.iter().zip(doc.nodes()) {
        assert_eq!(n.name, other.name());
        assert_eq!(n.mesh, other.mesh().map(|m| m.index()));
        assert_eq!(n.skin, other.skin().map(|s| s.index()));
        for child in other.children() { assert_eq!(nodes[child.index()].parent, Some(n.index)); }
    }
    for skin in doc.skins() {
        assert!(skin.joints().map(|n| n.index()).eq(model.skin_joints(skin.index()).unwrap()));
        if let Some(binds) = skin.reader(|_| blob.as_deref()).read_inverse_bind_matrices() {
            let actual = model.inverse_bind_matrices(skin.index()).unwrap().unwrap();
            assert!(binds.map(|m| m.concat()).eq(actual));
        }
    }
    for mesh in doc.meshes() {
        let i = mesh.index();
        let mut positions = Vec::new();
        for (j, p) in mesh.primitives().enumerate() {
            let reader = p.reader(|_| blob.as_deref());
            positions.extend(reader.read_positions().unwrap());
            if let Some(indices) = reader.read_indices() && p.mode() == gltf::mesh::Mode::Triangles {
                let indices = indices.into_u32().collect::<Vec<_>>();
                assert_eq!(indices, model.triangle_indices(i, j).unwrap());
                assert_eq!(indices, fast.triangle_indices(i, j).unwrap());
            }
            if let Some(uv) = reader.read_tex_coords(0) {
                let ours = model.attribute_f32::<2>(i, j, "TEXCOORD_0").unwrap();
                assert!(uv.into_f32().eq(ours));
            }
        }
        assert_eq!(positions, model.positions(i).unwrap());
        assert_eq!(positions, fast.positions(i).unwrap());
        if model.check_position_edit(i).is_ok() {
            assert_eq!(Parsed::of(bytes).unwrap().positions_to_bytes(i, &positions).unwrap(), bytes);
        }
    }
}

#[test]
#[ignore = "fetch the pinned samples with python tools/corpus.py"]
fn khronos() {
    for line in include_str!("../../corpus.sha256").lines() {
        let name = line.split_whitespace().nth(1).unwrap();
        println!("{name}");
        compare(&std::fs::read(Path::new("../../target/corpus").join(name)).unwrap());
    }
}

#[test]
#[ignore = "run via tools/blender.py"]
fn blender() {
    let dir = std::path::PathBuf::from(std::env::var_os("INLAY_BLENDER_TEST").unwrap());
    let bytes = std::fs::read(dir.join("source.glb")).unwrap();
    compare(&bytes);
    let model = Parsed::validated(&bytes).unwrap();
    let mut points = model.positions(0).unwrap();
    assert_eq!(points.len(), 3);
    for p in &mut points { p[0] += 0.25; }
    let edited = model.positions_to_bytes(0, &points).unwrap();
    compare(&edited);
    assert_eq!(Parsed::validated(&edited).unwrap().positions(0).unwrap(), points);
    std::fs::write(dir.join("edited.glb"), edited).unwrap();
}
