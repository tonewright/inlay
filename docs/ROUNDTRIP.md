# Consumer comparisons

**Status — record · 2026-12-24.** An isolated Rust probe exercised the two consumer revisions in [provenance](PROVENANCE.md) with Inlay on Windows. The projects retained their existing dependencies.

## Procedure

1. Use the synthetic `Sample` triangle in Cadenza's `tests/fixture/mod.rs`. Serialize its starting model once through Overtone.
2. Read the resulting bytes with Inlay. Check byte identity before editing. Set the first vertex's X coordinate to 0.125 or −0.25 for a new minimum.
3. Read the Inlay result with Overtone. Compare the positions and the entire binary chunk to Overtone's own edit. Check the source against the Inlay edit with `check_position_changes`.
4. For supported Cadenza inputs, capture the edit against the same source, replay it and compare all output bytes with Inlay's.
5. Exercise the storage and naming variants below. Keep all models local. The standalone [regressions](../tests/geometry.rs) cover the corresponding format behaviors without either host.

| Input | Result |
| --- | --- |
| First X set to 0.125 | Cadenza replay matched Inlay exactly. Overtone's numeric bounds matched but its JSON spelled integer bounds as floats. |
| First X set to −0.25 | Bounds changed and all three models matched byte for byte. |
| Different node and mesh names | Overtone selected the node and Cadenza selected the mesh. Inlay used index zero. Cadenza replay matched Inlay exactly. |
| Morph target also used the position accessor | Inlay and Cadenza rejected the edit. The original host writer accepted it. |
| Two primitives with separate positions | Inlay and Overtone agreed on positions and all binary bytes. Cadenza required a single primitive. |
| 16-byte vertex stride with four extra bytes | Inlay and Overtone preserved the extra bytes. Cadenza required packed positions. |

No native game export, real garment, Blender run, timing result or production dependency switch is claimed.

## 0.2 follow-up

The same six synthetic cases reproduced the results above. An isolated Cadenza 8020076 adapter also passed
the 31 host and mesh-edit tests, the reference manifest, 381-move replay, and the 257-state control grid.
The corrected model, 13,478-offset controls and standalone output retained their expected hashes.
The adapter used shared storage validation for capture and full geometry validation for reference inspection.
Schema checks, fit identity, authored weight tolerance, topology digests and file publication stayed with the host.
See [performance](PERFORMANCE.md) for memory measurements.
