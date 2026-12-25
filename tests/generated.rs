// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Generated layout and corruption tests.
use inlay::Parsed;
mod cases;
use cases::cases;

#[test]
fn generated_edits_preserve_all_other_bytes_and_sparse_deltas() {
    cases::generated(|_, _, _, _, _| {});
}

#[path="../examples/triangle.rs"]
mod sample;

#[test]
fn accepted_mutations_round_trip_exactly() {
    let mut p = sample::triangle();
    p.append_position_morph(0, "Test", 0., &[[1.;3];3]).unwrap();
    let mut bytes = p.to_bytes().unwrap();
    for seed in 0..cases() * 4 {
        let at = (seed * 7919) % bytes.len();
        let mask = 1 << (seed % 8);
        bytes[at] ^= mask;
        if let Ok(model) = Parsed::validated(&bytes) {
            assert_eq!(model.to_bytes().unwrap(), bytes, "seed {seed}");
            if let Ok(points) = model.positions(0)
                && model.check_position_edit(0).is_ok() {
                assert_eq!(model.positions_to_bytes(0, &points).unwrap(), bytes, "seed {seed}");
            }
        }
        bytes[at] ^= mask;
    }
}
