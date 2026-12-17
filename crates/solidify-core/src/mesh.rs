// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Indexed triangle mesh and vertex welding.
//!
//! An STL file is a "triangle soup": every triangle repeats its three corners,
//! so nothing says which triangles touch. [`MeshBuilder`] welds identical
//! corners while the file is being read and produces an indexed [`Mesh`], from
//! which connectivity (edges, shells, holes) can be derived.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

/// Indexed triangle mesh.
///
/// Triangles list their corners counter-clockwise when seen from outside the
/// solid, so the right-hand rule gives the outward normal.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mesh {
    /// Unique vertex positions.
    pub vertices: Vec<[f32; 3]>,
    /// Triangles as triples of indices into [`Mesh::vertices`].
    pub triangles: Vec<[u32; 3]>,
    /// The step the coordinates were rounded to in the file they were read from, when
    /// that was coarser than an `f32` (a text file written with six significant digits
    /// or four decimals), and `0.0` when it is not known or no finer than an `f32`.
    pub resolution: f64,
    /// Where the numbers of [`Mesh::vertices`] stand in the file they were read from: add this
    /// to a vertex to get its position there. A model of a text format (ASCII STL, PLY, 3MF)
    /// that stands far from its origin is read from its numbers as `f64` with a round centre
    /// taken off before they are rounded to `f32` (see `position.rs`), so the faces are
    /// recognised from small, finely rounded numbers; the finished faces are moved back by this
    /// offset. `[0.0; 3]` for a mesh that is where its file puts it: a binary file, a part
    /// near its origin, a mesh made in memory.
    pub offset: [f64; 3],
}

impl Mesh {
    /// Number of triangles.
    pub fn triangle_count(&self) -> usize {
        self.triangles.len()
    }

    /// Number of unique vertices.
    pub fn vertex_count(&self) -> usize {
        self.vertices.len()
    }

    /// Corner coordinates of triangle `index`.
    ///
    /// # Panics
    /// Panics if `index` is out of range.
    pub fn triangle_corners(&self, index: usize) -> [[f32; 3]; 3] {
        let [a, b, c] = self.triangles[index];
        [
            self.vertices[a as usize],
            self.vertices[b as usize],
            self.vertices[c as usize],
        ]
    }

    /// Adds the triangles of `other` after those of this mesh, with vertices of their own: nothing is
    /// welded across the two, so shells that touch stay two shells. The resolution and the offset stay
    /// those of this mesh (the caller puts both meshes in one frame).
    pub(crate) fn append(&mut self, other: Mesh) {
        let base =
            u32::try_from(self.vertices.len()).expect("mesh has more than u32::MAX vertices");
        self.vertices.extend(other.vertices);
        self.triangles
            .extend(other.triangles.into_iter().map(|t| t.map(|i| i + base)));
    }
}

/// Builds a [`Mesh`] triangle by triangle, welding identical vertices.
///
/// Two vertices are merged only when their coordinates are bit-for-bit equal
/// (`0.0` and `-0.0` count as equal). That is exactly what well-formed STL
/// files contain; tolerance-based welding is a later feature.
#[derive(Debug, Default)]
pub struct MeshBuilder {
    mesh: Mesh,
    lookup: HashMap<[u32; 3], u32, BuildHasherDefault<FastHasher>>,
}

impl MeshBuilder {
    /// Creates an empty builder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a builder with room for `triangles` triangles.
    ///
    /// A closed surface has roughly one vertex for every two triangles, which
    /// is what the vertex storage is sized for.
    pub fn with_capacity(triangles: usize) -> Self {
        let vertices = triangles / 2 + 8;
        Self {
            mesh: Mesh {
                vertices: Vec::with_capacity(vertices),
                triangles: Vec::with_capacity(triangles),
                resolution: 0.0,
                offset: [0.0; 3],
            },
            lookup: HashMap::with_capacity_and_hasher(vertices, Default::default()),
        }
    }

    /// Adds a triangle, reusing vertices that already exist.
    ///
    /// Coordinates must be finite; the parsers reject anything else before
    /// getting here.
    pub fn push_triangle(&mut self, corners: [[f32; 3]; 3]) {
        let a = self.vertex_index(corners[0]);
        let b = self.vertex_index(corners[1]);
        let c = self.vertex_index(corners[2]);
        self.mesh.triangles.push([a, b, c]);
    }

    /// Finishes the build and returns the mesh.
    pub fn finish(mut self) -> Mesh {
        self.mesh.vertices.shrink_to_fit();
        self.mesh.triangles.shrink_to_fit();
        self.mesh
    }

    fn vertex_index(&mut self, position: [f32; 3]) -> u32 {
        // `+ 0.0` turns -0.0 into +0.0 so both zeros weld together.
        let key = position.map(|c| (c + 0.0).to_bits());
        let next = self.mesh.vertices.len();
        *self.lookup.entry(key).or_insert_with(|| {
            self.mesh.vertices.push(position);
            u32::try_from(next).expect("mesh has more than u32::MAX vertices")
        })
    }
}

/// Small, fast, non-cryptographic hasher for vertex keys.
///
/// The standard SipHash is built to resist hostile input, which a local mesh
/// converter does not need, and is several times slower on millions of keys.
/// A multiplicative mix followed by a murmur-style finalizer keeps the bucket
/// distribution good even when the low mantissa bits are all zero (very common
/// in CAD coordinates such as `0.5` or `2.0`).
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct FastHasher(u64);

const MIX: u64 = 0x517c_c1b7_2722_0a95;

impl FastHasher {
    #[inline]
    fn add(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(MIX);
    }
}

impl Hasher for FastHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut chunks = bytes.chunks_exact(8);
        for chunk in &mut chunks {
            self.add(u64::from_le_bytes(chunk.try_into().unwrap()));
        }
        let rest = chunks.remainder();
        if !rest.is_empty() {
            let mut buf = [0u8; 8];
            buf[..rest.len()].copy_from_slice(rest);
            self.add(u64::from_le_bytes(buf));
        }
    }

    #[inline]
    fn write_u32(&mut self, value: u32) {
        self.add(u64::from(value));
    }

    #[inline]
    fn write_u64(&mut self, value: u64) {
        self.add(value);
    }

    #[inline]
    fn write_usize(&mut self, value: usize) {
        self.add(value as u64);
    }

    #[inline]
    fn finish(&self) -> u64 {
        let mut h = self.0;
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        h ^= h >> 33;
        h = h.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        h ^ (h >> 33)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::unit_cube;

    #[test]
    fn shared_corners_are_welded() {
        let mut b = MeshBuilder::new();
        b.push_triangle([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);
        b.push_triangle([[1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]]);
        let mesh = b.finish();
        assert_eq!(mesh.vertex_count(), 4);
        assert_eq!(mesh.triangle_count(), 2);
        assert_eq!(mesh.triangles[0], [0, 1, 2]);
        assert_eq!(mesh.triangles[1], [1, 3, 2]);
    }

    #[test]
    fn negative_zero_welds_with_positive_zero() {
        let mut b = MeshBuilder::new();
        b.push_triangle([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);
        b.push_triangle([[-0.0, -0.0, -0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
        assert_eq!(b.finish().vertex_count(), 4);
    }

    #[test]
    fn cube_has_eight_vertices_and_twelve_triangles() {
        let mut b = MeshBuilder::with_capacity(12);
        for t in unit_cube() {
            b.push_triangle(t);
        }
        let mesh = b.finish();
        assert_eq!(mesh.vertex_count(), 8);
        assert_eq!(mesh.triangle_count(), 12);
    }

    #[test]
    fn appended_meshes_keep_their_vertices_apart() {
        let mut first = MeshBuilder::new();
        first.push_triangle([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);
        let mut second = MeshBuilder::new();
        second.push_triangle([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        let mut mesh = first.finish();
        mesh.append(second.finish());
        // The corners that the two share by position are not welded.
        assert_eq!((mesh.vertex_count(), mesh.triangle_count()), (6, 2));
        assert_eq!(mesh.triangles[1], [3, 4, 5]);
    }

    #[test]
    fn triangle_corners_round_trip() {
        let tri = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 3.0, 0.0]];
        let mut b = MeshBuilder::new();
        b.push_triangle(tri);
        assert_eq!(b.finish().triangle_corners(0), tri);
    }

    #[test]
    fn round_coordinates_stay_distinct() {
        // Coordinates such as 0.5 or 2.0 have all-zero low mantissa bits: make
        // sure the hasher never merges distinct vertices (speed is measured
        // separately on large files).
        let mut b = MeshBuilder::new();
        for i in 0..64 {
            let x = i as f32 * 0.5;
            b.push_triangle([[x, 0.0, 0.0], [x, 1.0, 0.0], [x, 0.0, 1.0]]);
        }
        assert_eq!(b.finish().vertex_count(), 64 * 3);
    }
}
