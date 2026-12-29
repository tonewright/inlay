// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

#![no_main]

use inlay::{GeometryReader, Metadata, Parsed};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    if bytes.len() > 65_536 { return; }
    let _ = Metadata::read(bytes, 65_536);
    if let Ok(mut edit) = inlay::Editable::of(bytes) {
        assert_eq!(&*edit.bytes().unwrap(), bytes);
        edit.document_mut()["asset"]["generator"] = "Test".into();
        if let Ok(changed) = edit.bytes() {
            let reopened = inlay::Editable::of(&changed).unwrap();
            assert_eq!(edit.bin(), reopened.bin());
        }
    }
    let fast = GeometryReader::of(bytes);
    let Ok(p) = Parsed::of(bytes) else { return };
    assert_eq!(p.to_bytes().unwrap(), bytes);
    if let Some(accessors) = p.document()["accessors"].as_array() {
        let total = accessors.iter().try_fold(0u64, |sum, a| sum.checked_add(a["count"].as_u64()?));
        if total.is_none_or(|n| n > 65_536) { return; }
    }
    if let Ok(mut s)=p.samplers(0,65536) && s.load(0).is_ok() {
        for property in [inlay::Property::Rotation,inlay::Property::Translation,inlay::Property::Weights(1)] {
            if let Ok(t)=s.track(0,property) {
                for k in t.keys() { assert!(k.value.iter().all(|v|v.is_finite())); }
                let _=t.key_at(0.);
            }
        }
    }
    let _ = inlay::accessor_uses(p.document(), |_,_| Ok(()));
    let _ = inlay::instance_counts(p.document(), |_| Ok(()));
    if let Ok(plan) = p.mesh_copy(0) {
        let len = plan.byte_length();
        let (mut mesh, part) = plan.into_parts().unwrap();
        assert_eq!(part.byte_length(), len);
        inlay::Bin::default().append_mesh(&mut mesh, part).unwrap();
    }
    let mut edit = Parsed::of(bytes).unwrap();
    if edit.remap_morph_targets(&[inlay::MorphRemap { mesh:0, keep:&[] }]).is_err() {
        assert_eq!(edit.to_bytes().unwrap(), bytes);
    }
    let _ = p.check_skin_edit(0,0);
    let mut animated = Parsed::of(bytes).unwrap();
    if animated.remap_animated_morph_targets(&[inlay::MorphRemap { mesh:0, keep:&[(0,"A")] }]).is_err() {
        assert_eq!(animated.to_bytes().unwrap(),bytes);
    }
    let Ok(geometry)=p.checked_geometry() else { return };
    if let Ok(list)=geometry.primitives(0) && let Some(p)=list.first()
        && let Some(a)=p.target(0,"POSITION") {
        let mut rows=vec![[0.;3];a.count()];
        a.visit_moved(|id,v| {rows[id as usize]=v;Ok(())}).unwrap();
        assert_eq!(rows.as_flattened(),a.values().unwrap());
        if !rows.is_empty() {
            let ids = [(rows.len()-1) as u32,0,0];
            let mut out = [[0.;3];3];
            a.gather_floats(&ids,&mut out).unwrap();
            assert_eq!(out,ids.map(|i| rows[i as usize]));
        }
    }
    let _ = p.validate_references();
    if let Ok(primitives) = p.primitives(0) && let Some(first) = primitives.first() {
        let bin = p.bin().whole();
        if let Ok(unchanged) = inlay::edit_rows(p.document(), &bin, bin.len(), |r|
            r.transform::<3>(first.positions, |xyz| xyz)) {
            assert_eq!(unchanged, &*bin);
        }
        if let Ok(indices) = p.triangle_indices(0, 0) {
            assert_eq!(p.check_triangles(0, 0).unwrap(), indices.len()/3);
        }
    }
    if let Ok(points) = p.positions(0) {
        if let Ok(fast) = fast {
            let other = fast.positions(0).unwrap();
            assert!(points.iter().flatten().zip(other.iter().flatten()).all(|(a,b)| a.to_bits() == b.to_bits()));
            assert_eq!(points.len(), other.len());
        }
        if p.check_position_edit(0).is_ok() {
            assert_eq!(p.positions_to_bytes(0, &points).unwrap(), bytes);
        }
    }
});
