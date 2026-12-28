// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Ordered scene facts. No coordinate conversion, evaluation, welding or renaming.
use crate::format::mode;
use serde_json::Value;
use crate::{Parsed, ReadError, invalid, budget};

type Result<T> = std::result::Result<T, ReadError>;

/// Local transform as authored. A missing transform reads as identity TRS.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Transform {
    /// Column-major matrix, preserved without decomposition.
    Matrix([f32; 16]),
    /// Translation, quaternion in XYZW order and scale.
    Trs {
        /// Mesh-local displacement.
        translation: [f32; 3],
        /// Quaternion, scalar last.
        rotation: [f32; 4],
        /// Per-axis scale.
        scale: [f32; 3],
    },
}

impl Transform {
    /// Compose the local column-major matrix in translation, rotation, scale order.
    /// Uses the supplied XYZW quaternion without renormalizing it.
    pub fn matrix(self) -> [f32; 16] {
        let (translation, [x, y, z, w], [a, b, c]) = match self {
            Self::Matrix(m) => return m,
            Self::Trs { translation, rotation, scale } => (translation, rotation, scale),
        };
        [
            a*(1.-2.*(y*y+z*z)), a*2.*(x*y+w*z), a*2.*(x*z-w*y), 0.,
            b*2.*(x*y-w*z), b*(1.-2.*(x*x+z*z)), b*2.*(y*z+w*x), 0.,
            c*2.*(x*z+w*y), c*2.*(y*z-w*x), c*(1.-2.*(x*x+y*y)), 0.,
            translation[0], translation[1], translation[2], 1.,
        ]
    }
}

/// A borrowed scene node and its optional mesh, skin and parent links.
#[derive(Debug, PartialEq)]
pub struct Node<'a> {
    /// Original node index.
    pub index: usize,
    /// Optional node label, independent of the mesh name.
    pub name: Option<&'a str>,
    /// Mesh index, if present.
    pub mesh: Option<usize>,
    /// Skin palette index, if present.
    pub skin: Option<usize>,
    /// Parent index, or None at a root.
    pub parent: Option<usize>,
    /// Local transform without axis conversion.
    pub transform: Transform,
    /// Per-instance override. None uses the mesh defaults.
    pub weights: Option<Vec<f32>>,
}

/// One primitive's layout and its location in the original document.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Primitive {
    /// glTF mode, defaulting to 4 for triangles.
    pub mode: u32,
    /// Accessor index for the position attribute.
    pub positions: usize,
    /// Accessor index for corner order, absent for unindexed geometry.
    pub indices: Option<usize>,
    /// Number of vertices in this primitive.
    pub vertices: usize,
    /// Physical byte step, or the packed width for implicit data.
    pub stride: usize,
    /// Number of morph targets.
    pub targets: usize,
}

fn floats(v: &Value, path: &str, limit: usize) -> Result<Vec<f32>> {
    let bad = || invalid(path, "expected finite numeric array");
    let numbers = v.as_array().ok_or_else(bad)?;
    budget(numbers.len(), 4, limit)?;
    numbers.iter().map(|n| n.as_f64()
        .map(|x| x as f32).filter(|x| x.is_finite()).ok_or_else(bad)).collect()
}

fn values<const N: usize>(n: &Value, path: &str, key: &str, default: [f32; N]) -> Result<[f32; N]> {
    let Some(v) = n.get(key) else { return Ok(default) };
    let field = format!("{path}/{key}");
    let values = v.as_array().filter(|a| a.len() == N)
        .ok_or_else(|| invalid(&field, format!("expected {N} values")))?;
    let mut out = [0.; N];
    for (slot, value) in out.iter_mut().zip(values) {
        *slot = value.as_f64().map(|x| x as f32).filter(|x| x.is_finite())
            .ok_or_else(|| invalid(&field, "expected finite components"))?;
    }
    Ok(out)
}

pub(crate) fn transform(n: &Value, path: &str) -> Result<Transform> {
    if n.get("matrix").is_some() {
        if ["translation", "rotation", "scale"].iter().any(|k| n.get(k).is_some()) {
            return Err(invalid(path, "matrix and TRS cannot be combined"));
        }
        Ok(Transform::Matrix(values(n, path, "matrix", [0.; 16])?))
    } else {
        Ok(Transform::Trs {
            translation: values(n, path, "translation", [0.; 3])?,
            rotation: values(n, path, "rotation", [0., 0., 0., 1.])?,
            scale: values(n, path, "scale", [1.; 3])?,
        })
    }
}

pub(crate) fn array<'a>(parent: &'a Value, key: &str) -> Result<&'a [Value]> {
    match parent.get(key) {
        None => Ok(&[]),
        Some(Value::Array(a)) => Ok(a),
        _ => Err(invalid(format!("/{key}"), "expected an array")),
    }
}

pub(crate) fn index(v: &Value, size: usize, path: &str) -> Result<usize> {
    v.as_u64().and_then(|i| usize::try_from(i).ok()).filter(|&i| i < size)
        .ok_or_else(|| invalid(path, format!("invalid index {v} for {size} entries")))
}

pub(crate) fn primitive_mode(p: &Value) -> Result<u32> {
    let Some(value) = p.get("mode") else { return Ok(mode::TRIANGLES as u32) };
    Ok(index(value, mode::TRIANGLE_FAN as usize + 1, "mode")? as u32)
}

/// Resolve a forest in file order. Reject missing children, multiple parents and cycles.
pub fn node_parents(nodes: &[Value]) -> Result<Vec<Option<usize>>> {
    let mut parents = vec![None; nodes.len()];
    for (i, n) in nodes.iter().enumerate() {
        for c in array(n, "children")? {
            let j = index(c, nodes.len(), "children")?;
            if parents[j].replace(i).is_some() { return Err(invalid("/nodes", "multiple parents")); }
        }
    }
    let mut state = vec![0u8; nodes.len()];
    for i in 0..nodes.len() {
        let mut at = Some(i);
        while let Some(j) = at {
            match state[j] {
                2 => break,
                1 => return Err(invalid("/nodes", "cycle in node hierarchy")),
                _ => state[j] = 1,
            }
            at = parents[j];
        }
        let mut at = Some(i);
        while let Some(j) = at {
            if state[j] == 2 { break; }
            state[j] = 2;
            at = parents[j];
        }
    }
    Ok(parents)
}

/// Resolve the ordered node indices of a skin object against a node count.
pub fn joint_indices(skin: &Value, nodes: usize, limits: crate::Limits) -> Result<Vec<usize>> {
    let joints = array(skin, "joints")?;
    if joints.is_empty() { return Err(invalid("/skins", "missing joints")); }
    budget(joints.len(), std::mem::size_of::<usize>(), limits.decoded_bytes)?;
    joints.iter().map(|j| index(j, nodes, "/skins/joints")).collect()
}

impl Parsed<'_> {
    /// Mesh names in storage order, with None for unnamed meshes.
    pub fn mesh_names(&self) -> Result<Vec<Option<&str>>> {
        array(self.document(), "meshes")?.iter().enumerate().map(|(i, m)|m.get("name")
            .map(|n| n.as_str().ok_or_else(|| invalid(format!("/meshes/{i}/name"), "invalid name"))).transpose()).collect()
    }

    /// Return nodes in document order with parent indices. Cycles are rejected.
    pub fn nodes(&self) -> Result<Vec<Node<'_>>> {
        let doc = self.document();
        let nodes = array(doc, "nodes")?;
        let parents = node_parents(nodes)?;
        let meshes = array(doc, "meshes")?.len();
        let skins = array(doc, "skins")?.len();
        nodes.iter().enumerate().map(|(i, n)| {
            let path = format!("/nodes/{i}");
            Ok(Node {
                index: i,
                name: n.get("name").map(|v| v.as_str().ok_or_else(|| invalid(&path, "invalid name"))).transpose()?,
                mesh: n.get("mesh").map(|v| index(v, meshes, &path)).transpose()?,
                skin: n.get("skin").map(|v| index(v, skins, &path)).transpose()?,
                parent: parents[i],
                transform: transform(n, &path)?,
                weights: n.get("weights").map(|v| floats(v, &path, self.limits.decoded_bytes)).transpose()?,
            })
        }).collect()
    }

    /// Return the stored mesh-level default weights, if present.
    pub fn mesh_weights(&self, mesh: usize) -> Result<Option<Vec<f32>>> {
        let m = array(self.document(), "meshes")?.get(mesh).ok_or_else(|| invalid("/meshes", "missing mesh"))?;
        m.get("weights").map(|v| floats(v, &format!("/meshes/{mesh}/weights"), self.limits.decoded_bytes)).transpose()
    }

    /// True if an animation track is present, without evaluating it.
    pub fn has_animations(&self) -> Result<bool> { Ok(!array(self.document(), "animations")?.is_empty()) }

    /// Original node indices in skin palette order.
    pub fn skin_joints(&self, skin: usize) -> Result<Vec<usize>> {
        let nodes = array(self.document(), "nodes")?.len();
        joint_indices(&self.document["skins"][skin], nodes, self.limits)
    }

    /// Primitive layout without loading vertex arrays. A mesh can contain multiple primitives.
    pub fn primitives(&self, mesh: usize) -> Result<Vec<Primitive>> {
        let primitives = array(&self.document["meshes"][mesh], "primitives")?;
        if primitives.is_empty() { return Err(invalid("/meshes", "missing primitives")); }
        let n = array(self.document(), "accessors")?.len();
        primitives.iter().map(|p| {
            let positions = index(&p["attributes"]["POSITION"], n, "POSITION")?;
            let a = self.accessor(positions)?;
            Ok(Primitive{
                mode: primitive_mode(p)?,
                positions,
                indices: p.get("indices").map(|v| index(v, n, "indices")).transpose()?,
                vertices: a.count(),
                stride: a.stride(),
                targets: array(p, "targets")?.len(),
            })
        }).collect()
    }

    /// Read one finite attribute with exact lane count. Normalized integer input is scaled as in glTF.
    /// No normal renormalization, coordinate conversion or UV flipping is performed.
    pub fn attribute_f32<const N: usize>(&self, mesh: usize, primitive: usize, name: &str) -> Result<Vec<[f32; N]>> {
        let a = self.attribute(mesh, primitive, name)?;
        if a.width() != N { return Err(invalid(name, "unexpected attribute width")); }
        budget(a.count(), N*4, self.limits.decoded_bytes)?;
        let mut out = vec![[0.; N]; a.count()];
        a.floats(0..a.count(), &mut out)?;
        if !out.iter().flatten().all(|v| v.is_finite()) { return Err(invalid(name, "nonfinite attribute")); }
        Ok(out)
    }
}
