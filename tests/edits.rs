// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Cross-table edit transactions and storage aliases.

use std::{borrow::Cow, cell::Cell};
use inlay::{AccessorRole, Bin, MorphIndices, MorphRemap, Parsed, ReadError};
use serde_json::{Value, json};

#[path = "../examples/triangle.rs"]
mod sample;

fn named() -> Parsed<'static> {
    let mut p = sample::build(Some([0.,1.,2.])).unwrap();
    let a = [(0,[1.,0.,0.])];
    let b = [(2,[0.,-1.,0.])];
    let inputs = [("a",0.5,&a[..]), ("empty",0.,&[]), ("b",-0.5,&b[..])];
    assert_eq!(p.append_sparse_morphs(0, inputs, MorphIndices::Compact).unwrap(), [1,0,1]);
    p
}

#[test]
fn batches_match_individual_writes_including_signed_zero_and_padding() {
    let mut p = named();
    let mut q = sample::build(Some([0.,1.,2.])).unwrap();
    for (name, weight, row) in [("a",0.5,(0,[1.,0.,0.])), ("b",-0.5,(2,[0.,-1.,0.]))] {
        q.append_sparse_morph(0,name,weight,&[row],MorphIndices::Compact).unwrap();
    }
    let inputs = [("one",1.,[[-0.,1.,2.];3]), ("two",0.,[[0.;3],[0.,2.,0.],[0.;3]])];
    for (name, weight, rows) in inputs { q.append_position_morph(0,name,weight,&rows).unwrap(); }
    assert_eq!(p.append_position_batch(0,inputs.map(|(n,w,r)| (n,w,r.into_iter()))).unwrap(), [3,1]);
    assert_eq!(p.to_bytes().unwrap(),q.to_bytes().unwrap());
    p.validate().unwrap();
}

#[test]
fn bad_batch_never_commits_a_prefix_or_consumes_rows_for_duplicate_names() {
    let mut p = named();
    let before = p.to_bytes().unwrap();
    let rows = [(0,[1.;3])];
    let bad = [(3,[1.;3])];
    for (name, moves) in [("first",&rows), ("next",&bad)] {
        let inputs = [("first",0.,&rows[..]), (name,0.,&moves[..])];
        assert!(p.append_sparse_morphs(0,inputs,MorphIndices::U32).is_err());
    }
    let seen = Cell::new(0);
    let rows = [[1.;3];3].into_iter().inspect(|_| seen.set(seen.get()+1));
    assert!(p.append_position_batch(0,[("a",0.,rows)]).is_err());
    assert_eq!(seen.get(),0);
    assert_eq!(before,p.to_bytes().unwrap());
}

fn instances() -> Parsed<'static> {
    let mut p = named();
    let doc = p.document_mut();
    let prim = doc["meshes"][0]["primitives"][0].clone();
    doc["meshes"][0]["primitives"].as_array_mut().unwrap().push(prim);
    doc["meshes"][0]["extras"]["other"] = json!(42);
    doc["nodes"] = json!([{"mesh":0,"weights":[1,2]}, {"mesh":0,"weights":[3,4]}, {"mesh":0}, {"mesh":1}]);
    let other = doc["meshes"][0].clone();
    doc["meshes"].as_array_mut().unwrap().push(other);
    p
}

#[test]
fn reordering_and_removal_cover_every_instance_without_touching_storage() {
    let mut p = instances();
    let other = p.document()["meshes"][1].clone();
    let raw = p.bin().whole().into_owned();
    p.remap_morph_targets(&[MorphRemap { mesh:0, keep:&[(1,"right"),(0,"left")] }]).unwrap();
    let doc = p.document();
    let m = &doc["meshes"][0];
    assert_eq!(m["weights"],json!([-0.5,0.5]));
    assert_eq!(m["extras"]["targetNames"],json!(["right","left"]));
    for part in m["primitives"].as_array().unwrap() {
        assert_eq!(part["targets"][0],other["primitives"][0]["targets"][1]);
    }
    assert_eq!(doc["nodes"][0]["weights"],json!([2,1]));
    assert_eq!(doc["nodes"][1]["weights"],json!([4,3]));
    assert!(doc["nodes"][2].get("weights").is_none());
    p.remap_morph_targets(&[MorphRemap { mesh:0, keep:&[] }]).unwrap();
    let doc = p.document();
    let m = &doc["meshes"][0];
    assert_eq!(m["extras"],json!({"other":42}));
    assert!(m.get("weights").is_none() && m["primitives"][1].get("targets").is_none());
    assert!(doc["nodes"][0].get("weights").is_none() && doc["nodes"][1].get("weights").is_none());
    assert_eq!(doc["meshes"][1],other);
    assert_eq!(&*p.bin().whole(),raw);
}

#[test]
fn reject_ambiguous_or_animated_remaps_before_changing_any_mesh() {
    let mut p = instances();
    let remove = || MorphRemap { mesh:0, keep:&[] };
    assert!(p.remap_morph_targets(&[remove(),remove()]).is_err());
    for keep in [[(0,"a"),(0,"b")],[(0,"a"),(1,"a")],[(0,"a"),(2,"b")],[(0,""),(1,"b")]] {
        assert!(p.remap_morph_targets(&[MorphRemap { mesh:0,keep:&keep }]).is_err());
    }
    let edits = [MorphRemap { mesh:1, keep:&[] }, MorphRemap { mesh:0,keep:&[(1,"b")] }];
    for (path, bad, expected) in [
        ("/nodes/1/weights", json!([0]), "/nodes/1/weights"),
        ("/meshes/0/primitives/1/targets", json!([]), "/meshes/0/extras/targetNames"),
        ("/nodes/1/mesh", json!(99), "/nodes/1/mesh"),
        ("/meshes/0/weights", json!([]), "/meshes/0/weights"),
    ] {
        let mut malformed = instances();
        *malformed.document_mut().pointer_mut(path).unwrap() = bad;
        let before = malformed.to_bytes().unwrap();
        let error = malformed.remap_morph_targets(&edits).unwrap_err();
        assert!(matches!(&error, ReadError::Invalid { path, .. } if path == expected), "{error}");
        assert_eq!(malformed.to_bytes().unwrap(),before);
    }
    p.document_mut()["animations"] = json!([{"channels":[{"target":{"node":1,"path":"weights"}}]}]);
    let before = p.to_bytes().unwrap();
    assert!(matches!(p.remap_morph_targets(&edits),Err(ReadError::Unsupported(_))));
    assert_eq!(p.to_bytes().unwrap(),before);
    p.remap_morph_targets(&[MorphRemap { mesh:0,keep:&[(0,"y"),(1,"x")] }]).unwrap();
    p.remap_morph_targets(&edits[..1]).unwrap();
    assert_eq!(p.target_names(0).unwrap().unwrap(), ["y","x"]);
    p.document_mut()["extensionsRequired"] = json!(["EXT_example"]);
    assert!(p.remap_morph_targets(&edits[1..]).is_err());
}

#[test]
fn copy_preserves_sparse_custom_and_shared_storage_and_rebases_into_a_nonempty_bin() {
    let mut p = named();
    p.document_mut()["bufferViews"][0]["extras"] = json!({"tag":"keep"});
    let prim = p.document()["meshes"][0]["primitives"][0].clone();
    p.document_mut()["meshes"][0]["primitives"].as_array_mut().unwrap().push(prim);
    let plan = p.mesh_copy(0).unwrap();
    let length = plan.byte_length();
    let (mut mesh, part) = plan.into_parts().unwrap();
    assert_eq!(part.byte_length(),length);
    assert_eq!(part.accessors().len()+1,p.document()["accessors"].as_array().unwrap().len());
    assert!(part.views().iter().any(|v| v["extras"]["tag"] == "keep"));
    let mut bin = Bin::default();
    bin.floats(inlay::Dimensions::Scalar,1,|_| {}).unwrap();
    bin.append_mesh(&mut mesh,part).unwrap();
    assert_eq!(mesh["primitives"][0],mesh["primitives"][1]);
    let glb = bin.finish_glb(json!({"asset":{"version":"2.0"},"meshes":[mesh]})).unwrap();
    let copied = glb.parsed();
    let source = p.bin();
    for run in copied.bin().runs().filter(|v| v.len() > 4) {
        assert!(source.runs().any(|piece| piece.as_ptr_range().contains(&run.as_ptr())));
    }
    assert_eq!(copied.positions(0).unwrap(),p.positions(0).unwrap());
    assert_eq!(copied.attribute(0,1,"_VERTEX_ID").unwrap().values().unwrap(), [0.,1.,2.]);
    assert_eq!(copied.morph_positions(0,0,1).unwrap().values().unwrap(),[0.,0.,0.,0.,0.,0.,0.,-1.,0.]);
}

#[test]
fn preflight_refuses_unrepresentable_storage_before_copy() {
    for pointer in ["/meshes/0", "/meshes/0/primitives/0", "/accessors/0", "/bufferViews/0",
        "/accessors/6/sparse/indices", "/accessors/6/sparse/values"] {
        let mut p = named();
        p.document_mut().pointer_mut(pointer).unwrap()["extensions"] = json!({});
        assert!(p.mesh_copy(0).is_err(),"{pointer}");
    }
    let mut p = named();
    p.document_mut()["meshes"][0]["primitives"][0]["attributes"] = json!({});
    assert!(p.mesh_copy(0).is_err());
    let mut p = named();
    p.document_mut()["bufferViews"][0]["target"] = json!(0);
    assert!(p.mesh_copy(0).is_err());
    p.document_mut()["meshes"][0]["primitives"][0]["indices"] = json!(999);
    assert!(p.mesh_copy(0).is_err());
}

#[test]
fn only_actual_intersections_with_the_edited_subrange_are_aliases() {
    let mut b = Bin::default();
    b.floats(inlay::Dimensions::Vec3, 5, |_| {}).unwrap();
    b.floats(inlay::Dimensions::Vec3, 3, |_| {}).unwrap();
    let mut doc = json!({"accessors":b.accessors(),"bufferViews":b.views(),
        "meshes":[{"primitives":[{"attributes":{"POSITION":0}},{"attributes":{"POSITION":1}}]}]});
    doc["accessors"][0]["byteOffset"] = json!(12);
    doc["accessors"][0]["count"] = json!(3);
    doc["bufferViews"].as_array_mut().unwrap().push(json!({"buffer":0,"byteLength":4}));
    let mut p = Parsed::built(Cow::Owned(doc), b.into_pieces());
    for start in (0..60).step_by(4) {
        p.document_mut()["bufferViews"][2]["byteOffset"] = json!(start);
        assert_eq!(p.check_position_edit(0).is_err(),(12..48).contains(&start),"{start}");
    }
    p.document_mut()["images"] = json!([{"bufferView":0}]);
    assert!(p.check_position_edit(0).is_err());
    p.document_mut()["images"] = Value::Array(vec![]);
    p.document_mut()["skins"] = json!([{"inverseBindMatrices":1}]);
    assert!(p.check_position_edit(0).is_err());
}

#[test]
fn logical_counts_include_instances_and_stop_at_the_callers_limit() {
    let mut p = instances();
    let mut corners = 0;
    let mut count = 0;
    inlay::instance_counts(p.document(), |part| {
        assert_eq!((part.vertices,part.attributes,part.targets),(3,4,2));
        count += 1;
        corners += part.corners;
        Ok(())
    }).unwrap();
    assert_eq!((count,corners),(8,24));
    let mut uses = 0;
    inlay::accessor_uses(p.document(), |_,role| {
        if let AccessorRole::Attribute { morph:true, semantic:"POSITION" } = role { uses += 1; }
        Ok(())
    }).unwrap();
    assert_eq!(uses,8);
    p.document_mut()["meshes"][0]["primitives"][0].as_object_mut().unwrap().remove("indices");
    let mut visited = 0;
    assert!(inlay::instance_counts(p.document(), |part| {
        visited += 1;
        assert_eq!(part.corners,3);
        Err(ReadError::Unsupported("budget".into()))
    }).is_err());
    assert_eq!(visited,1);
}

#[test]
fn legacy_empty_slots_are_cleared_even_when_the_selected_list_is_identical() {
    let mut p = sample::triangle();
    let doc = p.document_mut();
    doc["meshes"][0]["extras"]["targetNames"] = json!([]);
    doc["meshes"][0]["primitives"][0]["targets"] = json!([]);
    doc["meshes"][0]["weights"] = json!([]);
    doc["nodes"][0]["weights"] = json!([]);
    p.remap_morph_targets(&[MorphRemap { mesh:0, keep:&[] }]).unwrap();
    let mesh = &p.document()["meshes"][0];
    assert!(mesh["extras"].get("targetNames").is_none());
    assert!(mesh["primitives"][0].get("targets").is_none());
    assert!(mesh.get("weights").is_none() && p.document()["nodes"][0].get("weights").is_none());
}

#[test]
fn unsupported_slot_references_leave_the_source_intact() {
    for pointer in ["/nodes/0","/meshes/0","/meshes/0/primitives/0","/animations/0/channels/0/target"] {
        let mut p = named();
        p.document_mut()["animations"] = json!([{"channels":[{"target":{"node":0,"path":"scale"}}]}]);
        p.document_mut().pointer_mut(pointer).unwrap()["extensions"] = json!({"EXT_example":{}});
        let before = p.to_bytes().unwrap();
        assert!(p.remap_morph_targets(&[MorphRemap { mesh:0, keep:&[] }]).is_err());
        assert_eq!(p.to_bytes().unwrap(),before);
    }
    let mut p = named();
    p.document_mut()["meshes"][0]["primitives"][0]["targets"][0] = json!({});
    assert!(p.remap_morph_targets(&[MorphRemap { mesh:0, keep:&[] }]).is_err());
}

fn animated(mode:&str) -> Parsed<'static> {
    let mut p = instances();
    let mut bytes = p.bin().whole().into_owned();
    let doc = p.document_mut();
    let first = doc["accessors"].as_array().unwrap().len();
    let n = if mode=="CUBICSPLINE" { 12 } else { 4 };
    for count in [2,n] {
        let view = doc["bufferViews"].as_array().unwrap().len();
        doc["bufferViews"].as_array_mut().unwrap().push(json!({"buffer":0,"byteOffset":bytes.len(),"byteLength":4*count}));
        let mut a = json!({"bufferView":view,"componentType":5126,"type":"SCALAR","count":count});
        if count==2 { a["min"]=json!([0]); a["max"]=json!([1]); }
        doc["accessors"].as_array_mut().unwrap().push(a);
        for id in 0..count { bytes.extend_from_slice(&(id as f32).to_le_bytes()); }
    }
    doc["buffers"][0]["byteLength"]=json!(bytes.len());
    doc["animations"]=json!([{"samplers":[{"input":first,"output":first+1,"interpolation":mode}],
        "channels":[{"sampler":0,"target":{"node":0,"path":"weights"}},{"sampler":0,"target":{"node":3,"path":"weights"}}]}]);
    Parsed::built(Cow::Owned(doc.clone()),vec![inlay::chunk::Piece::Bytes(Cow::Owned(bytes))])
}

#[test]
fn weight_keys_and_both_tangents_follow_mesh_slots_without_changing_shared_outputs() {
    for mode in ["LINEAR","STEP","CUBICSPLINE"] {
        let mut p = animated(mode);
        let before = p.bin().whole().into_owned();
        let original = p.animation_channels(0).unwrap()[0].output;
        let values = p.accessor(original).unwrap().values().unwrap();
        p.remap_animated_morph_targets(&[MorphRemap { mesh:0,keep:&[(1,"b"),(0,"a")] }]).unwrap();
        assert!(p.bin().whole().starts_with(&before));
        let channels = p.animation_channels(0).unwrap();
        assert_eq!((channels[1].output,channels[0].interpolation),(original,mode));
        let reordered = values.chunks_exact(2).flat_map(|x| [x[1],x[0]]).collect::<Vec<_>>();
        assert_eq!(p.accessor(channels[0].output).unwrap().values().unwrap(),reordered);
        p.remap_animated_morph_targets(&[MorphRemap { mesh:0,keep:&[(0,"b")] }]).unwrap();
        let channels = p.animation_channels(0).unwrap();
        assert_eq!(p.accessor(channels[0].output).unwrap().values().unwrap(),values[1..].iter().step_by(2).copied().collect::<Vec<_>>());
        p.remap_animated_morph_targets(&[MorphRemap { mesh:0,keep:&[] }]).unwrap();
        assert_eq!(p.animation_channels(0).unwrap().len(),1);
        let before = p.to_bytes().unwrap();
        assert!(p.remap_animated_morph_targets(&[MorphRemap { mesh:1,keep:&[] }]).is_err());
        assert_eq!(p.to_bytes().unwrap(),before);
    }
}

#[test]
fn invalid_late_track_or_extension_cannot_commit_earlier_edits() {
    for field in ["output","extensions"] {
        let mut p = animated("LINEAR");
        let mut bad = p.document()["animations"][0].clone();
        bad["samplers"][0][field] = json!({});
        p.document_mut()["animations"].as_array_mut().unwrap().push(bad);
        let before = p.to_bytes().unwrap();
        assert!(p.remap_animated_morph_targets(&[MorphRemap { mesh:0,keep:&[(1,"b")] }]).is_err());
        assert_eq!(p.to_bytes().unwrap(),before);
    }
}

#[test]
fn shared_tracks_fork_once_and_reuse_outputs_across_clips() {
    let mut p = animated("LINEAR");
    let doc=p.document_mut();
    let clip=&mut doc["animations"][0];
    clip["samplers"][0]["extras"]=json!({"tag":"shared"});
    clip["channels"].as_array_mut().unwrap().push(json!({"sampler":0,"target":{"node":1,"path":"weights"}}));
    let second=clip.clone();
    doc["animations"].as_array_mut().unwrap().push(second);
    let count=doc["accessors"].as_array().unwrap().len();
    p.remap_animated_morph_targets(&[MorphRemap { mesh:0,keep:&[(1,"b")] }]).unwrap();
    assert_eq!(p.document()["accessors"].as_array().unwrap().len(),count+1);
    for i in 0..2 {
        let c=p.animation_channels(i).unwrap();
        assert_eq!((c[0].sampler,c[1].sampler,c[2].sampler),(1,0,1));
        assert_eq!(c[0].output,count);
        let table=p.document()["animations"][i]["samplers"].as_array().unwrap();
        assert_eq!(table.len(),2);
        assert!(table.iter().all(|v| v["extras"]["tag"]=="shared"));
    }
}

#[test]
fn remapping_checks_the_clock_and_limits_all_new_outputs_together() {
    let mut p=animated("LINEAR");
    let edits=[MorphRemap { mesh:0,keep:&[(1,"b"),(0,"a")] }, MorphRemap { mesh:1,keep:&[(0,"a")] }];
    let bytes=p.to_bytes().unwrap();
    let mut tiny=Parsed::of_with_limits(&bytes,inlay::Limits { decoded_bytes:16,..Default::default() }).unwrap();
    assert!(matches!(tiny.remap_animated_morph_targets(&edits),Err(ReadError::Limit { .. })));
    assert_eq!(tiny.to_bytes().unwrap(),bytes);
    let same=[MorphRemap { mesh:0,keep:&[(1,"b"),(0,"a")] }, MorphRemap { mesh:1,keep:&[(1,"y"),(0,"x")] }];
    tiny.remap_animated_morph_targets(&same).unwrap();
    let c=tiny.animation_channels(0).unwrap();
    assert_eq!((c[0].sampler,c[1].sampler),(0,0));
    assert_eq!(tiny.document()["animations"][0]["samplers"].as_array().unwrap().len(),1);
    let clock=p.animation_channels(0).unwrap()[0].input;
    p.document_mut()["accessors"][clock]["extensions"]=json!({});
    let original=p.to_bytes().unwrap();
    assert!(matches!(p.remap_animated_morph_targets(&edits),Err(ReadError::Unsupported(_))));
    assert_eq!(p.to_bytes().unwrap(),original);
    let mut both=Parsed::of(&bytes).unwrap();
    both.remap_animated_morph_targets(&edits).unwrap();
    let c=both.animation_channels(0).unwrap();
    assert_eq!(both.accessor(c[0].output).unwrap().values().unwrap(),[1.,0.,3.,2.]);
    assert_eq!(both.accessor(c[1].output).unwrap().values().unwrap(),[0.,2.]);
}

#[test]
fn skipping_zero_displacements_preserves_the_original_bound_signs() {
    for z in [0f32,-0.] {
        let mut p=named();
        let delta=[[z,-z,0.],[-z,z,-0.],[1.,0.,-1.]];
        p.append_position_morph(0,"signed",0.,&delta).unwrap();
        let a=p.document()["accessors"].as_array().unwrap().last().unwrap();
        for k in 0..3 {
            let v=delta.map(|row| row[k]);
            let min=v.into_iter().fold(f32::INFINITY,f32::min);
            let max=v.into_iter().fold(f32::NEG_INFINITY,f32::max);
            assert_eq!((a["min"][k].as_f64().unwrap() as f32).to_bits(),min.to_bits());
            assert_eq!((a["max"][k].as_f64().unwrap() as f32).to_bits(),max.to_bits());
        }
    }
}
