// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Row and sampler contracts.
use inlay::{AnimationChannel as Channel,Bin,Component,Dimensions,Interpolation,Parsed,Property,ReadError};
use serde_json::json;
use std::borrow::Cow;

#[test]
fn shared_clock_tangents_and_bounded_selection() {
    let mut b=Bin::default();
    b.raw(&[1,2,3]).unwrap();
    b.floats(Dimensions::Scalar,1,|v| v[0]=1.).unwrap();
    let clip=b.animation("walk",&[0.,2.],&[
        Channel {node:0,property:Property::Translation,interpolation:Interpolation::CubicSpline,
            values:&[1.,2.,3., 4.,5.,6., 7.,8.,9., -1.,-2.,-3., 10.,11.,12., -7.,-8.,-9.]},
        Channel {node:0,property:Property::Rotation,interpolation:Interpolation::Step,
            values:&[0.,0.,0.,1., 0.,1.,0.,0.]},
        Channel {node:1,property:Property::Scale,interpolation:Interpolation::Linear,
            values:&[1.,1.,1., 2.,2.,2.]},
    ]).unwrap();
    let (doc,bin)=b.finish(json!({"asset":{"version":"2.0"},"nodes":[{},{}],"animations":[clip]})).unwrap();
    assert_eq!(doc["buffers"][0]["byteLength"],bin.byte_length());
    assert_eq!(bin.pieces().map(<[u8]>::len).sum::<usize>(),bin.byte_length());
    let bytes=Parsed::built(Cow::Borrowed(&doc),bin.lent()).to_bytes().unwrap();
    let model=Parsed::built(Cow::Owned(doc),bin.into_owned().into_pieces());
    assert_eq!(model.to_bytes().unwrap(),bytes);
    model.validate_document().unwrap();
    assert_eq!(model.animation_channels(0).unwrap()[2].sampler,2);
    let mut selected=model.samplers(0,40).unwrap();
    selected.load_clock(0).unwrap();
    assert_eq!(selected.times(0).unwrap(),[0.,2.]);
    assert_eq!(selected.track(0, Property::Translation).err().unwrap().to_string(),
        "/samplers/0/output: output has not been loaded");
    selected.load(1).unwrap();
    assert_eq!(selected.remaining(),0);
    assert!(selected.load(0).is_err());
    let mut s=model.samplers(0,112).unwrap();
    assert!(s.load(3).is_err());
    assert!(s.times(0).is_err());
    for id in [0,1,0] {s.load(id).unwrap();}
    assert_eq!(s.remaining(),0);
    assert!(s.load(2).is_err());
    assert!(s.track(0,Property::Rotation).is_err());
    let t=s.track(0,Property::Translation).unwrap();
    assert_eq!(t.times(),[0.,2.]);
    assert_eq!(t.interpolation(),Interpolation::CubicSpline);
    assert_eq!(t.key(0).unwrap().tangents,Some((&[1.,2.,3.][..],&[7.,8.,9.][..])));
    assert_eq!(t.keys().map(|k|k.value[0]).collect::<Vec<_>>(),[4.,10.]);
    assert_eq!(t.key_at(-1.).unwrap().time,0.);
    assert_eq!(t.key_at(3.).unwrap().value,[10.,11.,12.]);
    assert!(t.key_at(f32::NAN).is_err());
    assert!(t.key(2).is_none());
    let turn=s.track(1,Property::Rotation).unwrap();
    assert_eq!(turn.interpolation(),Interpolation::Step);
    assert_eq!(turn.key_at(1.).unwrap().value,[0.,0.,0.,1.]);
    assert!(turn.key_at(2.).unwrap().tangents.is_none());
}

#[test]
fn errors_are_atomic_and_legacy_clocks_are_explicit() {
    let mut b=Bin::default();
    let weights=|| Channel {node:0,property:Property::Weights(2),interpolation:Interpolation::Linear,values:&[1.,0.,0.,1.]};
    for clock in [[0.,0.],[-1.,2.],[0.,f32::NAN]] {
        assert!(b.animation("w",&clock,&[weights()]).is_err());
    }
    assert_eq!(b.animation("w", &[0.], &[weights()]).unwrap_err().to_string(),
        "/samplers/0/output: value count does not match the key layout");
    assert_eq!(b.animation("w", &[0.,1.], &[weights(), weights()]).unwrap_err().to_string(),
        "/channels/1/target: duplicate node and path");
    assert_eq!(b.byte_length(),0);
    let clip=b.animation("w",&[0.,1.],&[weights()]).unwrap();
    let (doc,bin)=b.finish(json!({"asset":{"version":"2.0"},"animations":[clip]})).unwrap();
    let mut bytes=bin.pieces().flatten().copied().collect::<Vec<_>>();
    bytes[..4].copy_from_slice(&2f32.to_le_bytes());
    let glb=inlay::glb::Frame::new(&doc.to_string(),&bytes).unwrap().to_vec();
    let mut p=Parsed::of(&glb).unwrap();
    let mut s=p.samplers(0,24).unwrap();
    s.load(0).unwrap();
    assert!(s.track(0,Property::Weights(1)).is_err());
    let track=s.track(0,Property::Weights(2)).unwrap();
    assert_eq!(track.key(1).unwrap().value,[0.,1.]);
    assert!(track.key_at(1.).is_err());
    p.document_mut()["accessors"][1]["count"]=json!(3);
    let mut s=p.samplers(0,24).unwrap();
    s.load(0).unwrap();
    assert!(s.track(0,Property::Weights(2)).is_err());
    bytes[..4].copy_from_slice(&(-1f32).to_le_bytes());
    let glb=inlay::glb::Frame::new(&doc.to_string(),&bytes).unwrap().to_vec();
    let p=Parsed::of(&glb).unwrap();
    let mut s=p.samplers(0,24).unwrap();
    s.load(0).unwrap();
    let track=s.track(0,Property::Weights(2)).unwrap();
    assert_eq!(track.key(0).unwrap().value,[1.,0.]);
    assert!(track.key_at(0.).err().unwrap().to_string().contains("nonnegative"));
    assert!(Bin::default().finish(doc).is_err());
}

#[test]
fn mixed_deltas_override_dense_values_at_block_edges() {
    let mut b=Bin::default();
    let dense=b.floats(Dimensions::Vec3,515,|x| { x[0]=9.; x[511*3]=7.; }).unwrap();
    let sparse=b.morph(515,&[(511,[0.;3]),(512,[1.,2.,3.])]).unwrap();
    let (mut doc,data)=b.finish(json!({"asset":{"version":"2.0"}})).unwrap();
    let collect=|p:&Parsed<'_>,id| {
        let mut v=vec![];
        p.accessor(id).unwrap().visit_moved(|i,row|{v.push((i,row));Ok(())}).unwrap();
        v
    };
    let p=Parsed::built(Cow::Borrowed(&doc),data.lent());
    assert_eq!(collect(&p,dense),[(0,[9.,0.,0.]),(511,[7.,0.,0.])]);
    assert_eq!(collect(&p,sparse),[(512,[1.,2.,3.])]);
    doc["accessors"][sparse]["bufferView"]=doc["accessors"][dense]["bufferView"].clone();
    let p=Parsed::built(Cow::Owned(doc),data.into_pieces());
    assert_eq!(collect(&p,sparse),[(0,[9.,0.,0.]),(512,[1.,2.,3.])]);
    let a=p.accessor(sparse).unwrap();
    assert!(a.visit_moved(|_,_|Err(ReadError::Malformed("stop".into()))).is_err());
    let mut starts=vec![];
    a.visit_pairs::<3,3>(&p.accessor(dense).unwrap(),|i,x,y|{
        starts.push(i);
        if i==512 {assert_eq!((x[0],y[0]),([1.,2.,3.],[0.;3]));}
        Ok(())
    }).unwrap();
    assert_eq!(starts,[0,256,512]);
    assert!(a.visit_pairs::<3,4>(&a,|_,_,_|unreachable!()).is_err());
}

#[test]
fn unaligned_input_and_u32_ordering() {
    let mut bin=Bin::default();
    let p=bin.floats(Dimensions::Vec3,3,|v|v[0] = -0.).unwrap();
    bin.bound(p,&[0.;3],&[0.;3]).unwrap();
    let m=bin.morph(3,&[(0,[1.;3]),(2,[2.;3])]).unwrap();
    let v=bin.view_u32(2,None,|v|v.copy_from_slice(&[0,1])).unwrap();
    let ids=bin.accessor(v,Component::U32,Dimensions::Scalar,2,0).unwrap();
    let (doc,data)=bin.finish(json!({"asset":{"version":"2.0"},"meshes":[{"primitives":[{"attributes":{"POSITION":p},"targets":[{"POSITION":m}]}]}]})).unwrap();
    let index=doc["accessors"][m]["sparse"]["indices"]["bufferView"].as_u64().unwrap() as usize;
    let off=doc["bufferViews"][index]["byteOffset"].as_u64().unwrap_or(0) as usize;
    let mut bytes=data.pieces().flatten().copied().collect::<Vec<_>>();
    let mut glb=vec![0];
    glb.extend(inlay::glb::Frame::new(&doc.to_string(),&bytes).unwrap().to_vec());
    let file=Parsed::of(&glb[1..]).unwrap();
    assert_eq!(file.positions(0).unwrap()[0][0].to_bits(),(-0f32).to_bits());
    file.visit_positions(0,0,|start,rows| {
        assert_eq!(start,0);
        assert_eq!(rows[0][0].to_bits(),(-0f32).to_bits());
        Ok(())
    }).unwrap();
    let pos=file.accessor(p).unwrap();
    assert!(pos.visit_pairs::<3,1>(&file.accessor(ids).unwrap(),|_,_,_|unreachable!()).is_err());
    for pair in [[1u32,1],[2,1],[1,3],[0,u32::MAX]] {
        for (i,id) in pair.iter().enumerate() {bytes[off+4*i..off+4*i+4].copy_from_slice(&id.to_le_bytes());}
        assert!(inlay::Accessor::of(&doc,bytes.as_slice(),m).is_err());
    }
}

#[test]
fn packed_visits_preserve_block_offsets_and_reject_nonfinite_rows() {
    let mut b = Bin::default();
    let pos = b.floats(Dimensions::Vec3, 1539, |v| {
        for (i,p) in v.chunks_mut(3).enumerate() { p[0]=i as f32; }
    }).unwrap();
    let glb = b.finish_glb(json!({"asset":{"version":"2.0"},"meshes":[{"primitives":[{"attributes":{"POSITION":pos}}]}]})).unwrap();
    let mut seen = 0;
    glb.parsed().visit_positions(0,0,|start,rows| {
        assert_eq!(start,seen);
        for p in rows { assert_eq!(p[0],seen as f32); seen+=1; }
        Ok(())
    }).unwrap();
    assert_eq!(seen,1539);
    let mut bytes = glb.parsed().to_bytes().unwrap();
    let end = bytes.len();
    bytes[end-4..].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(Parsed::of(&bytes).unwrap().visit_positions(0,0,|_,_|Ok(())).is_err());
}
