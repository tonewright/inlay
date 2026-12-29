// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Caller-visible error categories, JSON locations and single-line formatting.

use inlay::{GeometryReader, Metadata, Parsed, ReadError, glb::Frame};
use serde_json::{Value, json};

#[test]
fn json_readers_report_the_location_without_a_multiline_excerpt() {
    let bytes = Frame::new(r#"{"asset": !secret}"#, &[]).unwrap().to_vec();
    for error in [
        Parsed::of(&bytes).err().unwrap(),
        Metadata::of(&bytes).unwrap_err(),
        Metadata::read(&bytes[..], 512).unwrap_err(),
        GeometryReader::of(&bytes).err().unwrap(),
        inlay::prefix_json::<Value>(&bytes, 512).unwrap_err(),
        #[cfg(feature = "editable")]
        inlay::Editable::of(&bytes).err().unwrap(),
    ] {
        let ReadError::Malformed(reason) = error else { panic!("{error}") };
        assert!(reason.starts_with("JSON: ") && reason.contains("line 1 column"), "{reason}");
        assert!(!reason.contains("secret") && !reason.contains('\n'), "{reason}");
    }
}

#[test]
fn validation_keeps_the_specific_field_and_reports_the_constraint_once() {
    let mut model = inlay::Bin::default().finish_glb(json!({"asset": {"version":"2.0"}})).unwrap().into_parsed();
    model.document_mut()["accessors"] = json!([{
        "count":0, "componentType":5126, "type":"VEC3", "bufferView":0
    }]);
    let error = model.validate_storage().unwrap_err();
    assert_eq!(error.to_string(), "/accessors/0/count: expected a positive u32 count");
    model.document_mut()["accessors"][0]["count"] = json!(1);
    let error = model.validate_storage().unwrap_err();
    assert_eq!(error.to_string(), "/accessors/0: missing bufferViews[0]");
}

#[test]
fn display_escapes_control_characters_without_changing_the_pointer() {
    let mut attributes = serde_json::Map::new();
    attributes.insert("JOINTS_bad\n~/\u{1b}".into(), json!(0));
    let err = inlay::influence_set_count(&Value::Object(attributes)).unwrap_err();
    let ReadError::Invalid { path, .. } = &err else { panic!("{err}") };
    assert!(path.ends_with("JOINTS_bad\n~0~1\u{1b}"));
    assert!(err.to_string().contains(r"JOINTS_bad\n~0~1\u{1b}"));
    let io = ReadError::from(std::io::Error::other("disk\r\nfull\t\u{2028}"));
    assert_eq!(io.to_string(), r"I/O error: disk\r\nfull\t\u{2028}");
}

#[test]
fn display_separates_categories_and_units() {
    let cases = [
        (ReadError::Invalid { path: String::new(), reason: "missing asset".into() }, "missing asset"),
        (ReadError::Malformed("missing POSITION".into()), "invalid data: missing POSITION"),
        (ReadError::Unsupported("expected TRIANGLES".into()), "unsupported: expected TRIANGLES"),
        (ReadError::Limit { requested: 40, limit: 32 }, "byte limit exceeded: requested 40, limit 32"),
        (ReadError::ValidationLimit { limit: 8 }, "validation limit exceeded: element budget 8"),
    ];
    for (error, text) in cases { assert_eq!(error.to_string(), text); }
}

#[test]
fn accessor_errors_identify_the_component_field_for_both_readers() {
    let doc = json!({"asset": {"version":"2.0"}, "accessors":[
        {"count": 1, "type":"SCALAR", "componentType":5126},
        {"count": 1, "type":"VEC3", "componentType":9999}
    ]});
    let bytes = Frame::new(&doc.to_string(), &[]).unwrap().to_vec();
    let indexed = GeometryReader::of(&bytes).unwrap();
    let parsed = Parsed::of(&bytes).unwrap();
    for error in [indexed.accessor(1).err().unwrap(), parsed.accessor(1).err().unwrap()] {
        assert_eq!(error.to_string(), "/accessors/1/componentType: unknown component 9999");
    }
}
