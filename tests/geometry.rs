// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Synthetic geometry, byte preservation and malformed input.

use inlay::{Bin, Parsed, bin::ARRAY_BUFFER, Component, Dimensions, glb};
use serde_json::{Value, json};
use std::borrow::Cow;

fn make() -> Parsed<'static> {
    let mut bin = Bin::default();
    let mut primitives = Vec::new();
    for piece in 0..2 {
        let v = bin.view_f32(3 * 4, Some(ARRAY_BUFFER), |out|
            out.copy_from_slice(&[0.,0.,0.,9., 1.,0.,0.,8., 0.,1.,0.,7.])).unwrap();
        bin.set_stride(v, 16).unwrap();
        let pos = bin.accessor(v, Component::F32, Dimensions::Vec3, 3, 0).unwrap();
        bin.bound(pos, &[0.;3], &[1.,1.,0.]).unwrap();
        let attr = bin.accessor(v, Component::F32, Dimensions::Scalar, 3, 12).unwrap();
        let id = if piece == 0 {
            bin.floats(Dimensions::Vec4, 3, |out| out.copy_from_slice(&[42.,0.,0.,0., 4.,0.,0.,0., 42.,0.,0.,0.])).unwrap()
        } else {
            let at = bin.view_u32(3, Some(ARRAY_BUFFER), |out| out.copy_from_slice(&[33, 2, 1])).unwrap();
            bin.accessor(at, Component::U32, Dimensions::Scalar, 3, 0).unwrap()
        };
        let idx = bin.indices(3, &[0,1,2]).unwrap();
        let morph = bin.morph(3, &[(1, [0.1, 0.2, 0.3])]).unwrap();
        primitives.push(json!({"attributes":{"POSITION":pos, "_ID":id,"_SAMPLE":attr},
            "indices":idx,"targets":[{"POSITION":morph}]}));
    }
    let doc = json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":bin.byte_length()}],
        "accessors":bin.accessors(), "bufferViews":bin.views(), "nodes":[{"mesh":0,"name":"Node"}],
        "meshes":[{"name":"Mesh","primitives":primitives,"extras":{"team":{"tag":"kept"}}}]});
    Parsed::built(Cow::Owned(doc), bin.into_pieces())
}

#[test]
fn round_trip_is_exact_even_for_noncanonical_json() {
    let mut file = vec![];
    let doc = r#"{ "asset": { "version": "2.0" } }"#;
    glb::write(&mut file, doc, 0, std::iter::empty()).unwrap();
    let p = Parsed::of(&file).unwrap();
    assert!(p.bin().is_empty());
    assert_eq!(p.to_bytes().unwrap(),file);
    assert!(glb::write(&mut vec![], doc, 8, [&[1;4][..]].into_iter()).is_err());
    assert!(glb::length(usize::MAX, 1).is_err());
}

#[test]
fn edits_preserve_custom_lanes_identity_morphs_and_the_other_primitive() {
    let file = make().to_bytes().unwrap();
    let p = Parsed::of(&file).unwrap();
    let fast = inlay::GeometryReader::of(&file).unwrap();
    assert_eq!(fast.positions(0).unwrap(), p.positions(0).unwrap());
    assert_eq!(fast.attribute(0,1,"_ID").unwrap().values().unwrap(), [33.,2.,1.]);
    let before = p.bin().whole().into_owned();
    let mut points = p.positions(0).unwrap();
    assert_eq!(points.len(),6);
    points[0][0] = -0.5;
    let out = p.with_positions(0,&points).unwrap().to_bytes().unwrap();
    let result = Parsed::of(&out).unwrap();
    assert_eq!(result.positions(0).unwrap(),points);
    assert_eq!(&result.bin().whole()[4..], &before[4..]);
    assert_eq!(result.vertex_ids(0,0,"_ID").unwrap(),[42,4,42]);
    assert_eq!(result.vertex_ids(0,1,"_ID").unwrap(),[33,2,1]);
    assert_eq!(result.attribute(0,0,"_SAMPLE").unwrap().values().unwrap(),[9.,8.,7.]);
    assert_eq!(result.document()["meshes"][0]["extras"]["team"]["tag"],"kept");
    assert_eq!(result.document()["accessors"][0]["min"][0],-0.5);
    assert_eq!(result.accessor(4).unwrap().values().unwrap(),[0.,0.,0.,0.1,0.2,0.3,0.,0.,0.]);
}

#[test]
fn unchanged_extrema_keep_json_and_no_op_keeps_every_byte() {
    let bytes = make().to_bytes().unwrap();
    let p = Parsed::of(&bytes).unwrap();
    let mut points = p.positions(0).unwrap();
    let p = p.with_positions(0,&points).unwrap();
    assert_eq!(p.to_bytes().unwrap(),bytes);
    points[0][0] = 0.25;
    let out = p.with_positions(0,&points).unwrap().to_bytes().unwrap();
    let range = inlay::json_chunk(&bytes).unwrap();
    assert_eq!(out[range.clone()],bytes[range]);
    assert_eq!(Parsed::of(&out).unwrap().positions(0).unwrap(),points);
}

#[test]
fn rejects_aliases_even_outside_the_selected_primitive() {
    for (path,value) in [
        ("/meshes/0/primitives/1/targets/0/POSITION",json!(0)),
        ("/meshes/0/primitives/1/attributes/_SAMPLE",json!(0)),
        ("/accessors/1/byteOffset",json!(8)),
        ("/bufferViews/1/byteOffset",json!(0)),
        ("/accessors/4/sparse/values/bufferView",json!(0)),
    ] {
        let mut p = make();
        *p.document_mut().pointer_mut(path).unwrap() = value;
        assert!(p.check_position_edit(0).is_err(),"{path}");
    }
    for (name, value) in [
        ("skins",json!([{"inverseBindMatrices":0}])),
        ("images",json!([{"bufferView":0}])),
        ("animations",json!([{"samplers":[{"input":0}]}])),
        ("extensionsUsed",json!(["UNHANDLED_geometry"])),
    ] {
        let mut p = make();
        p.document_mut()[name] = value;
        assert!(p.check_position_edit(0).is_err(),"{name}");
    }
}

#[test]
fn rejects_invalid_layouts_and_data() {
    for (path,bad) in [
        ("/bufferViews/0/byteStride",json!(8)),
        ("/bufferViews/0/byteLength",json!(36)),
        ("/accessors/0/count",json!(u64::MAX)),
        ("/bufferViews/0/byteOffset",json!(-1)),

    ] {
        let mut p = make();
        *p.document_mut().pointer_mut(path).unwrap() = bad;
        assert!(p.positions(0).is_err(),"{path}");
    }
    let mut invalid = make();
    invalid.document_mut()["accessors"][0]["normalized"] = Value::Bool(true);
    assert!(invalid.positions(0).is_err());
    assert!(make().with_positions(0,&[[0.;3];2]).is_err());
    assert!(make().with_positions(0,&[[f32::NAN;3];6]).is_err());
    let p = make();
    assert!(p.accessor(0).unwrap().floats(0..4, &mut [[0.;3];4]).is_err());
    assert!(p.accessor(0).unwrap().index_range(0..2,&mut [0;2]).is_err());
}

#[test]
fn rejects_truncated_misdeclared_and_extra_chunks() {
    let bytes = make().to_bytes().unwrap();
    for end in 0..bytes.len() { assert!(Parsed::of(&bytes[..end]).is_err()); }
    let bin = inlay::json_chunk(&bytes).unwrap().end;
    for at in [0,4,8,12,16,bin,bin+4] {
        let mut bad = bytes.clone();
        bad[at] ^= 1;
        assert!(Parsed::of(&bad).is_err(),"{at}");
    }
    let mut bad = bytes;
    bad.extend_from_slice(b"\0\0\0\0MORE");
    let len = bad.len() as u32;
    bad[8..12].copy_from_slice(&len.to_le_bytes());
    assert!(Parsed::of(&bad).is_err());
}

#[test]
fn capture_distinguishes_an_edit_from_a_changed_custom_lane() {
    let source = make();
    let mut edits = source.positions(0).unwrap();
    edits[3][2] = 2.0;
    let edited = make().with_positions(0,&edits).unwrap();
    source.check_position_changes(&edited,0).unwrap();
    let mut bytes = edited.to_bytes().unwrap();
    let at = inlay::json_chunk(&bytes).unwrap().end + 8;
    bytes[at + 12] ^= 1;
    assert!(source.check_position_changes(&Parsed::of(&bytes).unwrap(),0).is_err());
    let mut altered = make();
    altered.document_mut()["meshes"][0]["name"] = json!("Renamed");
    assert!(source.check_position_changes(&altered,0).is_err());
}

#[test]
fn interleaved_primitives_stream_in_byte_order_and_preserve_signed_zero() {
    let mut b = Bin::default();
    let v = b.view_f32(18, Some(ARRAY_BUFFER), |out| {
        for (i, n) in out.iter_mut().enumerate() { *n = i as f32; }
    }).unwrap();
    b.set_stride(v, 24).unwrap();
    b.accessor(v, Component::F32, Dimensions::Vec3, 3, 0).unwrap();
    b.accessor(v, Component::F32, Dimensions::Vec3, 3, 12).unwrap();
    let doc = json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":72}],
        "accessors":b.accessors(),"bufferViews":b.views(),
        "meshes":[{"primitives":[{"attributes":{"POSITION":1}},{"attributes":{"POSITION":0}}]}]});
    let source = Parsed::built(Cow::Owned(doc), b.into_pieces()).to_bytes().unwrap();
    let parse = || Parsed::of(&source).unwrap();
    let mut points = parse().positions(0).unwrap();
    assert_eq!(parse().positions_to_bytes(0, &points).unwrap(), source);
    parse().check_position_changes(&parse(), 0).unwrap();
    points[3][0] = -0.0;
    let signed = parse().positions_to_bytes(0, &points).unwrap();
    assert_ne!(source, signed);
    assert!(Parsed::of(&signed).unwrap().positions(0).unwrap()[3][0].is_sign_negative());
    points[1][1] = -2.;
    points[5][2] = 3.;
    let edit = parse().with_positions(0, &points).unwrap();
    let mut output = Vec::new();
    parse().write_positions(0, &points, &mut output).unwrap();
    parse().check_position_changes(&edit, 0).unwrap();
    assert_eq!(output, edit.to_bytes().unwrap());
    assert_eq!(output, parse().positions_to_bytes(0, &points).unwrap());
    assert_eq!(Parsed::of(&output).unwrap().positions(0).unwrap(), points);
}

#[test]
fn validation_precedes_output_and_sink_errors_propagate() {
    let mut points = make().positions(0).unwrap();
    let mut dest = vec![];
    points[0][0] = 0.1;
    points[5][2] = f32::NAN;
    assert!(make().write_positions(0, &points, &mut dest).is_err());
    assert!(dest.is_empty());
    points[5][2] = -8.;
    let mut short = [0; 9];
    assert!(matches!(make().write_positions(0, &points, &mut &mut short[..]), Err(inlay::ReadError::Io(_))));
    assert!(matches!(make().write_to(&mut &mut short[..]), Err(inlay::ReadError::Io(_))));
    make().write_to(&mut dest).unwrap();
    assert_eq!(dest, make().to_bytes().unwrap());
    let mut same = Vec::new();
    Parsed::of(&dest).unwrap().write_to(&mut same).unwrap();
    assert_eq!(same, dest);
}

#[test]
fn retained_geometry_reuses_checked_streams() {
    let model=make();
    model.check_accessor_counts(3).unwrap();
    assert!(model.check_accessor_counts(2).is_err());
    let view=model.checked_geometry().unwrap();
    assert!(view.primitives(1).is_err());
    assert!(view.accessor(100).is_err());
    let list=view.primitives(0).unwrap();
    let p=&list[0];
    assert_eq!((p.vertices(),p.mode(),p.targets()),(3,4,1));
    assert_eq!(p.target(0,"POSITION").unwrap().count(),3);
    assert!(p.target(0,"NORMAL").is_none());
    let mut xyz=vec![];
    p.visit_positions(|_,rows|{xyz.extend_from_slice(rows);Ok(())}).unwrap();
    assert_eq!(xyz,model.positions(0).unwrap()[..3]);
    let mut corners=vec![];
    p.visit_indices(|rows|{corners.extend_from_slice(rows);Ok(())}).unwrap();
    assert_eq!(corners,model.triangle_indices(0,0).unwrap());
}

#[test]
fn sparse_indices_replace_restart_before_range_checks() {
    let doc = json!({
        "asset":{"version":"2.0"}, "buffers":[{"byteLength":14}],
        "bufferViews":[{"buffer":0,"byteLength":6},
            {"buffer":0,"byteOffset":8,"byteLength":1},
            {"buffer":0,"byteOffset":12,"byteLength":2}],
        "accessors":[{"componentType":5126,"type":"VEC3","count":3},
            {"bufferView":0,"componentType":5123,"type":"SCALAR","count":3,
             "sparse":{"count":1,"indices":{"bufferView":1,"componentType":5121},"values":{"bufferView":2}}}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0},"indices":1}]}]
    });
    let read = |value| {
        let bytes = vec![2,0,255,255,0,0,0,0,1,0,0,0,value,0];
        let file = Parsed::built(Cow::Borrowed(&doc),vec![inlay::chunk::Piece::Bytes(Cow::Owned(bytes))]);
        file.triangle_indices(0,0)
    };
    assert_eq!(read(1).unwrap(),[2,1,0]);
    assert!(matches!(read(3),Err(inlay::ReadError::Invalid{reason,..}) if reason=="invalid vertex index at corner 1"));
}

#[test]
fn unaligned_word_indices_read_the_last_partial_block() {
    let count = 1026;
    let doc = json!({
        "asset":{"version":"2.0"}, "buffers":[{"byteLength":count*4}],
        "bufferViews":[{"buffer":0,"byteLength":count*4}],
        "accessors":[{"componentType":5126,"type":"VEC3","count":100000},
            {"bufferView":0,"componentType":5125,"type":"SCALAR","count":count}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0},"indices":1}]}]
    });
    let mut storage = vec![0u32;count+1];
    let bytes = &mut bytemuck::cast_slice_mut::<_,u8>(&mut storage)[1..1+count*4];
    let ids:Vec<u32> = (0..count as u32).map(|i| 70000+i).collect();
    bytes.copy_from_slice(bytemuck::cast_slice(&ids));
    let file = Parsed::built(Cow::Borrowed(&doc),vec![inlay::chunk::Piece::Bytes(Cow::Borrowed(bytes))]);
    assert_eq!(file.triangle_indices(0,0).unwrap(),ids);
}

#[test]
fn triangle_blocks_reject_restart_and_report_the_first_bad_corner() {
    for (width,component,restart) in [(1,5121,255u32),(2,5123,65535),(4,5125,u32::MAX)] {
        for (vertices,bad) in [(3,3),(u32::MAX,restart)] {
            let count = 1539;
            let mut raw = vec![0u8;count*width];
            let doc = json!({
                "asset":{"version":"2.0"},
                "buffers":[{"byteLength":raw.len()}],
                "bufferViews":[{"buffer":0,"byteLength":raw.len()}],
                "accessors":[{"componentType":5126,"type":"VEC3","count":vertices},
                    {"bufferView":0,"componentType":component,"type":"SCALAR","count":count}],
                "meshes":[{"primitives":[{"attributes":{"POSITION":0},"indices":1}]}]
            });
            raw[1023*width..1024*width].copy_from_slice(&(bad-1).to_le_bytes()[..width]);
            for corner in [1537,1538] {
                raw[corner*width..(corner+1)*width].copy_from_slice(&bad.to_le_bytes()[..width]);
            }
            let file = Parsed::built(Cow::Owned(doc),vec![inlay::chunk::Piece::Bytes(Cow::Owned(raw))]);
            let mut accepted = 0;
            let err = file.visit_indices(0,0,|block| { accepted += block.len(); Ok(()) }).unwrap_err();
            assert_eq!(accepted,1024);
            assert!(matches!(err,inlay::ReadError::Invalid{path,reason}
                if path=="/meshes/0/primitives/0/indices" && reason=="invalid vertex index at corner 1537"));
            let p = file.triangles(0).unwrap().remove(0);
            let mut faces = Vec::new();
            let err = p.visit_triangles(0, |face| { faces.push(face); Ok(()) }).unwrap_err();
            assert_eq!(faces.len(),512);
            assert_eq!(faces[341],[bad-1,0,0]);
            assert!(matches!(err,inlay::ReadError::Invalid{path,reason}
                if path=="/indices" && reason=="invalid vertex index at corner 1537"));
        }
    }
}

#[test]
fn explicit_and_implicit_triangles_rebase_and_stop_at_limits() {
    let mut m = make();
    m.document_mut()["meshes"][0]["primitives"][1].as_object_mut().unwrap().remove("indices");
    let mut faces = Vec::new();
    for p in m.triangles(0).unwrap() {
        assert_eq!(p.visit_triangles(p.base as u32,|t| { faces.push(t); Ok(()) }).unwrap(),1);
        assert!(p.visit_triangles(u32::MAX-1, |_| panic!()).is_err());
        assert!(p.visit_triangles(0, |_| Err(inlay::ReadError::Malformed("stop".into()))).is_err());
    }
    assert_eq!(faces,[[0,1,2],[3,4,5]]);
    let bytes = m.to_bytes().unwrap();
    let limited = Parsed::of_with_limits(&bytes, inlay::Limits {validation_elements:2,..Default::default()}).unwrap();
    for p in limited.triangles(0).unwrap() {
        assert!(matches!(p.visit_triangles(0, |_| panic!()),Err(inlay::ReadError::ValidationLimit {limit:2})));
    }
}

#[test]
fn attribute_errors_escape_the_semantic_in_the_document_pointer() {
    let mut m=make();
    let attrs=&mut m.document_mut()["meshes"][0]["primitives"][0]["attributes"];
    attrs["_A~/B"]=attrs["_SAMPLE"].clone();
    let err=m.attribute_f32::<3>(0,0,"_A~/B").unwrap_err();
    let inlay::ReadError::Invalid {path,..}=err else {panic!()};
    assert_eq!(path,"/meshes/0/primitives/0/attributes/_A~0~1B");
    assert_eq!(m.document().pointer(&path),Some(&json!(1)));
}

#[test]
fn only_legacy_empty_indices_can_suppress_triangle_visits() {
    let mut m=make();
    let primitive=&mut m.document_mut()["meshes"][0]["primitives"][0];
    let id=primitive.as_object_mut().unwrap().remove("indices").unwrap();
    let mut implicit=m.triangles(0).unwrap().remove(0);
    implicit.corners=0;
    assert!(implicit.visit_triangles(0, |_| panic!()).is_err());
    assert!(implicit.corner_vertices().is_err());

    let doc=m.document_mut();
    doc["accessors"][id.as_u64().unwrap() as usize]["count"]=json!(0);
    doc["meshes"][0]["primitives"][0]["indices"]=id;
    let doc=m.document();
    let mut legacy=inlay::triangles::legacy_primitives(doc,m.bin(),&doc["meshes"][0]).unwrap().remove(0);
    assert_eq!(legacy.visit_triangles(0, |_| panic!()).unwrap(),0);
    assert!(legacy.corner_vertices().unwrap().is_empty());
    legacy.corners=legacy.count;
    assert!(legacy.visit_triangles(0, |_| panic!()).is_err());
}

#[test]
fn ordered_and_random_sparse_gathers_match_dense_without_scratch() {
    let mut bin = Bin::default();
    let target = bin.morph(300,&(1..300).step_by(2).map(|i|(i,[i as f32;3])).collect::<Vec<_>>()).unwrap();
    let doc = json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":bin.byte_length()}],
        "accessors":bin.accessors(),"bufferViews":bin.views()});
    let bytes = Parsed::built(Cow::Owned(doc),bin.into_pieces()).to_bytes().unwrap();
    let m = Parsed::of_with_limits(&bytes,inlay::Limits {decoded_bytes:0,..Default::default()}).unwrap();
    let a = m.accessor(target).unwrap();
    for ids in [(17..149).flat_map(|i| [i,i]).collect::<Vec<_>>(), vec![299,0,1,1,83], (1..300).rev().collect()] {
        let mut out = vec![[42.;4];ids.len()];
        a.gather_floats(&ids,&mut out).unwrap();
        for (i,row) in ids.into_iter().zip(out) {
            let v = if i%2 == 0 {0.} else {i as f32};
            assert_eq!(row,[v,v,v,0.]);
        }
    }
}
