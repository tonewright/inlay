// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Write three validated GLBs to a caller-supplied scratch folder.
use std::{borrow::Cow, error::Error, fs, path::PathBuf};
use inlay::{Bin, Dimensions, Parsed, bin::JointWidth};
use serde_json::{json, Map};

/// Assemble a skinned triangle from local coordinates, using column-major inverse binds.
#[cfg(test)]
pub fn triangle() -> Parsed<'static> { build(None).unwrap() }

/// Build a skinned triangle with optional float32 vertex IDs.
pub fn build(ids: Option<[f32; 3]>) -> Result<Parsed<'static>, inlay::ReadError> {
    let mut b = Bin::default();
    let mut attrs = Map::new();
    let pos = b.floats(Dimensions::Vec3, 3, |out| out.copy_from_slice(&[0., 0., 0., 1., 0., 0., 0., 1., 0.]))?;
    b.bound(pos, &[0.; 3], &[1., 1., 0.])?;
    attrs.insert("POSITION".into(), json!(pos));
    b.influences(&mut attrs, &[0; 12], &[1., 0., 0., 0.].repeat(3), 4, JointWidth::Narrowest)?;
    let corners = b.indices(3, &[0, 1, 2])?;
    let bind = b.inverse_binds(&[[1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.]])?;
    if let Some(ids) = ids {
        let id = b.floats(Dimensions::Scalar, ids.len(), |out| out.copy_from_slice(&ids))?;
        attrs.insert("_VERTEX_ID".into(), json!(id));
    }
    let doc = json!({"asset": {"version":"2.0"}, "buffers": [{"byteLength": b.byte_length() }],
        "bufferViews": b.views(), "accessors": b.accessors(), "scene": 0, "scenes": [{"nodes": [0, 1] }],
        "nodes": [{"mesh": 0, "skin": 0, "name":"Panel"}, {"name":"Root"}],
        "skins": [{"joints": [1], "inverseBindMatrices": bind }],
        "meshes": [{"name":"Panel", "primitives": [{"attributes": attrs, "indices": corners }] }] });
    Ok(Parsed::built(Cow::Owned(doc), b.into_pieces()))
}

#[allow(dead_code)]
fn main() -> std::process::ExitCode {
    report("triangle", run())
}

pub(crate) fn report(name: &str, result: Result<(), impl std::fmt::Display>) -> std::process::ExitCode {
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{name}: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let dir = PathBuf::from(std::env::args_os().nth(1).ok_or("supply an output directory")?);
    fs::create_dir_all(&dir)?;
    let source = build(None)?.to_bytes()?;
    let mut edited = Parsed::validated(&source)?;
    edited.append_position_morph(0, "Lift", 0.5, &[[0.; 3], [0.; 3], [0., 0., 0.25]])?;
    edited.validate()?;
    fs::write(dir.join("morph.glb"), edited.to_bytes()?)?;
    let mut points = edited.positions(0)?;
    points[1][0] = 2.;
    let out = edited.positions_to_bytes(0, &points)?;
    Parsed::validated(&out)?;
    fs::write(dir.join("edited.glb"), out)?;
    fs::write(dir.join("source.glb"), source)?;
    Ok(())
}
