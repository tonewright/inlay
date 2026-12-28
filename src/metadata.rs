// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! A typed, read-only projection of GLB metadata. Skips binary data and unrelated JSON.

use crate::glb::JSON_OFFSET;
use std::io::Read;
use serde::Deserialize;
use crate::{ReadError, budget};

/// Names, references and primitive counts, in document order. Does not verify binary geometry.
///
/// ```
/// use inlay::Metadata;
/// let mut bytes = vec![];
/// inlay::glb::write(&mut bytes, r#"{"asset":{"version":"2.0"},"nodes":[{"name":"Rig"}]}"#,
///                   0, std::iter::empty())?;
/// let meta = Metadata::read(&bytes[..], 4096)?;
/// assert_eq!(meta.nodes[0].name.as_deref(), Some("Rig"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Deserialize)]
pub struct Metadata {
    asset: Asset,
    /// Mesh records. A mesh can be referenced by several nodes.
    #[serde(default)]
    pub meshes: Vec<MeshInfo>,
    /// Nodes in the original order, including nodes with no mesh.
    #[serde(default)]
    pub nodes: Vec<NodeInfo>,
}

#[derive(Debug, Deserialize)]
struct Asset { version: String }

/// A mesh name and its primitive count.
#[derive(Debug, Deserialize)]
pub struct MeshInfo {
    /// Author-provided name, which need not be unique.
    pub name: Option<String>,
    /// Primitive count without allocating a table of attribute records.
    #[serde(rename = "primitives", deserialize_with = "count")]
    pub primitive_count: usize,
}

fn count<'de, D: serde::Deserializer<'de>>(d: D) -> Result<usize, D::Error> {
    use serde::de::{IgnoredAny, SeqAccess, Visitor};
    struct Count;
    impl<'de> Visitor<'de> for Count {
        type Value = usize;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("primitive array") }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<usize, A::Error> {
            let mut n = 0;
            while seq.next_element::<IgnoredAny>()?.is_some() { n += 1; }
            Ok(n)
        }
    }
    d.deserialize_seq(Count)
}

/// Node labels and optional indices in the mesh and skin tables.
#[derive(Debug, Deserialize)]
pub struct NodeInfo {
    /// Original node name.
    pub name: Option<String>,
    /// Index into the document's meshes.
    pub mesh: Option<usize>,
    /// Index into the document's skins.
    pub skin: Option<usize>,
}

/// Number of bytes through the end of the JSON chunk, including the 20-byte header.
/// Checks framing and the padded JSON budget before a prefix reader requests more bytes.
pub fn json_prefix_len(header: &[u8], max_json_bytes: usize) -> Result<usize, ReadError> {
    let (_, len) = crate::parsed::header(header)?;
    budget(len, 1, max_json_bytes)?;
    Ok(JSON_OFFSET + len)
}

/// Deserialize any owned JSON projection. Stops before the BIN header and checks
/// the padded JSON budget before allocating. Does not verify payloads or asset version.
///
/// ```
/// # fn example(bytes: &[u8]) -> Result<(), inlay::ReadError> {
/// let doc: serde_json::Value = inlay::read_json(bytes, 8 << 20)?;
/// println!("{}", doc["extras"]);
/// # Ok(()) }
/// ```
pub fn read_json<T: serde::de::DeserializeOwned>(mut reader: impl Read, max_json_bytes: usize) -> Result<T, ReadError> {
    let mut header = [0; JSON_OFFSET];
    reader.read_exact(&mut header)?;
    let len = json_prefix_len(&header, max_json_bytes)? - JSON_OFFSET;
    let mut json = vec![0; len];
    reader.read_exact(&mut json)?;
    serde_json::from_slice(&json).map_err(|e| ReadError::Malformed(e.to_string()))
}

impl Metadata {
    /// Read exactly the first 20 bytes and the padded JSON block from a reader.
    /// Check the caller's byte limit before allocating. Leave the BIN header unread.
    pub fn read(reader: impl Read, max_json_bytes: usize) -> Result<Self, ReadError> {
        Self::checked(read_json(reader, max_json_bytes)?)
    }

    /// Read names from a complete in-memory GLB without copying its JSON or BIN blocks.
    pub fn of(bytes: &[u8]) -> Result<Self, ReadError> {
        Self::of_with_limits(bytes, crate::Limits::default())
    }

    /// Apply the padded JSON byte limit before parsing. Other limits apply only to geometry readers.
    pub fn of_with_limits(bytes: &[u8], limits: crate::Limits) -> Result<Self, ReadError> {
        let json = &bytes[crate::json_chunk(bytes)?];
        limits.json(json)?;
        Self::decode(json)
    }

    fn decode(json: &[u8]) -> Result<Self, ReadError> {
        let result: Self = serde_json::from_slice(json).map_err(|e| ReadError::Malformed(e.to_string()))?;
        Self::checked(result)
    }

    fn checked(result: Self) -> Result<Self, ReadError> {
        if result.asset.version != "2.0" {
            return Err(ReadError::Unsupported("asset version other than 2.0".into()));
        }
        Ok(result)
    }
}

/// Decode a GLB prefix without copying the JSON or requesting a BIN payload.
/// Use [json_prefix_len] to determine the exact number of bytes to read.
pub fn prefix_json<'a, T: serde::Deserialize<'a>>(prefix: &'a [u8], max_json_bytes: usize) -> Result<T, ReadError> {
    let end = json_prefix_len(prefix, max_json_bytes)?;
    let bytes = prefix.get(JSON_OFFSET..end).ok_or_else(|| ReadError::Malformed("truncated GLB prefix".into()))?;
    serde_json::from_slice(bytes).map_err(|e| ReadError::Malformed(e.to_string()))
}
