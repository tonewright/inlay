// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Consumer-facing validation and preservation guarantees.
#[path = "../examples/triangle.rs"]
mod sample;
use inlay::{Bin, Parsed, ReadError, Metadata, bin::JointWidth};
use sample::triangle;
use serde_json::{json, Map};
use std::borrow::Cow;

#[test]
fn metadata_stops_before_bin_and_limits_before_allocation() {
    let bytes = triangle().to_bytes().unwrap();
    let end = inlay::json_chunk(&bytes).unwrap().end;
    let mut cursor = &bytes[..];
    let meta = Metadata::read(&mut cursor, end).unwrap();
    assert_eq!(cursor, &bytes[end..]);
    assert_eq!(meta.meshes[0].primitive_count, 1);
    assert_eq!(meta.nodes[0].skin, Some(0));
    assert_eq!(Metadata::of(&bytes).unwrap().meshes[0].name.as_deref(), Some("Panel"));
    assert!(matches!(Metadata::read(&bytes[..20], 1), Err(ReadError::Limit{ .. })));
    assert!(matches!(Metadata::read(&bytes[..end-1], end), Err(ReadError::Io(_))));
}

#[test]
fn pairs_palettes_triangles_and_morphs_survive_reopening() {
    let bytes = triangle().to_bytes().unwrap();
    let mut p = Parsed::validated(&bytes).unwrap();
    let i = p.mesh_index("Panel").unwrap();
    assert_eq!(p.instances(i).collect::<Vec<_>>(), [0]);
    assert_eq!(p.triangle_indices(i, 0).unwrap(), [0, 1, 2]);
    let set = p.influence_set(i, 0, 0, 1).unwrap();
    assert_eq!(set.joints, [[0; 4]; 3]);
    assert_eq!(set.weights, [[1., 0., 0., 0.]; 3]);
    assert_eq!(p.inverse_bind_matrices(0).unwrap().unwrap()[0][15], 1.);
    assert_eq!(p.append_position_morph(i, "A", 0., &[[0.; 3]; 3]).unwrap(), 0);
    assert_eq!(p.to_bytes().unwrap(), bytes);
    let moves = [[0.; 3], [0.1, 0., 0.], [0.; 3]];
    assert_eq!(p.append_position_morph(i, "A", -0.5, &moves).unwrap(), 1);
    let one = p.to_bytes().unwrap();
    assert!(p.append_position_morph(i, "A", 0., &moves).is_err());
    assert!(p.append_position_morph(i, "B", f32::NAN, &moves).is_err());
    assert!(p.append_position_morph(i, "B", 0., &moves[..2]).is_err());
    assert_eq!(p.to_bytes().unwrap(), one);
    p.append_position_morph(i, "B", 0.2, &moves).unwrap();
    let out = p.to_bytes().unwrap();
    let p = Parsed::validated(&out).unwrap();
    assert_eq!(p.target_names(i).unwrap().unwrap(), ["A", "B"]);
    assert_eq!(p.document()["accessors"][5]["max"][0], json!(0.1f32));
    let a = p.morph_positions(i, 0, 1).unwrap();
    assert_eq!(a.moved(|i, d| Some((i, d))).unwrap(), [(1, moves[1])]);
    assert_eq!(a.values().unwrap(), moves.concat());
    assert!(a.is_sparse() && !a.has_base());
    assert_eq!(p.attribute(0, 0, "POSITION").unwrap().stride(), 12);
    assert_eq!(&p.bin().whole()[..bytes.len()-inlay::json_chunk(&bytes).unwrap().end-8], &*Parsed::of(&bytes).unwrap().bin().whole());
}

#[test]
fn reject_invalid_indices_weights_and_layouts_even_when_unused() {
    for (path, bad) in [
        ("/meshes/0/primitives/0/attributes/POSITION", json!(65535)),
        ("/meshes/0/primitives/0/attributes/WEIGHTS_0", json!(1)),
        ("/meshes/0/primitives/0/indices", json!(0)),
        ("/meshes/0/primitives/0/attributes/JOINTS_0", json!(0)),
        ("/accessors/0/min", json!([])), ("/accessors/4/count", json!(2)),
        ("/bufferViews/1/byteLength", json!(2)), ("/skins/0/joints/0", json!(9)),
        ("/nodes/0/mesh", json!(2)), ("/scenes/0/nodes/0", json!(55)),
    ] {
        let mut p = triangle();
        *p.document_mut().pointer_mut(path).unwrap() = bad;
        assert!(p.validate().is_err(), "{path}");
    }
    let mut p = triangle();
    p.document_mut()["accessors"].as_array_mut().unwrap().push(json!({"bufferView": 30, "type":"SCALAR", "componentType": 5126, "count": 3 }));
    assert!(p.validate_storage().is_err());
    let mut p = triangle();
    p.document_mut()["nodes"][1]["children"] = json!([1]);
    assert!(p.validate().is_err());
    for (view, raw) in [(1, vec![2]), (2, 1.2f32.to_le_bytes().to_vec()), (3, vec![3]), (4, f32::NAN.to_le_bytes().to_vec())] {
        let mut bytes = triangle().to_bytes().unwrap();
        let start = inlay::json_chunk(&bytes).unwrap().end+8+
            triangle().document()["bufferViews"][view]["byteOffset"].as_u64().unwrap() as usize;
        bytes[start..start+raw.len()].copy_from_slice(&raw);
        assert!(Parsed::validated(&bytes).is_err(), "view {view}");
    }
}

#[test]
fn sparse_length_is_independent_of_storage_and_dense_output_is_bounded() {
    let mut b = Bin::default();
    let id = b.morph(4096, &[(123, [1.; 3])]).unwrap();
    let doc = json!({"asset": {"version":"2.0"}, "buffers": [{"byteLength": 16 }], "bufferViews": b.views(), "accessors": b.accessors() });
    let p = Parsed::built(Cow::Owned(doc), b.into_pieces());
    p.validate().unwrap();
    let a = p.accessor(id).unwrap();
    assert!(matches!(a.values_with_limit(16), Err(ReadError::Limit{ .. })));
    let mut one = [[0.; 3]];
    a.floats(123..124, &mut one).unwrap();
    assert_eq!(one, [[1.; 3]]);
    assert_eq!(a.values().unwrap().len(), 4096*3);
}

#[test]
fn builders_never_narrow_bad_corners_or_partial_skin_data() {
    let mut b = Bin::default();
    for corners in [[0, 1, 65538], [0, 1, 3]] { assert!(b.indices(3, &corners).is_err()); }
    for pair in [[3, 2], [3, 3], [2, 4]] {
        assert!(b.morph(4, &[(pair[0], [1.; 3]), (pair[1], [2.; 3])]).is_err());
    }
    assert!(b.morph(4, &[(0, [f32::NAN; 3])]).is_err());
    let mut attrs = Map::new();
    for weights in [vec![0.; 4], vec![0.5; 4], vec![1.; 3], vec![f32::NAN; 4]] {
        assert!(b.influences(&mut attrs, &[0; 4], &weights, 4, JointWidth::Shorts).is_err());
    }
    assert_eq!((b.views().len(), b.accessors().len(), attrs.len(), b.byte_length()), (0, 0, 0, 0));
    let narrow = b.indices(65535, &[0, 1, 65534]).unwrap();
    let wide = b.indices(65536, &[0, 1, 65535]).unwrap();
    assert_eq!(b.accessors()[narrow]["componentType"], 5123);
    assert_eq!(b.accessors()[wide]["componentType"], 5125);
}

#[test]
fn three_corners_form_a_strip_or_fan_but_only_triangles_are_read_as_a_list() {
    let mut p = triangle();
    for mode in 0..=7 {
        p.document_mut()["meshes"][0]["primitives"][0]["mode"] = json!(mode);
        assert_eq!(p.validate().is_ok(), !matches!(mode, 1 | 7), "mode {mode}");
        assert_eq!(p.triangle_indices(0,0).is_ok(), mode == 4, "mode {mode}");
    }
}

#[test]
fn float_vertex_ids_use_the_full_unsigned_24_bit_range() {
    let p = sample::build(Some([0., 16_777_215., 0.])).unwrap();
    assert_eq!(p.vertex_ids(0,0,"_VERTEX_ID").unwrap(), [0, 16_777_215, 0]);
    for bad in [-1., 0.5, 16_777_216.] {
        let p = sample::build(Some([0., bad, 0.])).unwrap();
        assert!(p.vertex_ids(0,0,"_VERTEX_ID").is_err());
    }
}

#[test]
fn bad_sparse_indices_are_rejected_on_input() {
    for pair in [[3u32, 2], [3, 3], [2, 4]] {
        let mut bin = Bin::default();
        bin.morph(4, &[(0, [1.; 3]), (1, [2.; 3])]).unwrap();
        let mut bytes = bin.pieces().flatten().copied().collect::<Vec<_>>();
        bytes[..8].copy_from_slice(bytemuck::cast_slice(&pair));
        let doc = json!({"accessors": bin.accessors(), "bufferViews": bin.views() });
        assert!(inlay::Accessor::of(&doc, &bytes, 0).is_err());
    }
}

#[test]
fn scene_links_preserve_local_transform_overrides_and_storage_order() {
    let mut p = triangle();
    p.append_position_morph(0, "A", -0.5, &[[1.; 3]; 3]).unwrap();
    let d = p.document_mut();
    d["nodes"][0]["translation"] = json!([1., 2., 3.]);
    d["nodes"][0]["weights"] = json!([0.75]);
    d["nodes"][1]["matrix"] = json!([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 2, 3, 4, 1]);
    d["nodes"][1]["children"] = json!([0]);
    d["scenes"][0]["nodes"] = json!([1]);
    p.validate().unwrap();
    let nodes = p.nodes().unwrap();
    assert_eq!(nodes[0].parent, Some(1));
    assert_eq!(nodes[0].mesh, Some(0));
    assert_eq!(nodes[0].weights, Some(vec![0.75]));
    assert_eq!(nodes[1].name, Some("Root"));
    assert!(matches!(nodes[0].transform, inlay::Transform::Trs { translation: [1., 2., 3.], .. }));
    assert!(matches!(nodes[1].transform, inlay::Transform::Matrix(m) if m[12] == 2.));
    assert_eq!(p.mesh_names().unwrap(), [Some("Panel")]);
    assert_eq!(p.mesh_weights(0).unwrap(), Some(vec![-0.5]));
    assert_eq!(p.skin_joints(0).unwrap(), [1]);
    assert!(!p.has_animations().unwrap());
    let prim = p.primitives(0).unwrap()[0];
    assert_eq!((prim.mode, prim.stride, prim.vertices, prim.indices, prim.targets), (4, 12, 3, Some(3), 1));
    assert_eq!(p.attribute_f32::<3>(0, 0, "POSITION").unwrap(), p.positions(0).unwrap());
    assert!(p.attribute_f32::<2>(0, 0, "POSITION").is_err());
    assert!(p.append_position_morph(0, "B", 1., &[[1.; 3]; 3]).is_err());
    p.document_mut()["nodes"][1]["rotation"] = json!([0, 0, 0, 1]);
    assert!(p.nodes().is_err());
}

#[test]
fn sparse_windows_compose_without_dropping_boundary_indices() {
    let mut b = Bin::default();
    let n = 2051;
    let moved: Vec<_> = (0..n as u32).step_by(3).map(|i| (i, [i as f32, 1., 2.])).collect();
    b.morph(n, &moved).unwrap();
    let doc = json!({"asset": {"version":"2.0"}, "buffers": [{"byteLength": b.byte_length() }],
        "bufferViews": b.views(), "accessors": b.accessors() });
    let p = Parsed::built(Cow::Owned(doc), b.into_pieces());
    let a = p.accessor(0).unwrap();
    for width in [1, 3, 7, 256, 1024, 2051] {
        let mut rows = vec![[9.; 3]; n];
        for (i, chunk) in rows.chunks_mut(width).enumerate() {
            a.floats(i*width..i*width+chunk.len(), chunk).unwrap();
        }
        for (i, row) in rows.iter().enumerate() {
            assert_eq!(*row, if i%3 == 0 { [i as f32, 1., 2.] } else { [0.; 3] });
        }
    }
}

#[test]
fn malformed_references_name_the_failing_attribute() {
    let mut p = triangle();
    p.document_mut()["meshes"][0]["primitives"][0]["attributes"]["POSITION"] = json!(99);
    assert!(matches!(p.validate(), Err(ReadError::Invalid{ path, .. })
        if path == "/meshes/0/primitives/0/attributes/POSITION"));
}

#[test]
fn normalized_skin_lanes_preserve_integer_precision_and_authored_sums() {
    for component in [5121, 5123] {
        let mut p = triangle();
        let a = &mut p.document_mut()["accessors"][2];
        a["normalized"] = json!(true);
        a["componentType"] = json!(component);
        let mut bytes = p.to_bytes().unwrap();
        let start = inlay::json_chunk(&bytes).unwrap().end + 8
            + p.document()["bufferViews"][2]["byteOffset"].as_u64().unwrap() as usize;
        let (raw, expected) = if component == 5121 {
            (vec![64, 128, 0, 0], [64./255., 128./255., 0., 0.])
        } else {
            (vec![0, 64, 0, 128, 0, 0, 0, 0], [16384./65535., 32768./65535., 0., 0.])
        };
        bytes[start..start + raw.len()*3].copy_from_slice(&raw.repeat(3));
        let p = Parsed::validated(&bytes).unwrap();
        let weights = p.accessor(2).unwrap();
        let mut out = [[0.;5];2];
        let joints = p.accessor(1).unwrap();
        let mut ids = [[99;4];2];
        let mut rows = [[-1.;4];2];
        assert!(joints.gather_influences(&weights,&[2,3],&mut ids,&mut rows).is_err());
        assert!(joints.gather_influences(&weights,&[2,0],&mut ids,&mut rows[..1]).is_err());
        assert!(weights.gather_influences(&weights,&[2,0],&mut ids,&mut rows).is_err());
        assert_eq!((ids,rows),([[99;4];2],[[-1.;4];2]));
        joints.gather_influences(&weights,&[2,0],&mut ids,&mut rows).unwrap();
        assert_eq!((ids,rows),([[0;4];2],[expected;2]));
        weights.gather_floats(&[2,0],&mut out).unwrap();
        assert_eq!(&out[0][..4],expected);
        assert_eq!(out[1][4],0.);
        let saved = out;
        assert!(weights.gather_floats(&[1,3],&mut out).is_err());
        assert!(weights.gather_floats(&[],&mut out).is_err());
        assert_eq!(out,saved);
        assert_eq!(p.influence_set(0, 0, 0, 1).unwrap().weights, [expected; 3]);
    }
}

#[test]
fn appending_to_borrowed_storage_keeps_the_original_prefix_and_missing_defaults() {
    let source = triangle().to_bytes().unwrap();
    let mut p = Parsed::validated(&source).unwrap();
    let prefix = p.bin().at(0..12).unwrap().as_ptr();
    p.append_position_morph(0, "A", 0., &[[1.; 3]; 3]).unwrap();
    p.document_mut()["meshes"][0].as_object_mut().unwrap().remove("weights");
    p.append_position_morph(0, "B", -0.25, &[[1.; 3]; 3]).unwrap();
    assert_eq!(prefix, p.bin().at(0..12).unwrap().as_ptr());
    assert_eq!(p.mesh_weights(0).unwrap().unwrap(), [0., -0.25]);
    let mut bytes = Vec::new();
    p.write_to(&mut bytes).unwrap();
    assert_eq!(bytes, p.to_bytes().unwrap());
    assert_eq!(Parsed::validated(&bytes).unwrap().target_names(0).unwrap().unwrap(), ["A", "B"]);
}

#[test]
fn indexed_readers_agree_on_geometry_and_refuse_invalid_records() {
    use inlay::GeometryReader;
    let bytes = triangle().to_bytes().unwrap();
    let fast = GeometryReader::of(&bytes).unwrap();
    assert_eq!(fast.mesh_names().collect::<Vec<_>>(), [Some("Panel")]);
    assert_eq!(fast.triangle_indices(0,0).unwrap(), [0,1,2]);
    assert!(fast.attribute(0,0,"TEXCOORD_0").is_err());
    assert!(fast.morph_positions(0,0,0).is_err());
    assert!(fast.positions(9).is_err());
    for (path, bad) in [
        ("/accessors/0", json!([3,"VEC3",5126,false,0])),
        ("/accessors/0/bufferView", json!(null)),
        ("/accessors/0/type", json!("VEC2")),
        ("/accessors/0/componentType", json!(5123)),
        ("/bufferViews/0", json!([0,0,36])),
    ] {
        let mut p = triangle();
        *p.document_mut().pointer_mut(path).unwrap() = bad;
        let bytes = p.to_bytes().unwrap();
        assert!(p.positions(0).is_err(), "{path}");
        assert!(GeometryReader::of(&bytes).and_then(|r| r.positions(0)).is_err(), "{path}");
    }
    let mut p = triangle();
    p.document_mut()["accessors"][0]["byteOffset"] = json!(1);
    p.document_mut()["bufferViews"][0]["byteLength"] = json!(37);
    let bytes = p.to_bytes().unwrap();
    assert!(GeometryReader::of(&bytes).unwrap().positions(0).is_err());
    assert!(p.positions(0).is_err());
    let mut p = triangle();
    p.document_mut()["meshes"][0]["primitives"][0]["mode"] = json!(null);
    let bytes = p.to_bytes().unwrap();
    assert!(p.triangle_indices(0,0).is_err());
    assert!(GeometryReader::of(&bytes).and_then(|r| r.triangle_indices(0,0)).is_err());
}
