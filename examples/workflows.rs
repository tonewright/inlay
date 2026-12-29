// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Run with cargo run --locked --example workflows. All six operations use a synthetic input.
#[path = "triangle.rs"]
mod sample;
use inlay::{GeometryReader, Limits, Parsed, ReadError};
use std::io::{BufWriter, Write};

fn read_mesh(bytes: &[u8]) -> Result<(), ReadError> {
    let reader = GeometryReader::of(bytes)?;
    assert_eq!(reader.positions(0)?.len(), 3);
    assert_eq!(reader.triangle_indices(0, 0)?, [0, 1, 2]);
    Ok(())
}

fn read_custom_attribute(bytes: &[u8]) -> Result<(), ReadError> {
    let model = Parsed::validated(bytes)?;
    assert_eq!(model.vertex_ids(0, 0, "_VERTEX_ID")?, [7, 42, 7]);
    Ok(())
}

fn edit_positions(bytes: &[u8]) -> Result<(), ReadError> {
    let model = Parsed::validated(bytes)?;
    let mut points = model.positions(0)?;
    points[2][1] += 0.25;
    let changed = model.positions_to_bytes(0, &points)?;
    let result = Parsed::validated(&changed)?;
    Parsed::of(bytes)?.check_position_changes(&result, 0)?;
    assert_eq!(result.positions(0)?, points);
    Ok(())
}

fn add_morph(bytes: &[u8]) -> Result<(), ReadError> {
    let mut model = Parsed::validated(bytes)?;
    let deltas = [[0.; 3], [0.1, 0., 0.], [0.; 3]];
    assert_eq!(model.append_position_morph(0, "Shift", 0., &deltas)?, 1);
    model.validate()?;
    assert_eq!(model.morph_positions(0, 0, 0)?.values()?, deltas.concat());
    Ok(())
}

#[cfg(feature = "editable")]
fn edit_json(bytes: &[u8]) -> Result<(), ReadError> {
    let mut model = inlay::Editable::of(bytes)?;
    model.document_mut()["meshes"][0]["name"] = "Sail".into();
    let output = model.to_bytes()?;
    let result = Parsed::validated(&output)?;
    assert_eq!(result.mesh_index("Sail")?, 0);
    assert_eq!(&*result.bin().whole(), model.bin());
    Ok(())
}

fn stream(bytes: &[u8], destination: impl Write) -> Result<(), ReadError> {
    let limits = Limits { json_bytes: 8 << 20, decoded_bytes: 64 << 20, validation_elements: 20_000_000 };
    let model = Parsed::of_with_limits(bytes, limits)?;
    model.validate()?;
    let mut points = model.positions(0)?;
    for xyz in &mut points { xyz[1] += 0.1; }
    let mut writer = BufWriter::with_capacity(64 * 1024, destination);
    model.write_positions(0, &points, &mut writer)?;
    writer.flush()?;
    Ok(())
}

fn main() -> std::process::ExitCode {
    sample::report("workflows", run())
}

fn run() -> Result<(), ReadError> {
    let bytes = sample::build(Some([7., 42., 7.]))?.to_bytes()?;
    read_mesh(&bytes)?;
    read_custom_attribute(&bytes)?;
    edit_positions(&bytes)?;
    add_morph(&bytes)?;
    #[cfg(feature = "editable")]
    edit_json(&bytes)?;
    stream(&bytes, std::io::sink())?;
    println!("All enabled GLB workflows passed");
    Ok(())
}
