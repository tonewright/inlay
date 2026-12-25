// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Preservation, buffering and container boundaries.

use std::{borrow::Cow, io::{self, Write}};
use inlay::{Bin, Parsed, glb::{self, Frame}, bin::ARRAY_BUFFER, Component, Dimensions};
use serde_json::json;

#[test]
fn frame_padding_and_borrowed_slices_match_the_stream_writer() {
    let mut reused = Vec::with_capacity(4096);
    let ptr = reused.as_ptr();
    for json_pad in 0..4 {
        let doc = format!(r#"{{"asset":{{"version":"2.0"}}}}{}"#, " ".repeat(json_pad));
        for n in 0..9 {
            let bin = &b"abcdefgh"[..n];
            let mut reference = Vec::new();
            glb::write(&mut reference, &doc, n, bin.chunks(3)).unwrap();
            let frame = Frame::new(&doc, bin).unwrap();
            assert_eq!(frame.byte_length(), reference.len());
            assert_eq!(frame.slices().concat(), reference);
            assert_eq!(frame.slices()[1].as_ptr(), doc.as_ptr());
            assert_eq!(frame.slices()[3].as_ptr(), bin.as_ptr());
            assert_eq!(frame.to_vec(), reference);
            let mut tight = bin.to_vec();
            glb::wrap_bin(&doc, &mut tight).unwrap();
            assert_eq!(tight, reference);
            reused.clear();
            reused.extend_from_slice(bin);
            glb::wrap_bin(&doc, &mut reused).unwrap();
            assert_eq!(reused, reference);
            assert_eq!(reused.as_ptr(), ptr);
            let mut output = Vec::new();
            frame.write_to(&mut output).unwrap();
            assert_eq!(reference, output);
            frame.assemble_into(&mut reused);
            assert_eq!(reused, reference);
            assert_eq!(reused.as_ptr(), ptr);
            let native = gltf::binary::Glb::from_slice(&reference).unwrap();
            assert_eq!(native.to_vec().unwrap(), reference);
        }
    }
    let limit = u32::MAX as usize - 3;
    assert_eq!(glb::length(limit - 20, 0).unwrap(), limit);
    assert_eq!(glb::length(4, limit - 32).unwrap(), limit);
    assert!(glb::length(4, limit - 31).is_err());
    assert!(glb::length(usize::MAX, usize::MAX).is_err());
}

#[test]
fn owned_bin_survives_overlapping_moves_and_dirty_spare_capacity() {
    for n in [255, 256, 257, 258, 65_537] {
        let doc = format!(r#"{{"asset":{{"version":"2.0"}},"buffers":[{{"byteLength":{n}}}]}}"#);
        let mut bytes = vec![0xff; glb::length(doc.len(), n).unwrap()];
        let ptr = bytes.as_ptr();
        bytes.truncate(n);
        for (i, byte) in bytes.iter_mut().enumerate() { *byte = (i % 251) as u8; }
        let expected = Frame::new(&doc, &bytes).unwrap().to_vec();
        glb::wrap_bin(&doc, &mut bytes).unwrap();
        assert_eq!(bytes.as_ptr(), ptr);
        assert_eq!(bytes, expected);
    }
}

#[cfg(feature = "editable")]
#[test]
fn json_editor_retains_extras_numbers_and_binary_padding() {
    use inlay::{Editable, ReadError};
    let json = r#"{ "asset":{"version":"2.0"}, "buffers":[{"byteLength":3}],
        "nodes":[{"name":"old","extras":{"value":1.2345678901234567890123,"zero":-0.0}}],
        "extensions":{"ACME_example":{"value":18446744073709551615}} }"#;
    let original = Frame::new(json, &[9,8,7]).unwrap().to_vec();
    let mut edit = Editable::of(&original).unwrap();
    assert!(matches!(edit.bytes().unwrap(), Cow::Borrowed(_)));
    assert_eq!(edit.to_bytes().unwrap(), original);
    let mut streamed = vec![];
    edit.write_to(&mut streamed).unwrap();
    assert_eq!(streamed, original);
    edit.document_mut()["nodes"][0]["name"] = "Drape 𐐀".into();
    let changed = edit.to_bytes().unwrap();
    let text = std::str::from_utf8(&changed[inlay::json_chunk(&changed).unwrap()]).unwrap();
    for token in ["1.2345678901234567890123","18446744073709551615","-0.0"] {
        assert!(text.contains(token), "{token} lost from {text}");
    }
    let result = Parsed::of(&changed).unwrap();
    assert_eq!(result.document()["nodes"][0]["name"], "Drape 𐐀");
    assert_eq!(&*result.bin().whole(), &[9,8,7,0]);
    assert_eq!(edit.bin(), &*result.bin().whole());
    streamed.clear();
    edit.write_to(&mut streamed).unwrap();
    assert_eq!(streamed, changed);
    assert!(matches!(edit.write_to(&mut &mut [0u8; 3][..]), Err(ReadError::Io(_))));
    edit.document_mut()["buffers"][0]["byteLength"] = 99u64.into();
    streamed.clear();
    assert!(edit.write_to(&mut streamed).is_err());
    assert!(streamed.is_empty());
}

#[cfg(feature = "editable")]
#[test]
fn json_editor_rejects_ambiguous_headers_and_external_storage() {
    for doc in [
        r#"{"asset":{"version":"2.0"},"buffers":[{"byteLength":4,"byteLength":99}]}"#,
        r#"{"asset":{"version":"2.0","version":"1.0"},"buffers":[{"byteLength":4}]}"#,
        r#"{"asset":{"version":"2.0"},"asset":{},"buffers":[{"byteLength":4}]}"#,
        r#"{"asset":{"version":"2.0"},"buffers":[{"byteLength":4}],"buffers":[]}"#,
        r#"{"asset":{"version":"2.0"},"buffers":[{"byteLength":4,"uri":"a"}]}"#,
        r#"{"asset":{"version":"2.0"},"buffers":[{"byteLength":4}]} trailing"#,
    ] {
        let bytes = Frame::new(doc, &[0;4]).unwrap().to_vec();
        assert!(inlay::Editable::of(&bytes).is_err(), "{doc}");
    }
}

#[derive(Default)]
struct Counted {
    bytes: Vec<u8>,
    calls: usize,
}

impl Write for Counted {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.calls += 1;
        self.bytes.extend_from_slice(data);
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}

#[test]
fn dense_interleaved_edits_batch_across_block_boundaries() {
    let n = 6_003;
    for width in [6, 7, 8, 11, 59, 63] {
        let mut b = Bin::default();
        let v = b.view_f32(n * width, Some(ARRAY_BUFFER), |raw| raw.fill(0.125)).unwrap();
        b.set_stride(v, width * 4).unwrap();
        for lane in [width-3, 0] {
            let a = b.accessor(v, Component::F32, Dimensions::Vec3, n, lane * 4).unwrap();
            b.bound(a, &[0.125;3], &[0.125;3]).unwrap();
        }
        let doc = json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":b.byte_length()}],
            "accessors":b.accessors(),"bufferViews":b.views(),
            "meshes":[{"primitives":[{"attributes":{"POSITION":0}},{"attributes":{"POSITION":1}}]}]});
        let file = Parsed::built(Cow::Owned(doc), b.into_pieces()).to_bytes().unwrap();
        let parse = || Parsed::validated(&file).unwrap();
        let mut points = parse().positions(0).unwrap();
        for (i,p) in points.iter_mut().enumerate().take(2*n - 13).skip(7) { p[1] = i as f32; }
        let mut dest = Counted::default();
        parse().write_positions(0,&points,&mut dest).unwrap();
        assert!(dest.calls < 80, "{} writes for width {width}", dest.calls);
        assert_eq!(dest.bytes, parse().with_positions(0,&points).unwrap().to_bytes().unwrap());
        let after = Parsed::validated(&dest.bytes).unwrap();
        assert_eq!(after.positions(0).unwrap(), points);
        parse().check_position_changes(&after, 0).unwrap();
    }
}
