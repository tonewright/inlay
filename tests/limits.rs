// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Explicit resource and builder boundaries.

use inlay::{Bin, Component, Dimensions, GeometryReader, Limits, Metadata, Parsed, ReadError,
    bin::{ARRAY_BUFFER, ELEMENT_ARRAY_BUFFER, rebase}};
use serde_json::json;
use std::error::Error;

#[path = "../examples/triangle.rs"]
mod sample;

#[test]
fn json_limit_includes_padding_for_all_readers() {
    let bytes = sample::triangle().to_bytes().unwrap();
    let n = inlay::json_chunk(&bytes).unwrap().len();
    let mut limits = Limits { json_bytes: n - 1, ..Limits::default() };
    assert!(matches!(Parsed::of_with_limits(&bytes, limits), Err(ReadError::Limit { requested, .. }) if requested == n));
    assert!(matches!(GeometryReader::of_with_limits(&bytes, limits), Err(ReadError::Limit { .. })));
    assert!(matches!(Metadata::of_with_limits(&bytes, limits), Err(ReadError::Limit { .. })));
    #[cfg(feature = "editable")]
    assert!(matches!(inlay::Editable::of_with_limits(&bytes, limits), Err(ReadError::Limit { .. })));
    limits.json_bytes = n;
    Parsed::of_with_limits(&bytes, limits).unwrap().validate().unwrap();
}

#[test]
fn dense_limits_follow_accessors_and_leave_range_reads_available() {
    let mut model = sample::triangle();
    model.append_position_morph(0, "Left", 0., &[[1.;3], [0.;3], [0.;3]]).unwrap();
    model.document_mut()["nodes"][0]["weights"] = json!([0.25]);
    let bytes = model.to_bytes().unwrap();
    let limits = Limits { decoded_bytes: 3, ..Limits::default() };
    let p = Parsed::of_with_limits(&bytes, limits).unwrap();
    p.validate().unwrap();
    let index = GeometryReader::of_with_limits(&bytes, limits).unwrap();
    macro_rules! limited {
        ($($result:expr),+) => { $(assert!(matches!($result, Err(ReadError::Limit { limit: 3, .. }))));+ };
    }
    limited!(p.positions(0), index.positions(0), p.attribute_f32::<3>(0, 0, "POSITION"),
        p.triangle_indices(0, 0), index.triangle_indices(0, 0), p.influence_set(0, 0, 0, 1),
        p.skin_joints(0), p.inverse_bind_matrices(0), p.mesh_weights(0), p.nodes(),
        p.accessor(0).unwrap().values_with_limit(100), index.accessor(0).unwrap().values(),
        p.morph_positions(0, 0, 0).unwrap().try_moved(|id, _| Some(id)));
    let mut point = [[0.;3]];
    p.accessor(0).unwrap().floats(1..2, &mut point).unwrap();
    assert_eq!(point, [[1.,0.,0.]]);
}

#[test]
fn validation_charges_reused_rows_and_rechecks_after_mutation() {
    let bytes = sample::triangle().to_bytes().unwrap();
    let limited = |n| Parsed::of_with_limits(&bytes, Limits { validation_elements: n, ..Limits::default() }).unwrap();
    let mut p = limited(19);
    p.validate().unwrap();
    let prim = p.document()["meshes"][0]["primitives"][0].clone();
    p.document_mut()["meshes"][0]["primitives"] = json!([prim, prim]);
    assert!(matches!(p.validate(), Err(ReadError::ValidationLimit { limit: 19 })));
    limited(13).validate_storage().unwrap();
    assert!(matches!(limited(12).validate_storage(), Err(ReadError::ValidationLimit { limit: 12 })));
    assert!(matches!(limited(18).validate(), Err(ReadError::ValidationLimit { limit: 18 })));
    let mut empty = limited(0);
    empty.document_mut()["accessors"] = json!([null,{"count":0}]);
    assert!(matches!(empty.validate_storage(), Err(ReadError::Invalid {path,..}) if path=="/accessors/0/count"));
}

#[test]
fn io_errors_keep_their_source() {
    let error = Metadata::read(&[][..], 512).unwrap_err();
    let cause = error.source().unwrap().downcast_ref::<std::io::Error>().unwrap();
    assert_eq!(cause.kind(), std::io::ErrorKind::UnexpectedEof);
}

#[test]
fn invalid_layouts_leave_builder_tables_intact() {
    use Dimensions::{Scalar, Vec2, Vec3};
    use Component::{F32, U8, U16};
    let mut b = Bin::default();
    assert!(Bin::with_capacity(usize::MAX).is_err());
    assert!(b.floats(Vec3, usize::MAX, |_| unreachable!()).is_err());
    assert!(b.view_f32(3, None, |x| x[0] = f32::NAN).is_err());
    assert!(b.view_u16(3, Some(99), |_| unreachable!()).is_err());
    assert!(b.raw(&[]).is_err());
    assert!(b.set_stride(0, 4).is_err());
    assert!(b.accessor(0, U8, Scalar, 2, 0).is_err());
    assert_eq!((b.views().len(), b.byte_length()), (0, 0));
    let v = b.view_u32(8, Some(ARRAY_BUFFER), |_| {}).unwrap();
    assert!(b.accessor(v, U8, Scalar, 1, 0).is_err());
    assert!(b.accessor(v, U16, Vec2, 1, 2).is_err());
    assert!(b.accessor(v, F32, Vec3, 3, 0).is_err());
    assert!(b.set_stride(v, 6).is_err());
    b.set_stride(v, 8).unwrap();
    assert!(b.accessor(v, F32, Vec3, 1, 0).is_err());
    b.accessor(v, F32, Vec2, 4, 0).unwrap();
    assert!(b.set_stride(v, 4).is_err());
    let ix = b.view_u32(3, Some(ELEMENT_ARRAY_BUFFER), |_| {}).unwrap();
    assert!(b.accessor(ix, F32, Scalar, 3, 0).is_err());
    assert_eq!(b.accessors().len(), 1);
    let mut part = Bin::default();
    part.morph(3, &[(1, [1.;3])]).unwrap();
    b.append(part).unwrap();
    for i in [2,3] { assert!(b.set_stride(i, 4).is_err()); }
    assert!(b.bound(99, &[], &[]).is_err());
    assert!(b.bound(0, &[1.;2], &[0.;2]).is_err());
}

#[test]
fn readers_and_builders_agree_on_the_largest_vertex_stride() {
    let bytes = [0u8; 512];
    for stride in [252, 256] {
        let doc = json!({"bufferViews":[{"buffer":0, "byteLength":512, "byteStride":stride}],
            "accessors":[{"bufferView":0, "componentType":5126, "type":"VEC3", "count":2}]});
        let mut b = Bin::default();
        let view = b.raw(&bytes).unwrap();
        let valid = stride == 252;
        assert_eq!(b.set_stride(view, stride).is_ok(), valid);
        assert_eq!(b.copied_view(&doc, &bytes, 0).is_some(), valid);
        let p = Parsed::built(std::borrow::Cow::Owned(doc), b.into_pieces());
        assert_eq!(p.accessor(0).is_ok(), valid);
    }
}

#[test]
fn copied_views_refuse_external_storage_and_padding() {
    let mut b = Bin::default();
    let mut doc = json!({"bufferViews":[{"buffer":0, "byteLength":4}], "buffers":[{"byteLength":3}]});
    assert_eq!(b.copied_view(&doc, &[1,2,3,0], 0), None);
    doc["buffers"][0] = json!({"byteLength":4,"uri":"external.bin"});
    assert_eq!(b.copied_view(&doc, &[1,2,3,4], 0), None);
    doc["buffers"][0] = json!({"byteLength":4});
    doc["bufferViews"][0]["byteStride"] = json!(3);
    assert_eq!(b.copied_view(&doc, &[1,2,3,4], 0), None);
    assert_eq!(b.byte_length(), 0);
}

#[test]
fn formats_and_rebasing_are_checked_before_writes() {
    for name in ["SCALAR", "VEC2", "VEC3", "VEC4", "MAT4"] {
        assert_eq!(Dimensions::try_from(name).unwrap().as_str(), name);
    }
    for n in [5120,5121,5122,5123,5125,5126] {
        assert_eq!(Component::try_from(n).unwrap() as u64, n);
    }
    assert!(Component::try_from(7777).is_err());
    assert!(Dimensions::try_from("INVALID").is_err());
    let original = json!({"primitives":[{"attributes":{"POSITION":0},"indices":u32::MAX}]});
    let mut mesh = original.clone();
    assert!(rebase(&mut mesh, 1).is_err());
    assert_eq!(mesh, original);
}

#[test]
fn required_extensions_prevent_geometry_changes() {
    let mut p = sample::triangle();
    p.document_mut()["accessors"][0]["extensions"] = json!({"VENDOR_opaque":{}});
    assert!(matches!(p.check_position_edit(0), Err(ReadError::Unsupported(_))));
    let mut p = sample::triangle();
    p.document_mut()["extensionsRequired"] = json!(["VENDOR_opaque"]);
    let mut output = Vec::new();
    assert!(matches!(p.write_positions(0, &[[0.;3];3], &mut output), Err(ReadError::Unsupported(_))));
    assert!(output.is_empty());
}

#[test]
fn an_absent_buffer_is_distinct_from_an_empty_table() {
    for (field, valid) in [("", true), (r#","buffers":[]"#, false), (r#","buffers":null"#, false)] {
        let json = format!(r#"{{"asset":{{"version":"2.0"}}{field}}}"#);
        let bytes = inlay::glb::Frame::new(&json, &[]).unwrap().to_vec();
        assert_eq!(Parsed::of(&bytes).is_ok(), valid);
        assert_eq!(GeometryReader::of(&bytes).is_ok(), valid);
        #[cfg(feature = "editable")]
        assert_eq!(inlay::Editable::of(&bytes).is_ok(), valid);
    }
}

#[test]
fn two_misaligned_offsets_do_not_make_a_valid_position_stream() {
    // The first float is at byte 4. Neither the view nor the accessor is aligned.
    let doc = json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":40}],
        "bufferViews":[{"buffer":0,"byteOffset":2,"byteLength":38}],
        "accessors":[{"bufferView":0,"byteOffset":2,"componentType":Component::F32 as u32,"type":"VEC3","count":3}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}]});
    let bytes = inlay::glb::Frame::new(&doc.to_string(), &[0;40]).unwrap().to_vec();
    let file = Parsed::of(&bytes).unwrap();
    assert!(file.validate_storage().is_err());
    assert!(file.check_position_edit(0).is_err());
    assert!(file.positions(0).is_err());
    assert!(file.visit_positions(0, 0, |_, _| Ok(())).is_err());
    assert!(file.triangles(0).is_err());
    assert!(GeometryReader::of(&bytes).unwrap().positions(0).is_err());
}

#[test]
fn component_diagnostics_identify_the_accessor_and_sparse_field() {
    let mut file = sample::triangle();
    file.append_position_morph(0, "raise", 0., &[[1.;3], [0.;3], [0.;3]]).unwrap();
    let id = file.document()["accessors"].as_array().unwrap().len()-1;
    for field in ["/sparse/indices/componentType", "/componentType"] {
        let pointer = format!("/accessors/{id}{field}");
        let component = file.document_mut().pointer_mut(&pointer).unwrap();
        let original = std::mem::replace(component, json!(9999));
        assert!(matches!(file.validate_storage(), Err(ReadError::Invalid {path,reason})
            if path == pointer && reason.contains("9999")));
        *file.document_mut().pointer_mut(&pointer).unwrap() = original;
    }
}
