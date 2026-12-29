// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Cross-table and sampler validation.
use inlay::{Parsed, Limits};
use serde_json::json;
#[path="../examples/triangle.rs"]
mod sample;

fn animated() -> Vec<u8> {
    let doc = json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":24}],
        "bufferViews":[{"buffer":0,"byteLength":8},{"buffer":0,"byteOffset":8,"byteLength":16}],
        "accessors":[{"bufferView":0,"type":"SCALAR","componentType":5126,"count":2,"min":[0],"max":[1]},
            {"bufferView":1,"type":"VEC4","componentType":5122,"normalized":true,"count":2}],
        "nodes":[{}],"animations":[{"samplers":[{"input":0,"output":1}],
            "channels":[{"sampler":0,"target":{"node":0,"path":"rotation"}}]}]});
    let mut bin = [0u8;24];
    bin[4..8].copy_from_slice(&1f32.to_le_bytes());
    for end in [16,24] { bin[end-2..end].copy_from_slice(&i16::MAX.to_le_bytes()); }
    inlay::glb::Frame::new(&doc.to_string(),&bin).unwrap().to_vec()
}

#[test]
fn normalized_rotation_and_distinct_time_budget() {
    let bytes = animated();
    let mut p = Parsed::of_with_limits(&bytes,Limits { validation_elements: 4, ..Default::default() }).unwrap();
    p.validate_document().unwrap();
    let c = p.animation_channels(0).unwrap()[0];
    assert_eq!((c.node,c.input,c.output,c.path,c.interpolation),(0,0,1,"rotation","LINEAR"));
    let mut samplers=p.samplers(0,40).unwrap();
    samplers.load(0).unwrap();
    let rotation=samplers.track(0,inlay::Property::Rotation).unwrap();
    assert_eq!(rotation.key(0).unwrap().value,[0.,0.,0.,1.]);
    let clip = p.document()["animations"][0].clone();
    p.document_mut()["animations"].as_array_mut().unwrap().push(clip);
    p.validate_references().unwrap();
    p.document_mut()["animations"][0]["samplers"][0]["interpolation"] = json!("CUBICSPLINE");
    assert_eq!(p.animation_channels(0).unwrap_err().to_string(), "/accessors/1/count: expected 6 elements for rotation");
    p.document_mut()["accessors"][1]["count"] = json!(6);
    assert!(p.animation_channels(0).is_err());
    let mut p = Parsed::of(&bytes).unwrap();
    p.document_mut()["animations"][0]["channels"][0]["target"]["path"] = json!("translation");
    assert!(p.animation_channels(0).is_err());
    let mut p = Parsed::of(&bytes).unwrap();
    p.document_mut()["accessors"][1]["normalized"] = json!(false);
    assert!(p.animation_channels(0).is_err());
    let limited = Parsed::of_with_limits(&bytes, Limits { validation_elements: 3, ..Default::default() }).unwrap();
    assert!(limited.animation_channels(0).is_err());
}

#[test]
fn every_sampler_checks_time_even_without_a_channel() {
    let bytes = animated();
    let mut p = Parsed::of(&bytes).unwrap();
    let doc = p.document_mut();
    let mut a = doc["accessors"][0].clone();
    a["bufferView"] = json!(1);
    a["count"] = json!(4);
    doc["accessors"].as_array_mut().unwrap().push(a);
    doc["animations"][0]["samplers"].as_array_mut().unwrap().push(json!({"input":2,"output":1}));
    assert_eq!(p.animation_channels(0).unwrap_err().to_string(),
        "/accessors/2: key times must be finite, nonnegative and strictly increasing");
}

#[test]
fn interpolation_errors_use_the_document_or_selected_animation_as_the_root() {
    let bytes = animated();
    let mut model = Parsed::of(&bytes).unwrap();
    model.document_mut()["animations"][0]["samplers"][0]["interpolation"] = json!("CURVE");
    let full = model.animation_channels(0).unwrap_err();
    let mut selected = model.samplers(0, 40).unwrap();
    selected.load_clock(0).unwrap();
    let local = selected.load(0).unwrap_err();
    assert_eq!(local.to_string(), "/samplers/0/interpolation: expected STEP, LINEAR or CUBICSPLINE");
    assert_eq!(full.to_string(), format!("/animations/0{local}"));
}

#[test]
fn core_tables_include_unselected_resources() {
    let mut p = sample::triangle();
    let d = p.document_mut();
    d["nodes"][0]["camera"] = json!(0);
    d["cameras"] = json!([{"type":"perspective","perspective":{"yfov":1.0,"znear":0.1}},
        {"type":"orthographic","orthographic":{"xmag":1,"ymag":1,"zfar":1,"znear":0.1}}]);
    d["materials"] = json!([{"normalTexture":{"index":0},"emissiveFactor":[1,1,1],
        "pbrMetallicRoughness":{"metallicFactor":0.5,"baseColorTexture":{"index":0,"texCoord":1},"baseColorFactor":[1,1,1,1]}}]);
    d["samplers"] = json!([{"wrapS":10497,"minFilter":9987,"magFilter":9728}]);
    d["textures"] = json!([{"source":0,"sampler":0}]);
    d["images"] = json!([{"uri":"stub.png"}]);
    p.validate_document().unwrap();
    for (field,bad) in [("/scene",json!(8)),("/nodes/0/camera",json!(4)),
        ("/textures/0/source",json!(1)),("/samplers/0/wrapS",json!(0)),("/samplers/0/magFilter",json!(9987)),
        ("/materials/0/normalTexture/index",json!(2)),("/materials/0/emissiveFactor",json!([1])),
        ("/materials/0/pbrMetallicRoughness/metallicFactor",json!(false)),
        ("/cameras/0/type",json!("invalid")),("/images/0/uri",json!(42)),
        ("/accessors/0/type",json!("VEC2")),("/accessors/0/max",json!([0,1])),
        ("/asset/version",json!(false))] {
        let slot = p.document_mut().pointer_mut(field).unwrap();
        let old = std::mem::replace(slot,bad);
        let error=p.validate_references().unwrap_err();
        if field=="/materials/0/normalTexture/index" {
            assert!(matches!(error,inlay::ReadError::Invalid{path,..} if path=="/normalTexture/index"));
        }
        *p.document_mut().pointer_mut(field).unwrap() = old;
    }
    p.document_mut()["extensionsRequired"] = json!(["unknown"]);
    assert!(p.validate_document().is_err());
}

#[test]
fn cubic_weights_require_two_tangents_for_every_key_and_lane() {
    let source = animated();
    let (mut d,bin) = inlay::chunks(&source).unwrap();
    let mut payload = bin.to_vec();
    payload.resize(32,0);
    d["buffers"][0]["byteLength"] = json!(32);
    d["bufferViews"][1]["byteLength"] = json!(24);
    d["accessors"][1]["type"] = json!("SCALAR");
    d["accessors"][1]["count"] = json!(12);
    d["nodes"][0]["mesh"] = json!(0);
    d["meshes"] = json!([{"primitives":[{"targets":[{},{}]}]}]);
    d["animations"][0]["channels"][0]["target"]["path"] = json!("weights");
    d["animations"][0]["samplers"][0]["interpolation"] = json!("CUBICSPLINE");
    let bytes = inlay::glb::Frame::new(&d.to_string(),&payload).unwrap().to_vec();
    let mut p = Parsed::of(&bytes).unwrap();
    assert_eq!(p.animation_channels(0).unwrap()[0].path,"weights");
    p.document_mut()["accessors"][1]["count"] = json!(4);
    assert!(p.animation_channels(0).is_err());
}

#[test]
fn local_matrix_scales_columns_before_rotation() {
    let m = inlay::Transform::Trs {
        translation: [1.,2.,3.], rotation: [0.5;4], scale: [2.,3.,4.],
    }.matrix();
    assert_eq!(m,[0.,2.,0.,0., 0.,0.,3.,0., 4.,0.,0.,0., 1.,2.,3.,1.]);
    assert_eq!(inlay::Transform::Matrix(m).matrix(),m);
}
