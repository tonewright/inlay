// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

#[path="../../../tests/cases/mod.rs"]
mod cases;

#[test]
fn positions_and_sparse_deltas_match_gltf() {
    cases::generated(|seed, bytes, data, appended, delta| {
        let glb = gltf::binary::Glb::from_slice(bytes).unwrap();
        let typed = gltf::Document::from_json(serde_json::from_slice(&glb.json).unwrap()).unwrap();
        let primitive = typed.meshes().next().unwrap().primitives().next().unwrap();
        let native = primitive.reader(|_| glb.bin.as_deref()).read_positions().unwrap().collect::<Vec<_>>();
        assert_eq!(native, data, "seed {seed}");
        let glb = gltf::binary::Glb::from_slice(appended).unwrap();
        let typed = gltf::Document::from_json(serde_json::from_slice(&glb.json).unwrap()).unwrap();
        let target = typed.meshes().next().unwrap().primitives().next().unwrap().morph_targets().next().unwrap();
        let expected = gltf::accessor::Iter::<[f32;3]>::new(target.positions().unwrap(), |_| glb.bin.as_deref())
            .unwrap().collect::<Vec<_>>();
        assert_eq!(expected, delta, "sparse seed {seed}");
    });
}

#[test]
fn padding_matches_gltf() {
    use inlay::glb;
    for json_pad in 0..4 {
        let doc = format!(r#"{{"asset":{{"version":"2.0"}}}}{}"#, " ".repeat(json_pad));
        for n in 0..9 {
            let bin = &b"abcdefgh"[..n];
            let mut reference = Vec::new();
            glb::write(&mut reference, &doc, n, bin.chunks(3)).unwrap();
            let native = gltf::binary::Glb::from_slice(&reference).unwrap();
            assert_eq!(native.to_vec().unwrap(), reference);
        }
    }
}
