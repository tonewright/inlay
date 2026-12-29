// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Segmented assembly, streaming and position comparison regressions.

use inlay::{Bin, Component, Dimensions, Glb, Parsed, ReadError, chunk::Piece};
use serde_json::{Value,json};
use std::borrow::Cow;

type Result = std::result::Result<(),Box<dyn std::error::Error>>;

fn part(n: usize, stride: usize) -> (Bin<'static>,Value) {
    let mut bin = Bin::default();
    let v = bin.view_f32(n*stride,Some(inlay::bin::ARRAY_BUFFER),|data| {
        for (i,row) in data.chunks_mut(stride).enumerate() {
            row[0] = i as f32;
            row[3..].fill(42.);
        }
    }).unwrap();
    if stride>3 {bin.set_stride(v,stride*4).unwrap();}
    let p = bin.accessor(v,Component::F32,Dimensions::Vec3,n,0).unwrap();
    bin.bound(p,&[0.;3],&[(n-1) as f32,0.,0.]).unwrap();
    (bin,json!({"primitives":[{"attributes":{"POSITION":p}}]}))
}

fn segmented(indices: &[u8], n: usize, stride: usize) -> Glb<'_> {
    let mut bin=Bin::default();
    let view=bin.raw(indices).unwrap();
    let a=bin.accessor(view,Component::U8,Dimensions::Scalar,3,0).unwrap();
    let (b,mut mesh)=part(n,stride);
    bin.append_mesh(&mut mesh,b).unwrap();
    mesh["primitives"][0]["indices"]=json!(a);
    bin.raw(&[7,6,5,4,3]).unwrap();
    bin.finish_glb(json!({"asset":{"version":"2.0"},"meshes":[mesh]})).unwrap()
}

#[test]
fn finished_ownership_cache_and_custom_serialization() -> Result {
    let (owned,expected)={
        let ids=[2,0,1];
        let f=segmented(&ids,3,3);
        let r=f.parsed();
        r.validate()?;
        assert!(std::ptr::eq(r.document(),f.document()));
        assert_eq!(r.view(0)?.as_ptr(),ids.as_ptr());
        let pos=r.view(1)?.as_ptr();
        let mut bytes=Vec::with_capacity(f.size()?);
        f.write_to(&mut bytes)?;
        assert_eq!(bytes.len(),f.size()?);
        assert_eq!(r.to_bytes()?,bytes);
        let f=f.into_owned();
        assert_ne!(f.parsed().view(0)?.as_ptr(),ids.as_ptr());
        assert_eq!(f.parsed().view(1)?.as_ptr(),pos);
        let mut sink=std::io::sink();
        let m=allocation_counter::measure(|| {
            assert_eq!(f.size().unwrap(),bytes.len());
            f.write_to(&mut sink).unwrap();
        });
        assert_eq!(m.count_total,0);
        (f,bytes)
    };
    let mut reader=owned.parsed();
    reader.document_mut()["extras"]=json!("edited");
    assert_ne!(reader.to_bytes()?,expected);
    assert_eq!(owned.parsed().to_bytes()?,expected);
    let (root,data)=owned.into_parts();
    let file=Glb::new(root,data);
    assert_eq!(file.payload().byte_length(),file.parsed().bin().len());
    let reader: Parsed<'static>=file.into_parsed();
    assert_eq!(reader.to_bytes()?,expected);
    Ok(())
}

#[test]
fn local_reference_failure_keeps_both_destinations_unchanged() -> Result {
    let (mut dst,_)=part(3,3);
    let original=dst.pieces().flatten().copied().collect::<Vec<_>>();
    for late in [json!({"attributes":{"POSITION":0},"targets":[{"POSITION":1}]}),
        json!({"attributes":{"POSITION":0},"extensions":{"UNKNOWN":{}}}),
        json!({"attributes":{"POSITION":0},"indices":-1})] {
        let (part,mut mesh)=part(3,3);
        mesh["primitives"].as_array_mut().unwrap().push(late);
        let before=mesh.clone();
        let error=dst.append_mesh(&mut mesh,part).unwrap_err();
        assert_eq!(matches!(error,ReadError::Unsupported(_)),before["primitives"][1].get("extensions").is_some());
        assert_eq!(before,mesh);
        assert_eq!((dst.views().len(),dst.accessors().len()),(1,1));
        assert!(dst.pieces().flatten().eq(&original));
    }
    let (mut part,mut mesh)=part(3,3);
    let indices=part.indices(3,&[1,2,0])?;
    let morph=part.morph(3,&[(2,[1.,0.,0.])])?;
    let primitive=&mut mesh["primitives"][0];
    primitive["indices"]=json!(indices);
    primitive["targets"]=json!([{"POSITION":morph}]);
    primitive["attributes"]["_SAME"]=json!(0);
    primitive["extras"]=json!({"indices":0});
    dst.append_mesh(&mut mesh,part)?;
    assert_eq!(mesh["primitives"][0],json!({"attributes":{"POSITION":1,"_SAME":1},
        "indices":2,"targets":[{"POSITION":3}],"extras":{"indices":0}}));
    let f=dst.finish_glb(json!({"asset":{"version":"2.0"},"meshes":[mesh]}))?;
    assert_eq!(f.parsed().triangle_indices(0,0)?,[1,2,0]);
    assert_eq!(f.parsed().accessor(3)?.values()?,[0.,0.,0.,0.,0.,0.,1.,0.,0.]);
    Ok(())
}

#[test]
fn compare_every_byte_around_offset_positions() -> Result {
    // All supported strides in four-byte units, including the 252-byte maximum.
    for words in 3..=63 {
        let stride = words * 4;
        let offset = (words - 3) / 2 * 4;
        // Exercise two batches of four gaps and three trailing gaps.
        let count = 12;
        let bytes = vec![0u8; count * stride];
        let doc = json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":bytes.len()}],
            "bufferViews":[{"buffer":0,"byteLength":bytes.len(),"byteStride":stride}],
            "accessors":[{"bufferView":0,"componentType":5126,"type":"VEC3","count":count,"byteOffset":offset}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}]});
        let source = Parsed::built(Cow::Borrowed(&doc),vec![Piece::Bytes(Cow::Borrowed(&bytes))]);
        let mut edited = bytes.clone();
        for at in 0..bytes.len() {
            edited[at] = 1;
            let file = Parsed::built(Cow::Borrowed(&doc),vec![Piece::Bytes(Cow::Borrowed(&edited))]);
            let xyz = (offset..offset + size_of::<[f32;3]>()).contains(&(at % stride));
            assert_eq!(source.check_position_changes(&file,0).is_ok(),xyz,"stride {stride}, byte {at}");
            edited[at] = 0;
        }
    }
    Ok(())
}

#[test]
fn only_selected_position_bounds_may_change() -> Result {
    let file=segmented(&[0,1,2],3,3);
    let mut source=file.parsed();
    let accessors=source.document_mut()["accessors"].as_array_mut().unwrap();
    accessors.push(accessors[0].clone());
    let bytes=source.to_bytes()?;
    let mut edit=Parsed::of(&bytes)?;
    edit.document_mut()["accessors"][1].as_object_mut().unwrap().remove("min");
    source.check_position_changes(&edit,0)?;
    edit.check_position_changes(&source,0)?;
    for index in 0..3 {
        let mut edit=Parsed::of(&bytes)?;
        edit.document_mut()["accessors"][index]["name"]=json!("extra");
        assert!(source.check_position_changes(&edit,0).is_err());
        assert!(edit.check_position_changes(&source,0).is_err());
    }
    let mut edit=Parsed::of(&bytes)?;
    edit.document_mut()["accessors"].as_array_mut().unwrap().pop();
    assert!(source.check_position_changes(&edit,0).is_err());
    Ok(())
}

#[test]
fn stream_and_compare_with_different_segment_boundaries() -> Result {
    for stride in [3,4,7,8,63] {
        let f=segmented(&[0,1,2],3000,stride);
        let n=f.size()?;
        let original=f.parsed().to_bytes()?;
        let flat=Parsed::of(&original)?;
        let mut points=flat.positions(0)?;
        let mut noop=Vec::new();
        f.parsed().write_positions(0,&points,&mut noop)?;
        assert_eq!(noop,original);
        points[1][1]=5.;
        points[2998][0] = -3.;
        let expected=flat.with_positions(0,&points)?.to_bytes()?;
        let mut out=Vec::with_capacity(n);
        f.parsed().write_positions(0,&points,&mut out)?;
        assert_eq!(out,expected);
        assert_eq!(f.parsed().positions_to_bytes(0,&points)?,expected);
        let changed=Parsed::of(&out)?;
        f.parsed().check_position_changes(&changed,0)?;
        changed.check_position_changes(&f.parsed(),0)?;
        let data=changed.bin().whole();
        let split=|bytes:&[u8]| {
            let end=4+3000*stride*4;
            let file=Parsed::built(Cow::Borrowed(changed.document()),vec![
                Piece::Bytes(Cow::Borrowed(&bytes[..end])),Piece::Bytes(Cow::Borrowed(&bytes[end..]))]);
            f.parsed().check_position_changes(&file,0)
        };
        split(&data)?;
        let mut corrupt=data.into_owned();
        for at in [0,3,corrupt.len()-1,4+3000*stride*4] {
            corrupt[at]^=1;
            assert!(split(&corrupt).is_err());
            corrupt[at]^=1;
        }
        if stride>3 {
            for at in [16,16+1500*stride*4,16+2999*stride*4] {
                corrupt[at]^=1;
                assert!(split(&corrupt).is_err());
                corrupt[at]^=1;
            }
        }
        let mut other=Parsed::of(&out)?;
        other.document_mut()["meshes"][0]["primitives"][0]["attributes"]["_ALIAS"]=json!(1);
        assert!(f.parsed().check_position_changes(&other,0).is_err());
    }
    Ok(())
}

#[test]
fn packed_comparison_preserves_signed_zero_and_checks_identical_nonfinite_values() -> Result {
    let mut bin=Bin::default();
    let mut primitives=vec![];
    for _ in 0..2 {
        let (part,mut mesh)=part(3,3);
        bin.append_mesh(&mut mesh,part)?;
        primitives.push(mesh["primitives"][0].take());
    }
    let file=bin.finish_glb(json!({"asset":{"version":"2.0"},"meshes":[{"primitives":primitives}]}))?;
    let mut rows=file.parsed().positions(0)?;
    let mut bytes=file.parsed().to_bytes()?;
    rows[0][0] = -0.;
    let changed=file.parsed().positions_to_bytes(0,&rows)?;
    assert!(Parsed::of(&changed)?.positions(0)?[0][0].is_sign_negative());
    let xyz=bytes.len()-file.parsed().bin().len();
    for value in [f32::NAN,f32::INFINITY,f32::NEG_INFINITY] {
        rows[0][0]=value;
        bytes[xyz..xyz+4].copy_from_slice(&value.to_le_bytes());
        let mut output=Vec::new();
        let result=Parsed::of(&bytes)?.write_positions(0,&rows,&mut output);
        assert!(matches!(result,Err(ReadError::Malformed(_))));
        assert!(output.is_empty());
    }
    Ok(())
}

#[test]
fn packed_scratch_does_not_scale_with_binary_length() {
    fn peak(n:usize) -> (u64,u64) {
        let f=segmented(&[0,1,2],n,3);
        let mut points=f.parsed().positions(0).unwrap();
        points[1][0]=2.;
        let write=allocation_counter::measure(|| {
            f.parsed().write_positions(0,&points,&mut std::io::sink()).unwrap();
        });
        let compare=allocation_counter::measure(|| {
            f.parsed().check_position_changes(&f.parsed(),0).unwrap();
        });
        (write.bytes_max,compare.bytes_max)
    }
    assert_eq!(peak(300),peak(60_000));
}

#[test]
fn append_refuses_extension_references_from_a_copied_accessor() -> Result {
    let source=segmented(&[2,0,1],3,3);
    let mut doc=source.document().clone();
    doc["accessors"][1]["extensions"]=json!({"VENDOR_other":{"accessor":0}});
    let reader=source.parsed();
    let mut local=Bin::default();
    let id=local.copy_accessor(&doc,reader.bin(),1,&mut Default::default())?;
    let mut mesh=json!({"primitives":[{"attributes":{"POSITION":id}}]});
    let mut out=Bin::default();
    assert!(matches!(out.append_mesh(&mut mesh,local),Err(ReadError::Unsupported(_))));
    assert_eq!(out.byte_length(),0);
    Ok(())
}

#[test]
fn multiple_pieces_in_reverse_primitive_order_keep_padding() -> Result {
    let mut b=Bin::default();
    let mut primitives=vec![];
    for stride in [3,5,8] {
        let (part,mut mesh)=part(3,stride);
        b.append_mesh(&mut mesh,part)?;
        primitives.push(mesh["primitives"][0].take());
        b.raw(&[9])?;
    }
    primitives.reverse();
    let f=b.finish_glb(json!({"asset":{"version":"2.0"},"meshes":[{"primitives":primitives}]}))?;
    let mut points=f.parsed().positions(0)?;
    for (i,p) in points.iter_mut().enumerate() {p[1]=i as f32;}
    let bytes=f.parsed().positions_to_bytes(0,&points)?;
    let changed=Parsed::of(&bytes)?;
    assert_eq!(changed.positions(0)?,points);
    f.parsed().check_position_changes(&changed,0)?;
    assert_eq!(bytes,f.parsed().with_positions(0,&points)?.to_bytes()?);
    Ok(())
}

#[test]
fn copied_view_extension_survives_ownership_and_nested_append_checks() -> Result {
    let source = segmented(&[2,0,1],3,3);
    let mut doc = source.document().clone();
    doc["bufferViews"][1]["extensions"] = json!({"VENDOR_layout":{"buffer":0}});
    let reader = source.parsed();
    let mut copied = Bin::default();
    let id = copied.copy_accessor(&doc,reader.bin(),1,&mut Default::default())?;
    let mut part = Bin::default();
    part.append(copied.into_owned())?;
    let mut mesh = json!({"primitives":[{"attributes":{"POSITION":id}}]});
    let original = mesh.clone();
    let mut out = Bin::default();
    out.raw(&[1,2,3])?;
    let before = out.byte_length();
    assert!(matches!(out.append_mesh(&mut mesh,part),Err(ReadError::Unsupported(_))));
    assert_eq!(out.byte_length(),before);
    assert_eq!(mesh,original);
    Ok(())
}

#[test]
fn late_morph_error_names_its_exact_local_reference() {
    let mut dst = Bin::default();
    let (source,mut mesh) = part(3,3);
    mesh["primitives"][0]["targets"] = json!([{"POSITION":0},{"_A/B~C":1}]);
    let err = dst.append_mesh(&mut mesh,source).unwrap_err();
    assert!(matches!(err,ReadError::Invalid{path,..}
        if path=="/primitives/0/targets/1/_A~1B~0C"));
    assert!(dst.accessors().is_empty());
}

#[test]
fn malformed_mesh_maps_and_extensions_are_rejected_before_append() {
    let (mut dst,_) = part(3,3);
    for (field, value, path) in [
        ("attributes",json!({"POSITION":1}),"/primitives/0/attributes/POSITION"),
        ("targets",json!({}),"/primitives/0/targets"),
        ("targets",json!([{}]),"/primitives/0/targets/0"),
    ] {
        let (source,mut mesh) = part(3,3);
        mesh["primitives"][0][field] = value;
        let err = dst.append_mesh(&mut mesh,source).unwrap_err();
        assert!(matches!(err,ReadError::Invalid{path:p,..} if p==path));
    }
    let (source,mut mesh) = part(3,3);
    mesh["extensions"] = json!({"VENDOR_layout":{"accessor":0}});
    assert!(matches!(dst.append_mesh(&mut mesh,source),Err(ReadError::Unsupported(_))));
    assert_eq!(dst.accessors().len(),1);
}
