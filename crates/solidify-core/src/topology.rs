// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Edge and shell tables of a closed, consistently oriented mesh.
//!
//! The STEP writer needs more than a list of triangles: one shared edge for
//! every pair of neighbouring triangles, and which triangles form each shell (a
//! separate piece of the model).

use crate::Mesh;
use crate::validate::DisjointSets;

/// One side of a triangle: the edge it lies on, and whether the triangle runs
/// along that edge from its lower to its higher vertex index.
pub(crate) type SideEdge = (u32, bool);

/// Connectivity of a closed mesh in which every edge belongs to two triangles.
#[derive(Debug)]
pub(crate) struct Topology {
    /// Undirected edges as `[lower, higher]` vertex indices.
    pub edges: Vec<[u32; 2]>,
    /// The two triangles that share every edge.
    pub edge_triangles: Vec<[u32; 2]>,
    /// For every triangle, its three sides: side `k` runs from corner `k` to
    /// corner `k + 1`.
    pub sides: Vec<[SideEdge; 3]>,
    /// Shell number of every triangle.
    pub shell_of: Vec<u32>,
    /// Number of shells.
    pub shells: usize,
    /// The coordinates of each vertex as the shortest decimals that read back as the same `f32`
    /// ([`crate::step::format::snap`]), found when a build of the faces first needs them: every build needs the same ones.
    pub snapped: Vec<std::sync::OnceLock<[f64; 3]>>,
}

#[derive(Clone, Copy)]
struct Use {
    /// `(lower vertex << 32) | higher vertex`.
    key: u64,
    triangle: u32,
    side: u8,
    forward: bool,
}

impl Topology {
    /// Builds the tables, or says why the mesh is not a closed, consistently
    /// oriented surface (every edge shared by exactly two triangles that run
    /// along it in opposite directions).
    pub(crate) fn build(mesh: &Mesh) -> Result<Self, String> {
        let count = mesh.triangles.len();
        let mut uses = Vec::with_capacity(count * 3);
        for (index, &[a, b, c]) in mesh.triangles.iter().enumerate() {
            if a == b || b == c || c == a {
                return Err(format!("triangle {index} repeats a corner"));
            }
            for (side, (from, to)) in [(a, b), (b, c), (c, a)].into_iter().enumerate() {
                let (low, high, forward) = if from < to {
                    (from, to, true)
                } else {
                    (to, from, false)
                };
                uses.push(Use {
                    key: (u64::from(low) << 32) | u64::from(high),
                    triangle: index as u32,
                    side: side as u8,
                    forward,
                });
            }
        }
        uses.sort_unstable_by_key(|u| u.key);

        let mut edges = Vec::with_capacity(uses.len() / 2);
        let mut edge_triangles = Vec::with_capacity(uses.len() / 2);
        let mut sides = vec![[(0u32, false); 3]; count];
        let mut joined = DisjointSets::new(count);
        for group in uses.chunk_by(|x, y| x.key == y.key) {
            let [first, second] = group else {
                return Err(format!(
                    "an edge is used by {} triangle(s) instead of 2",
                    group.len()
                ));
            };
            if first.forward == second.forward {
                return Err("two neighbouring triangles face opposite ways".into());
            }
            let id = edges.len() as u32;
            edges.push([(first.key >> 32) as u32, first.key as u32]);
            edge_triangles.push([first.triangle, second.triangle]);
            for u in [first, second] {
                sides[u.triangle as usize][usize::from(u.side)] = (id, u.forward);
            }
            joined.union(first.triangle, second.triangle);
        }

        // Number the shells in order of their first triangle.
        let mut label_of_root = vec![u32::MAX; count];
        let mut shell_of = Vec::with_capacity(count);
        let mut shells = 0;
        for triangle in 0..count as u32 {
            let root = joined.find(triangle) as usize;
            if label_of_root[root] == u32::MAX {
                label_of_root[root] = shells as u32;
                shells += 1;
            }
            shell_of.push(label_of_root[root]);
        }
        Ok(Topology {
            edges,
            edge_triangles,
            sides,
            shell_of,
            shells,
            snapped: (0..mesh.vertices.len())
                .map(|_| Default::default())
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MeshBuilder;
    use crate::testutil::unit_cube;

    fn mesh_of(triangles: &[[[f32; 3]; 3]]) -> Mesh {
        let mut builder = MeshBuilder::new();
        for t in triangles {
            builder.push_triangle(*t);
        }
        builder.finish()
    }

    #[test]
    fn a_cube_has_eighteen_edges_each_used_in_both_directions() {
        let mesh = mesh_of(&unit_cube());
        let t = Topology::build(&mesh).unwrap();
        assert_eq!((t.edges.len(), t.sides.len(), t.shells), (18, 12, 1));
        // Euler: V - E + F = 2 for a closed surface of genus 0.
        assert_eq!(mesh.vertex_count() as i64 - 18 + 12, 2);
        let mut forward = [0; 18];
        let mut backward = [0; 18];
        for triangle in &t.sides {
            for &(edge, fwd) in triangle {
                if fwd {
                    forward[edge as usize] += 1;
                } else {
                    backward[edge as usize] += 1;
                }
            }
        }
        assert!(forward.iter().all(|&n| n == 1) && backward.iter().all(|&n| n == 1));
    }

    #[test]
    fn edges_list_the_lower_vertex_first_and_match_the_triangle_sides() {
        let mesh = mesh_of(&unit_cube());
        let t = Topology::build(&mesh).unwrap();
        for (index, triangle) in mesh.triangles.iter().enumerate() {
            for side in 0..3 {
                let (from, to) = (triangle[side], triangle[(side + 1) % 3]);
                let (edge, forward) = t.sides[index][side];
                let [low, high] = t.edges[edge as usize];
                assert!(low < high);
                assert_eq!(forward, from < to);
                assert_eq!([low, high], [from.min(to), from.max(to)]);
            }
        }
    }

    #[test]
    fn separate_pieces_are_separate_shells() {
        let mut triangles = unit_cube();
        triangles.extend(
            unit_cube()
                .iter()
                .map(|t| t.map(|v| [v[0] + 5.0, v[1], v[2]])),
        );
        let t = Topology::build(&mesh_of(&triangles)).unwrap();
        assert_eq!(t.shells, 2);
        assert_eq!(t.shell_of[0], 0);
        assert_eq!(t.shell_of[12], 1);
        assert_eq!(t.shell_of.iter().filter(|&&s| s == 0).count(), 12);
    }

    #[test]
    fn open_meshes_are_rejected() {
        let mut triangles = unit_cube();
        triangles.truncate(10);
        let message = Topology::build(&mesh_of(&triangles)).err().unwrap();
        assert!(message.contains("1 triangle"), "{message}");
    }

    #[test]
    fn a_flipped_triangle_is_rejected() {
        let mut triangles = unit_cube();
        triangles[0] = [triangles[0][0], triangles[0][2], triangles[0][1]];
        let message = Topology::build(&mesh_of(&triangles)).err().unwrap();
        assert!(message.contains("opposite ways"), "{message}");
    }

    #[test]
    fn a_triangle_repeating_a_corner_is_rejected() {
        let mesh = Mesh {
            vertices: vec![[0.0; 3], [1.0, 0.0, 0.0]],
            triangles: vec![[0, 0, 1]],
            ..Default::default()
        };
        assert!(Topology::build(&mesh).err().unwrap().contains("repeats"));
    }
}
