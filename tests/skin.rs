// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Editing skin palettes and inspecting triangle streams.
use inlay::{Parsed, InfluenceSet, Limits, Bin};
use serde_json::{Value, json};

const ID: [f32; 16] = [1.,0.,0.,0., 0.,1.,0.,0., 0.,0.,1.,0., 0.,0.,0.,1.];

fn model(n: usize, wide: bool) -> Vec<u8> {
    let mut nodes = vec![json!({"mesh":0,"skin":0}), json!({"children":(2..=n+1).collect::<Vec<_>>()})];
    nodes.resize(n+2, json!({}));
    let mut bin = vec![0; 36];
    let step = if wide { 28 } else { 24 };
    for _ in 0..3 {
        bin.extend(vec![0; step-20]);
        bin.extend([1f32, 0., 0., 0.].into_iter().flat_map(f32::to_le_bytes));
        bin.extend(42f32.to_le_bytes());
    }
    let doc = json!({"asset":{"version":"2.0"},"nodes":nodes, "extras":{"user":42},
        "skins":[{"skeleton":1, "joints":(1..=n).collect::<Vec<_>>()}],
        "buffers":[{"byteLength":bin.len()}],
        "bufferViews":[{"buffer":0, "byteLength":36},
            {"buffer":0,"byteOffset":36,"byteStride":step,"byteLength":step*3}],
        "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[0,0,0]},
            {"bufferView":1,"componentType":if wide {5123} else {5121},"count":3,"type":"VEC4"},
            {"bufferView":1,"byteOffset":step-20,"componentType":5126,"count":3,"type":"VEC4"},
            {"bufferView":1,"byteOffset":step-4,"componentType":5126,"count":3,"type":"SCALAR"}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0,"JOINTS_0":1,"WEIGHTS_0":2,"_TAG":3}}]}]});
    inlay::glb::Frame::new(&doc.to_string(), &bin).unwrap().to_vec()
}

fn rows(id: u16) -> InfluenceSet {
    InfluenceSet { joints: vec![[id,0,0,0];3], weights: vec![[1.,0.,0.,0.];3] }
}

#[test]
fn explicit_and_implicit_binds_stay_in_palette_order() {
    let bytes = model(1, false);
    let mut p = Parsed::validated(&bytes).unwrap();
    let mut moved = ID;
    moved[12] = 3.5;
    p.append_joints(0, &[(2,moved)]).unwrap();
    p.replace_influences(0,0,0,&[rows(1)]).unwrap();
    let output = p.to_bytes().unwrap();
    let mut q = Parsed::validated(&output).unwrap();
    assert_eq!(q.inverse_bind_matrices(0).unwrap().unwrap(), [ID,moved]);
    assert_eq!(q.influence_set(0,0,0,2).unwrap(), rows(1));
    let geo=q.checked_geometry().unwrap();
    let skins=geo.skins().unwrap();
    assert_eq!((skins[0].joints,skins[0].matrices),(2,Some(2)));
    let prim=&geo.primitives(0).unwrap()[0];
    assert!(prim.indices().is_none());
    assert!(prim.visit_indices(|_|Ok(())).is_err());
    let mut ids=[[0;4];3];
    let mut weights=[[0.;4];3];
    let j=prim.attribute("JOINTS_0").unwrap();
    let w=prim.attribute("WEIGHTS_0").unwrap();
    j.influence_rows(w,0..3,&mut ids,&mut weights).unwrap();
    assert!(j.influence_rows(w,0..2,&mut ids,&mut weights).is_err());
    prim.visit_influences(0,2,|start,a,b| {
        assert_eq!((start,a,b),(0,ids.as_slice(),weights.as_slice()));
        Ok(())
    }).unwrap();
    assert!(prim.visit_influences(1,2,|_,_,_|Ok(())).is_err());
    assert_eq!(q.attribute_f32::<1>(0,0,"_TAG").unwrap(), [[42.];3]);
    q.document_mut()["nodes"].as_array_mut().unwrap().push(json!({}));
    q.document_mut()["nodes"][1]["children"] = json!([2,3]);
    q.append_joints(0, &[(3,ID)]).unwrap();
    assert_eq!(q.inverse_bind_matrices(0).unwrap().unwrap(), [ID,moved,ID]);
}

#[test]
fn narrow_overflow_never_retargets_bone_zero() {
    for wide in [false,true] {
        let bytes = model(256, wide);
        let mut p = Parsed::validated(&bytes).unwrap();
        let pointer = p.bin().at(0..36).unwrap().as_ptr();
        p.replace_influences(0,0,0,&[rows(0)]).unwrap();
        assert_eq!(pointer, p.bin().at(0..36).unwrap().as_ptr());
        p.append_joints(0,&[(257,ID)]).unwrap();
        assert!(p.inverse_bind_matrices(0).unwrap().is_none());
        let before = p.to_bytes().unwrap();
        let edit = p.replace_influences(0,0,0,&[rows(256)]);
        if wide {
            edit.unwrap();
            let output = p.to_bytes().unwrap();
            let q = Parsed::validated(&output).unwrap();
            assert_eq!(q.influence_set(0,0,0,257).unwrap(), rows(256));
        } else {
            assert!(edit.is_err());
            assert_eq!(p.to_bytes().unwrap(), before);
        }
    }
}

#[test]
fn invalid_edits_do_not_mutate_storage() {
    let bytes = model(1,false);
    let mut p = Parsed::of(&bytes).unwrap();
    for additions in [vec![(0,ID)], vec![(2,ID),(2,ID)], vec![(3,ID)], vec![(2,[f32::NAN;16])]] {
        assert!(p.append_joints(0,&additions).is_err());
    }
    let mut bad = rows(0);
    bad.weights[2][1] = f32::NAN;
    for (row,key) in [(bad,"WEIGHTS_0"),(rows(1),"JOINTS_0")] {
        assert!(matches!(p.replace_influences(0,0,0,&[row]),Err(inlay::ReadError::Invalid{path,..})
            if path==format!("/meshes/0/primitives/0/attributes/{key}")));
    }
    let mut few = rows(0);
    few.weights.pop();
    assert!(p.replace_influences(0,0,0,&[few]).is_err());
    assert!(p.replace_influences(0,0,0,&[]).is_err());
    assert!(p.replace_influences(0,0,1,&[rows(0)]).is_err());
    assert_eq!(p.to_bytes().unwrap(),bytes);
    for (path,v) in [("/accessors/1/type",json!("VEC3")),("/accessors/2/byteOffset",json!(0)),
        ("/accessors/2/componentType",json!(5123)),("/accessors/1/count",json!(2))] {
        let mut p = Parsed::of(&bytes).unwrap();
        *p.document_mut().pointer_mut(path).unwrap() = v;
        assert!(p.replace_influences(0,0,0,&[rows(0)]).is_err());
    }
}

#[test]
fn prefix_and_triangles_keep_caller_limits() {
    let bytes = model(1,false);
    let n = inlay::json_prefix_len(&bytes[..20],1<<20).unwrap();
    let mut cursor = &bytes[..];
    let doc: Value = inlay::read_json(&mut cursor,n-20).unwrap();
    assert_eq!(cursor, &bytes[n..]);
    assert_eq!(doc["extras"]["user"],42);
    assert_eq!(inlay::prefix_json::<Value>(&bytes[..n],n).unwrap(),doc);
    assert!(inlay::prefix_json::<Value>(&bytes[..n-1],n).is_err());
    assert!(inlay::read_json::<Value>(&bytes[..],n-21).is_err());
    let p = Parsed::of_with_limits(&bytes,Limits { decoded_bytes: 8, ..Limits::default() }).unwrap();
    let triangle = p.triangles(0).unwrap().remove(0);
    assert!(triangle.corner_vertices().is_err());
    assert!(triangle.attribute("_TAG").unwrap().unwrap().values().is_err());
    let mut p = Parsed::of(&bytes).unwrap();
    let t = p.triangles(0).unwrap().remove(0);
    assert_eq!(t.corner_vertices().unwrap(),[0,1,2]);
    assert_eq!(t.custom().collect::<Vec<_>>(),[("_TAG",3)]);
    assert_eq!(t.sets("JOINTS_",8).unwrap().len(),1);
    assert_eq!(t.attributes(None).unwrap().count(),4);
    let mut copy = Bin::default();
    let mut views = std::collections::HashMap::new();
    for id in [1,2,3] { copy.copy_accessor(p.document(),p.bin(),id,&mut views).unwrap(); }
    assert_eq!(copy.views().len(),1);
    assert!(copy.set_stride(0,32).is_err());
    p.document_mut()["meshes"][0]["primitives"][0]["indices"] = json!("broken");
    assert!(p.triangles(0).is_err());
}

#[test]
fn packed_sets_are_checked_together_before_any_write() {
    let source = model(2,false);
    let mut doc = Parsed::of(&source).unwrap().document().clone();
    let mut b = Bin::default();
    let pos = b.floats(inlay::Dimensions::Vec3,3, |_| {}).unwrap();
    let mut attrs = serde_json::Map::new();
    attrs.insert("POSITION".into(),json!(pos));
    b.influences(&mut attrs,&[0;24], &[1.,0.,0.,0.,0.,0.,0.,0.].repeat(3),8,inlay::bin::JointWidth::Narrowest).unwrap();
    doc["meshes"][0]["primitives"][0]["attributes"] = json!(attrs);
    doc["bufferViews"] = json!(b.views());
    doc["accessors"] = json!(b.accessors());
    doc["buffers"][0]["byteLength"] = json!(b.byte_length());
    let mut p = Parsed::built(std::borrow::Cow::Owned(doc), b.into_pieces());
    let before = p.to_bytes().unwrap();
    assert!(p.replace_influences(0,0,0,&[rows(1),rows(2)]).is_err());
    assert_eq!(p.to_bytes().unwrap(),before);
    let mut first = rows(1);
    let mut second = rows(0);
    first.weights.fill([0.75,0.,0.,0.]);
    second.weights.fill([0.25,0.,0.,0.]);
    p.replace_influences(0,0,0,&[first,second]).unwrap();
    assert_eq!(p.influence_set(0,0,1,2).unwrap().weights[2][0],0.25);
    assert_eq!(p.influence_set(0,0,0,2).unwrap().joints[1][0],1);
    p.document_mut()["meshes"][0]["primitives"][0]["attributes"]["_ALIAS"] = json!(1);
    assert!(matches!(p.replace_influences(0,0,0,&[rows(0),rows(0)]),Err(inlay::ReadError::Unsupported(_))));
}

#[test]
fn legacy_sparse_morphs_need_an_explicit_opt_in() {
    let mut b = Bin::default();
    let pos = b.floats(inlay::Dimensions::Vec3, 3, |_| {}).unwrap();
    let target = b.morph(3, &[(0,[1.;3]), (2,[2.;3])]).unwrap();
    let doc = json!({"bufferViews":b.views(),"accessors":b.accessors(),
        "meshes":[{"primitives":[{"attributes":{"POSITION":pos},"targets":[{"POSITION":target}]}]}]});
    let mut bin: Vec<u8> = b.pieces().flatten().copied().collect();
    bin[36..44].rotate_left(4);
    let mesh = &doc["meshes"][0];
    assert!(inlay::triangles::primitives(&doc,&bin,mesh).is_err());
    let p = inlay::triangles::legacy_primitives(&doc,&bin,mesh).unwrap().remove(0);
    assert_eq!(p.attributes(Some(0)).unwrap().next(),Some(("POSITION",target)));
    let mut out = [[0.;3];2];
    p.targets[0].moved.floats(0..2,&mut out).unwrap();
    assert_eq!(out,[[2.;3],[0.;3]]);
    p.targets[0].moved.gather_floats(&[1,2], &mut out).unwrap();
    assert_eq!(out,[[0.;3],[1.;3]]);
    let mut repeated = [[0.;3];3];
    p.targets[0].moved.gather_floats(&[2,0,2], &mut repeated).unwrap();
    assert_eq!(repeated,[[1.;3],[2.;3],[1.;3]]);
    let mut huge = doc.clone();
    huge["accessors"][pos].as_object_mut().unwrap().remove("bufferView");
    huge["accessors"][pos]["count"] = json!((inlay::DEFAULT_DECODE_BYTES/12+1).next_multiple_of(3));
    huge["accessors"][target]["count"] = huge["accessors"][pos]["count"].clone();
    let primitive = inlay::triangles::legacy_primitives(&huge,&bin,&huge["meshes"][0]).unwrap().remove(0);
    let delta = &primitive.targets[0].moved;
    delta.gather_floats(&[0],&mut repeated[..1]).unwrap();
    assert_eq!(repeated[0],[2.;3]);
    assert!(matches!(delta.gather_floats(&[2,0],&mut repeated[..2]),Err(inlay::ReadError::Limit {..})));
    assert_eq!(repeated[..2],[[2.;3],[2.;3]]);
    bin[36..44].fill(0);
    assert!(inlay::triangles::legacy_primitives(&doc,&bin,mesh).is_err());
}

#[test]
fn direct_output_and_explicit_widening_preserve_unrelated_lanes() {
    for wide in [false,true] {
        let bytes = model(257,wide);
        let mut p = Parsed::validated(&bytes).unwrap();
        let original = p.bin().whole().into_owned();
        if !wide { assert!(p.influences_to_bytes(0,0,0,&[rows(256)]).is_err()); }
        assert_eq!(p.widen_joints(0,0,0).unwrap(), !wide);
        assert!(!p.widen_joints(0,0,0).unwrap());
        assert!(p.bin().whole().starts_with(&original));
        let out = p.influences_to_bytes(0,0,0,&[rows(256)]).unwrap();
        assert_eq!(p.influence_set(0,0,0,257).unwrap(), rows(0));
        p.replace_influences(0,0,0,&[rows(256)]).unwrap();
        assert_eq!(out,p.to_bytes().unwrap());
        let q = Parsed::validated(&out).unwrap();
        q.visit_influences(0,0,0,257,|start,ids,w| {
            assert_eq!(start,0);
            assert_eq!(ids,[[256,0,0,0];3]);
            assert_eq!(w,rows(256).weights);
            Ok(())
        }).unwrap();
        assert_eq!(q.attribute_f32::<1>(0,0,"_TAG").unwrap(), [[42.];3]);
        assert!(q.visit_influences(0,0,0,256,|_,_,_| unreachable!()).is_err());
    }
}

#[test]
fn batch_skin_checks_all_lanes_before_promoting_or_patching_any() {
    use inlay::JointPolicy::{Preserve,Widen};
    const COUNT:usize = 300;
    let rows = |id| InfluenceSet { joints:vec![[id,0,0,0];COUNT], weights:vec![[1.,0.,0.,0.];COUNT] };
    let mut b = Bin::default();
    let mut prims = Vec::new();
    for _ in 0..2 {
        let pos = b.floats(inlay::Dimensions::Vec3,COUNT,|_|{}).unwrap();
        b.bound(pos,&[0.;3],&[0.;3]).unwrap();
        let mut attrs = serde_json::Map::new();
        attrs.insert("POSITION".into(),json!(pos));
        b.influences(&mut attrs,&[0;COUNT*4],&[1.,0.,0.,0.].repeat(COUNT),4,inlay::bin::JointWidth::Narrowest).unwrap();
        prims.push(json!({"attributes":attrs}));
    }
    let source = model(257,false);
    let mut doc = Parsed::of(&source).unwrap().document().clone();
    doc["meshes"][0]["primitives"]=json!(prims);
    doc["buffers"][0]["byteLength"]=json!(b.byte_length());
    doc["bufferViews"]=json!(b.views());
    doc["accessors"]=json!(b.accessors());
    let mut p = Parsed::built(std::borrow::Cow::Owned(doc),b.into_pieces());
    p.check_skin_edit(0,0).unwrap();
    let before = p.to_bytes().unwrap();
    let mut batch = [vec![rows(256)],vec![rows(1)]];
    assert!(p.replace_mesh_influences(0,0,&batch[..1],Widen).is_err());
    assert!(p.replace_mesh_influences(0,0,&batch,Preserve).is_err());
    batch[1][0].weights[2][3]=f32::NAN;
    assert!(p.replace_mesh_influences(0,0,&batch,Widen).is_err());
    assert_eq!(p.to_bytes().unwrap(),before);
    batch[1][0].weights[2][3] = -0.;
    let out = p.mesh_influences_to_bytes(0,0,&batch,Widen).unwrap();
    let borrowed = Parsed::of(&before).unwrap();
    let sliced = batch.each_ref().map(Vec::as_slice);
    assert_eq!(borrowed.mesh_influences_to_bytes(0,0,&sliced,Widen).unwrap(),out);
    let mut tiny = Parsed::of_with_limits(&before,Limits { decoded_bytes:COUNT*size_of::<[u16;4]>(),..Limits::default() }).unwrap();
    assert_eq!(tiny.mesh_influences_to_bytes(0,0,&batch,Widen).unwrap(),out);
    let both = [vec![rows(256)],vec![rows(256)]];
    assert!(matches!(tiny.replace_mesh_influences(0,0,&both,Widen),Err(inlay::ReadError::Limit { .. })));
    assert_eq!(tiny.to_bytes().unwrap(),before);
    assert_eq!(p.to_bytes().unwrap(),before);
    p.replace_mesh_influences(0,0,&batch,Widen).unwrap();
    assert_eq!(out,p.to_bytes().unwrap());
    let q = Parsed::validated(&out).unwrap();
    for (i,rows) in batch.iter().enumerate() {
        let set = q.influence_set(0,i,0,257).unwrap();
        assert_eq!(set,rows[0]);
        assert_eq!(set.weights[2][3].to_bits(),rows[0].weights[2][3].to_bits());
    }
    let mut alias = Parsed::of(&before).unwrap();
    alias.document_mut()["meshes"][0]["primitives"][1]["attributes"]["JOINTS_0"] = json!(1);
    assert!(alias.check_skin_edit(0,0).is_err());
    assert!(alias.mesh_influences_to_bytes(0,0,&batch,Widen).is_err());
}

#[test]
fn set_names_must_be_canonical_paired_and_gapless() {
    for name in ["_0", "", "+0", "00", "1", "99", "4294967296000000000000"] {
        let attrs = json!({format!("JOINTS_{name}"):0,format!("WEIGHTS_{name}"):1});
        assert!(inlay::influence_set_count(&attrs).is_err());
    }
    assert!(inlay::influence_set_count(&json!({"JOINTS_0":0})).is_err());
    let attrs = json!({"WEIGHTS_~/":1});
    assert!(matches!(inlay::influence_set_count(&attrs), Err(inlay::ReadError::Invalid {path,..})
        if attrs.pointer(&path)==Some(&json!(1))));
    assert_eq!(inlay::influence_set_count(&json!({"_JOINTS_0":0})).unwrap(),0);
    let bytes = model(2,true);
    let mut p = Parsed::of(&bytes).unwrap();
    let attrs = &mut p.document_mut()["meshes"][0]["primitives"][0]["attributes"];
    attrs["JOINTS_1"] = json!(1);
    attrs["WEIGHTS_1"] = json!(2);
    assert_eq!(p.triangles(0).unwrap()[0].influence_set_count().unwrap(),2);
    assert_eq!(p.checked_geometry().unwrap().primitives(0).unwrap()[0].influence_set_count(),2);
    let attrs = &mut p.document_mut()["meshes"][0]["primitives"][0]["attributes"];
    attrs.as_object_mut().unwrap().remove("WEIGHTS_1");
    attrs["WEIGHTS_01"] = json!(2);
    assert!(matches!(p.triangles(0).unwrap()[0].influence_set_count(), Err(inlay::ReadError::Invalid {path,..})
        if path=="/attributes/WEIGHTS_01"));
    assert!(matches!(p.check_skin_edit(0,0), Err(inlay::ReadError::Invalid {path,..})
        if path=="/meshes/0/primitives/0/attributes/WEIGHTS_01"));
    assert!(matches!(p.validate(), Err(inlay::ReadError::Invalid {path,..})
        if path=="/meshes/0/primitives/0/attributes/WEIGHTS_01"));
}

#[test]
fn integer_gathers_pad_truncate_and_keep_duplicate_indices() {
    for wide in [false,true] {
        let bytes = model(2,wide);
        let mut p = Parsed::of(&bytes).unwrap();
        let mut set = rows(1);
        set.joints[1] = [0,1,0,1];
        set.weights[1] = [0.25,0.75,0.,0.];
        p.replace_influences(0,0,0,&[set]).unwrap();
        let j = p.accessor(1).unwrap();
        let mut ids = [[99;4];3];
        let mut weights = [[-1.;4];3];
        j.gather_influences(&p.accessor(2).unwrap(),&[1,0,1],&mut ids,&mut weights).unwrap();
        assert_eq!(ids,[[0,1,0,1],[1,0,0,0],[0,1,0,1]]);
        assert_eq!(weights,[[0.25,0.75,0.,0.],[1.,0.,0.,0.],[0.25,0.75,0.,0.]]);
        let mut out = [[99;5];3];
        j.gather_integers(&[1,1,0],&mut out).unwrap();
        assert_eq!(out,[[0,1,0,1,0],[0,1,0,1,0],[1,0,0,0,0]]);
        let mut pair = [[99;2];2];
        j.gather_integers(&[0,1],&mut pair).unwrap();
        assert_eq!(pair,[[1,0],[0,1]]);
        assert!(p.accessor(2).unwrap().gather_integers(&[0,1],&mut pair).is_err());
        assert_eq!(pair,[[1,0],[0,1]]);
    }
}
