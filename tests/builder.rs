// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Binary writer portability and round-trip tests.

use serde_json::json;

use inlay::Dimensions;
use inlay::bin::Bin;

#[test]
fn a_view_copied_from_another_file_takes_its_bytes_stride_and_target_and_one_outside_its_binary_chunk_is_none() {
    let bytes: Vec<u8> = (0..12).collect();
    let views = json!([{ "buffer": 0, "byteOffset": 4, "byteLength": 4, "byteStride": 4, "target": 34962 }, { "buffer": 1, "byteLength": 4 }, { "buffer": 0, "byteOffset": 8, "byteLength": 8 }]);
    let document = json!({ "bufferViews": views });
    let mut bin = Bin::with_capacity(0).unwrap();
    assert_eq!(bin.copied_view(&document, &bytes, 0), Some(0));
    assert_eq!((&bin.views()[0]["byteStride"], &bin.views()[0]["target"], &bin.views()[0]["byteLength"]), (&json!(4), &json!(34962), &json!(4)));
    assert_eq!(bin.pieces().flatten().copied().collect::<Vec<_>>(), [4, 5, 6, 7]);
    assert_eq!((bin.copied_view(&document, &bytes, 1), bin.copied_view(&document, &bytes, 2)), (None, None));
}

#[test]
fn a_glb_s_size_is_the_count_of_the_bytes_it_writes_its_binary_chunk_padded() {
    let mut bin = Bin::with_capacity(0).unwrap();
    bin.raw(&[1, 2, 3, 4, 5]).unwrap();
    let mut bytes=Vec::new();
    let doc=json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":5}]}).to_string();
    inlay::glb::write(&mut bytes,&doc,bin.byte_length(),bin.pieces()).unwrap();
    assert_eq!(inlay::glb::length(doc.len(),5).unwrap(),bytes.len());
    assert_eq!(&*inlay::Parsed::of(&bytes).unwrap().bin().whole(), &[1,2,3,4,5,0,0,0]);
}

#[test]
fn a_skin_s_joints_go_in_bytes_only_for_a_set_that_fits_them_where_asked_and_its_weights_beside_them() {
    let (joints, weights) = ([1u16, 2, 3, 4, 5, 300, 0, 0], [0.25f32, 0.125, 0.0625, 0.0625, 0.375, 0.125, 0.0, 0.0]);
    let written = |wide| {
        let (mut bin, mut attributes) = (Bin::with_capacity(0).unwrap(), serde_json::Map::new());
        bin.influences(&mut attributes, &joints, &weights, 8, wide).unwrap();
        let component = |name: &str| bin.accessors()[attributes[name].as_u64().unwrap() as usize]["componentType"].as_u64().unwrap();
        let laid = [component("JOINTS_0"), component("JOINTS_1"), component("WEIGHTS_1")];
        (laid, bin.pieces().flatten().copied().collect::<Vec<u8>>())
    };
    let (narrowest, bytes) = written(inlay::bin::JointWidth::Narrowest);
    assert_eq!(narrowest, [5121, 5123, 5126]);
    assert_eq!(bytes[..4], [1, 2, 3, 4]);
    assert_eq!(bytes[4..20].as_chunks::<4>().0.iter().map(|w| f32::from_le_bytes(*w)).collect::<Vec<_>>(), weights[..4]);
    assert_eq!(bytes[20..28].as_chunks::<2>().0.iter().map(|s| u16::from_le_bytes(*s)).collect::<Vec<_>>(), joints[4..]);
    assert_eq!(written(inlay::bin::JointWidth::Shorts).0, [5123, 5123, 5126]);
}

#[test]
fn every_vertex_past_the_first_span_takes_its_own_joints() {
    let count = 16_384 + 3;
    let joints: Vec<u16> = (0..count * 4).map(|at| (at / 4) as u16).collect();
    let (mut bin, mut attributes) = (Bin::with_capacity(0).unwrap(), serde_json::Map::new());
    bin.influences(&mut attributes, &joints, &vec![0.25; count * 4], 4, inlay::bin::JointWidth::Shorts).unwrap();
    let bytes: Vec<u8> = bin.pieces().flatten().copied().collect();
    let written: Vec<u16> = bytes[..count * 8].as_chunks::<2>().0.iter().map(|s| u16::from_le_bytes(*s)).collect();
    assert_eq!(written, joints);
}

#[test]
fn joining_borrowed_and_owned_parts_rebases_all_references() {
    use inlay::{Parsed, bin::rebase};
    use std::borrow::Cow;
    let mut b = Bin::default();
    b.floats(Dimensions::Scalar, 1, |out| out[0] = 9.).unwrap();
    b.raw(&[1,2,3]).unwrap();
    let mut second = Bin::default();
    second.floats(Dimensions::Vec3, 3, |out| out[0] = -1.).unwrap();
    second.indices(3, &[2,1,0]).unwrap();
    second.morph(3, &[(2,[0.,1.,0.])]).unwrap();
    let mut mesh = json!({"primitives":[{"attributes":{"POSITION":0},"indices":1,"targets":[{"POSITION":2}]}]});
    rebase(&mut mesh, b.append(second).unwrap()).unwrap();
    let doc = json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":b.byte_length()}],
        "meshes":[mesh],"bufferViews":b.views(),"accessors":b.accessors()});
    let lent = Parsed::built(Cow::Borrowed(&doc), b.lent());
    assert_eq!(lent.positions(0).unwrap()[0], [-1.,0.,0.]);
    assert_eq!(lent.triangle_indices(0,0).unwrap(), [2,1,0]);
    assert_eq!(lent.morph_positions(0,0,0).unwrap().values().unwrap()[7], 1.);
    assert_eq!(lent.view(1).unwrap(), [1,2,3]);
    let expected = lent.to_bytes().unwrap();
    let owned = Parsed::built(Cow::Owned(doc), b.into_owned().into_pieces());
    assert_eq!(owned.to_bytes().unwrap(), expected);
}

#[test]
fn invalid_numbers_and_matrices_never_turn_into_zeroes() {
    use inlay::bin::{number, numbers};
    let mut b = Bin::default();
    assert!(number(f32::NAN).is_err());
    assert!(numbers(&[0., f32::INFINITY]).is_err());
    assert_eq!(number(0.1).unwrap().to_string(), "0.1");
    assert!(b.inverse_binds(&[]).is_err());
    assert!(b.inverse_binds(&[[f32::NEG_INFINITY;16]]).is_err());
    assert_eq!(b.byte_length(), 0);
    assert!(b.views().is_empty());
}
