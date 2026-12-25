// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Batch safety and streaming equivalence.
use inlay::{edit_rows, Accessor, Bin, Limits, MorphIndices, Parsed};
use serde_json::json;
use std::borrow::Cow;
#[path="../examples/triangle.rs"]
mod sample;
#[path="../benches/fixtures/mod.rs"]
#[allow(dead_code)]
mod fixtures;

#[test]
fn shared_roles_and_strided_rows_are_edited_once() {
    let source = fixtures::sample(1200, 8);
    let (mut d, bin) = inlay::chunks(&source).unwrap();
    let primitive = d["meshes"][0]["primitives"][0].clone();
    d["meshes"][0]["primitives"].as_array_mut().unwrap().push(primitive);
    d["extensionsUsed"] = json!(["KHR_materials_unlit"]);
    let mut ids = Vec::new();
    let p = Parsed::validated(&source).unwrap();
    p.visit_indices(0,0,|part| { ids.extend_from_slice(part); Ok(()) }).unwrap();
    assert_eq!(ids,p.triangle_indices(0,0).unwrap());
    assert_eq!(p.check_triangles(0,0).unwrap(),400);
    let mut count = 0;
    p.visit_positions(0,0,|start,part| {
        assert_eq!(start,count);
        count += part.len();
        Ok(())
    }).unwrap();
    assert_eq!(count,1200);
    let out = edit_rows(&d,bin,bin.len(),|r| {
        r.transform::<3>(0, |[x,y,z]| [-x,y,z])?;
        r.reverse_triangles(1,count)
    }).unwrap();
    let rows = Accessor::of(&d,out.as_slice(),0).unwrap().values().unwrap();
    assert_eq!(rows[3],-1.);
    for n in 0..count { assert_eq!(bin[n*32+4..n*32+32],out[n*32+4..n*32+32]); }
    let bytes = inlay::glb::Frame::new(&d.to_string(),&out).unwrap().to_vec();
    let q = Parsed::of(&bytes).unwrap();
    for tri in ids.chunks_exact_mut(3) { tri.swap(1,2); }
    assert_eq!(q.triangle_indices(0,0).unwrap(),ids);
    assert!(edit_rows(&d,bin,0,|r| r.reverse_triangles(1,1)).is_err());
    let limited = Parsed::of_with_limits(&source,Limits { validation_elements: 100, ..Default::default() }).unwrap();
    assert!(limited.check_triangles(0,0).is_err());
    assert!(limited.visit_positions(0,0,|_,_| unreachable!()).is_err());
}

#[test]
fn edits_guard_shapes_and_storage() {
    let bytes = sample::triangle().to_bytes().unwrap();
    let (mut d, bin) = inlay::chunks(&bytes).unwrap();
    let change = |doc: &serde_json::Value| edit_rows(doc,bin,0,|r| r.transform::<3>(0,|v| v));
    assert!(change(&d).is_ok());
    assert!(edit_rows(&d,bin,0,|r| r.transform::<4>(0,|v| v)).is_err());
    assert!(edit_rows(&d,bin,0,|r| r.transform::<3>(0,|_| [f32::NAN;3])).is_err());
    assert!(edit_rows(&d,bin,0,|r| {
        r.transform::<3>(0,|v| v)?;
        r.transform::<3>(0,|v| v)
    }).is_err());
    let bind = d["skins"][0]["inverseBindMatrices"].as_u64().unwrap() as usize;
    let skin = d["skins"][0].clone();
    d["skins"].as_array_mut().unwrap().push(skin);
    assert_eq!(edit_rows(&d,bin,0,|r| r.transform::<16>(bind,|v| v)).unwrap(),bin);
    d["images"] = json!([{"bufferView":0}]);
    assert!(change(&d).is_err());
    d["images"] = json!([]);
    d["meshes"][0]["primitives"][0]["attributes"]["_TAG"] = json!(0);
    assert!(change(&d).is_err());
    d["meshes"] = json!([]);
    let a = d["accessors"][0].clone();
    d["accessors"].as_array_mut().unwrap().push(a);
    assert!(change(&d).is_err());
    d["accessors"].as_array_mut().unwrap().pop();
    d["bufferViews"].as_array_mut().unwrap().push(json!({"buffer":0,"byteLength":4}));
    assert!(change(&d).is_err());
}

#[test]
fn same_view_aliases_are_checked_by_lane() {
    let mut d = json!({"buffers":[{"byteLength":48}],"bufferViews":[{"buffer":0,"byteLength":48,"byteStride":24}],
        "accessors":[{"bufferView":0,"type":"VEC3","count":2,"componentType":5126},
        {"bufferView":0,"type":"VEC3","count":2,"componentType":5126,"byteOffset":12}]});
    let change = |d: &serde_json::Value| edit_rows(d,&[0;48],0,|r| r.transform::<3>(0,|_| [1.;3]));
    assert_eq!(&change(&d).unwrap()[12..24], &[0;12]);
    d["accessors"][1]["byteOffset"] = json!(8);
    assert!(change(&d).is_err());
    d["bufferViews"][0].as_object_mut().unwrap().remove("byteStride");
    d["accessors"][1]["byteOffset"] = json!(24);
    assert!(change(&d).is_ok());
}

#[test]
fn sparse_edits_preserve_implicit_zeros_and_dense_bases() {
    for n in [2,3] {
        let mut p = sample::triangle();
        let data = [(0,[1.;3]), (1,[2.;3]), (2,[3.;3])];
        p.append_sparse_morph(0,"Up",0.,&data[..n], MorphIndices::Compact).unwrap();
        let bytes = p.to_bytes().unwrap();
        let (mut d,bin) = inlay::chunks(&bytes).unwrap();
        let id = d["accessors"].as_array().unwrap().len()-1;
        let translate = |d: &serde_json::Value| edit_rows(d,bin,0,|r| r.transform::<3>(id, |v| v.map(|x| x+1.)));
        assert_eq!(translate(&d).is_ok(), n==3);
        let out = edit_rows(&d,bin,0,|r| r.transform::<3>(id,|v| v.map(|x| x*2.))).unwrap();
        assert_eq!(Accessor::of(&d,out.as_slice(),id).unwrap().values().unwrap()[0],2.);
        d["accessors"][id]["bufferView"] = json!(0);
        d["accessors"][0].as_object_mut().unwrap().remove("bufferView");
        assert!(translate(&d).is_ok());
    }
}

#[test]
fn compact_boundaries_and_default_hashes() {
    for (last,component) in [(255,5121),(256,5123),(65535,5123),(65536,5125)] {
        let mut bin = Bin::default();
        let n = last as usize + 1;
        let id = bin.morph_with_encoding(n,&[(0,[1.;3]),(last,[2.;3])], MorphIndices::Compact).unwrap();
        let doc = json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":bin.byte_length()}],
            "accessors":bin.accessors(),"bufferViews":bin.views()});
        assert_eq!(doc["accessors"][id]["sparse"]["indices"]["componentType"],component);
        let p = Parsed::built(Cow::Owned(doc),bin.into_pieces());
        let a = p.accessor(id).unwrap();
        assert_eq!(a.values().unwrap()[n*3-1],2.);
        assert_eq!(a.moved(|i,_| Some(i)).unwrap().len(),2);
    }
    let mut p = sample::triangle();
    let mut q = sample::triangle();
    p.append_position_morph(0,"A",0.,&[[0.;3],[1.;3],[0.;3]]).unwrap();
    q.append_sparse_morph(0,"A",0.,&[(1,[1.;3])],MorphIndices::U32).unwrap();
    let before = p.to_bytes().unwrap();
    assert_eq!(before,q.to_bytes().unwrap());
    for bad in [vec![(0,[0.;3])], vec![(3,[1.;3])],vec![(1,[1.;3]),(1,[2.;3])]] {
        assert!(q.append_sparse_morph(0,"B",1.,&bad,MorphIndices::Compact).is_err());
        assert_eq!(before,q.to_bytes().unwrap());
    }
    p.append_position_rows(0,"B",0.,[[0.,0.,-0.],[0.,0.,-1.],[0.,0.,-2.]].into_iter()).unwrap();
    let last = p.document()["accessors"].as_array().unwrap().last().unwrap();
    assert!(last["max"][2].as_f64().unwrap().is_sign_negative());
}
