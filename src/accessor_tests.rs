// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use serde_json::json;

use super::Accessor;

#[test]
fn integers_with_no_view_are_zeros_their_sparse_elements_laid_over() {
    let bin = [1u8, 0, 0, 0, 1, 2, 3, 4, 1, 0, 7, 0];
    let views = json!([{ "buffer": 0, "byteLength": 4 }, { "buffer": 0, "byteOffset": 4, "byteLength": 4 }, { "buffer": 0, "byteOffset": 8, "byteLength": 2 }, { "buffer": 0, "byteOffset": 10, "byteLength": 2 }]);
    let moved = |component: u64, kind: &str, values: usize| json!({ "componentType": component, "count": 2, "type": kind, "sparse": { "count": 1, "indices": { "bufferView": 0, "componentType": 5125 }, "values": { "bufferView": values } } });
    let document = json!({ "bufferViews": views, "accessors": [moved(5121, "VEC4", 1), moved(5123, "SCALAR", 3), { "componentType": 5121, "count": 2, "type": "SCALAR" }] });
    let mut joints = [[9u32; 4]; 2];
    Accessor::of(&document, &bin, 0).unwrap().integers(0..2, &mut joints).unwrap();
    assert_eq!(joints, [[0; 4], [1, 2, 3, 4]]);
    let a = Accessor::of(&document,&bin,0).unwrap();
    for ids in [[0,1,1],[1,0,1]] {
        let mut out = [[99;5];3];
        a.gather_integers(&ids,&mut out).unwrap();
        assert_eq!(out,ids.map(|i| if i==0 { [0;5] } else { [1,2,3,4,0] }));
    }
    let mut corners = [9u32; 2];
    Accessor::of(&document, &bin, 1).unwrap().index_range(0..2, &mut corners).unwrap();
    assert_eq!(corners, [0, 7]);
    Accessor::of(&document, &bin, 2).unwrap().index_range(0..2, &mut corners).unwrap();
    assert_eq!(corners, [0, 0]);
}

#[test]
fn integers_and_indices_read_each_component_type_packed_or_strided_and_a_sparse_element_lands_on_its_own_place_in_a_range() {
    let mut bin: Vec<u8> = vec![1, 2, 3, 4, 9, 9, 9, 9, 5, 6, 7, 8, 9, 9, 9, 9, 1, 2, 3, 4];
    let wide = [1u32, 2, 3, 4, 5, 6, 7, 8].map(|k| k * 0x0101_0101);
    bin.extend(wide.iter().flat_map(|v| v.to_le_bytes()));
    bin.extend([1u16, 2, 3, 4, 9, 9, 5, 6, 7, 8, 9, 9].iter().flat_map(|v| v.to_le_bytes()));
    bin.extend([1u32, 2].iter().flat_map(|v| v.to_le_bytes()));
    bin.extend([1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0].iter().flat_map(|v| v.to_le_bytes()));
    let views = json!([
        { "buffer": 0, "byteLength": 16, "byteStride": 8 },
        { "buffer": 0, "byteOffset": 16, "byteLength": 4 },
        { "buffer": 0, "byteOffset": 20, "byteLength": 32 },
        { "buffer": 0, "byteOffset": 52, "byteLength": 24, "byteStride": 12 },
        { "buffer": 0, "byteOffset": 76, "byteLength": 8 },
        { "buffer": 0, "byteOffset": 84, "byteLength": 24 },
    ]);
    let accessor = |view: usize, component: u64, count: usize, kind: &str| json!({ "bufferView": view, "componentType": component, "count": count, "type": kind });
    let mut moved = accessor(5, 5126, 3, "VEC2");
    moved["sparse"] = json!({ "count": 2, "indices": { "bufferView": 4, "componentType": 5125 }, "values": { "bufferView": 5 } });
    let accessors = json!([accessor(0, 5121, 2, "VEC4"), accessor(1, 5121, 2, "VEC2"), accessor(2, 5125, 2, "VEC4"), accessor(3, 5123, 2, "VEC4"), accessor(2, 5125, 8, "SCALAR"), accessor(0, 5121, 2, "SCALAR"), accessor(5, 5126, 3, "VEC2"), moved]);
    let document = json!({ "bufferViews": views, "accessors": accessors });
    let integers = |at: usize| {
        let mut out = [[0u32; 4]; 2];
        Accessor::of(&document, &bin, at).unwrap().integers(0..2, &mut out).unwrap();
        out
    };
    assert_eq!(integers(0), [[1, 2, 3, 4], [5, 6, 7, 8]]);
    assert_eq!(integers(1), [[1, 2, 0, 0], [3, 4, 0, 0]]);
    assert_eq!(integers(2).concat(), wide);
    assert_eq!(integers(3), [[1, 2, 3, 4], [5, 6, 7, 8]]);
    let mut truncated = [[0u32; 2]; 2];
    Accessor::of(&document, &bin, 2).unwrap().integers(0..2, &mut truncated).unwrap();
    assert_eq!(truncated, [[wide[0], wide[1]], [wide[4], wide[5]]]);
    let mut corners = [0u32; 6];
    Accessor::of(&document, &bin, 4).unwrap().index_range(2..8, &mut corners).unwrap();
    assert_eq!(corners, wide[2..]);
    let mut bytes = [0u32; 2];
    Accessor::of(&document, &bin, 5).unwrap().index_range(0..2, &mut bytes).unwrap();
    assert_eq!(bytes, [1, 5]);
    assert_eq!(Accessor::of(&document, &bin, 6).unwrap().values().unwrap(), [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    let mut pairs = [[0.0f32; 2]; 2];
    Accessor::of(&document, &bin, 7).unwrap().floats(1..3, &mut pairs).unwrap();
    assert_eq!(pairs, [[1.0, 2.0], [3.0, 4.0]]);
}
