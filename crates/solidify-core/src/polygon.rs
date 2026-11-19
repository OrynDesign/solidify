// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Cutting polygons into triangles, for the formats whose faces may have more than
//! three corners (OBJ, PLY), and the reading of a corner number that they share.

/// The most corners a face may have. Cutting a polygon into triangles takes time
/// that grows with the square of it (and the cube, for a spiky one).
pub(crate) const MAX_CORNERS: usize = 1000;

/// Cuts polygons into triangles by clipping ears.
///
/// The polygon is projected on the plane it lies in (the one that its Newell
/// normal is most nearly perpendicular to, so the projection is never edge-on) and
/// ears are clipped one at a time: a corner that turns the way the polygon turns,
/// whose triangle holds no other corner. That cuts a concave polygon correctly. It
/// also keeps every corner of the polygon as a corner of a triangle, which a
/// closed mesh needs: a corner that is dropped from one face is still a corner of
/// its neighbour, and the edge between them would be open.
///
/// A polygon that is degenerate (all its corners on a line, or twisted so that no
/// ear exists) is cut as a fan instead, whose zero-area triangles the conversion
/// reports and leaves out.
#[derive(Default)]
pub(crate) struct Cutter {
    flat: Vec<[f64; 2]>,
    ring: Vec<usize>,
}

fn cross(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

impl Cutter {
    /// The triangles of `polygon` (three corners or more), as indices into it, in
    /// `out`, wound like the polygon.
    pub(crate) fn cut(&mut self, polygon: &[[f32; 3]], out: &mut Vec<[usize; 3]>) {
        out.clear();
        let n = polygon.len();
        if n == 3 {
            out.push([0, 1, 2]);
            return;
        }
        // Newell's normal of the polygon, and the axis it points along most.
        let mut normal = [0f64; 3];
        for i in 0..n {
            let a = polygon[i].map(f64::from);
            let b = polygon[(i + 1) % n].map(f64::from);
            normal[0] += (a[1] - b[1]) * (a[2] + b[2]);
            normal[1] += (a[2] - b[2]) * (a[0] + b[0]);
            normal[2] += (a[0] - b[0]) * (a[1] + b[1]);
        }
        let axis = (0..3)
            .max_by(|&i, &j| normal[i].abs().total_cmp(&normal[j].abs()))
            .unwrap_or(2);
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        self.flat.clear();
        self.flat
            .extend(polygon.iter().map(|p| [f64::from(p[u]), f64::from(p[v])]));
        // Twice the signed area: which way the polygon turns in the projection.
        let area: f64 = (0..n)
            .map(|i| {
                let (a, b) = (self.flat[i], self.flat[(i + 1) % n]);
                a[0] * b[1] - a[1] * b[0]
            })
            .sum();
        let turn = if area >= 0.0 { 1.0 } else { -1.0 };

        self.ring.clear();
        self.ring.extend(0..n);
        // A convex quad can be cut along either diagonal. The shorter one is used (a
        // quad that is not quite flat then folds along its shorter diagonal, as
        // modelling programs cut it), whichever corner the file starts at.
        let mut first = 0;
        if n == 4 && self.is_ear(0, turn) && self.is_ear(1, turn) {
            let length = |a: usize, b: usize| -> f64 {
                (0..3)
                    .map(|c| (f64::from(polygon[a][c]) - f64::from(polygon[b][c])).powi(2))
                    .sum()
            };
            // Clipping the corner 0 leaves the diagonal 1-3, clipping 1 leaves 0-2.
            if length(0, 2) < length(1, 3) {
                first = 1;
            }
        }
        while self.ring.len() > 3 {
            let m = self.ring.len();
            let Some(k) = (0..m)
                .map(|i| (i + first) % m)
                .find(|&k| self.is_ear(k, turn))
            else {
                break;
            };
            first = 0;
            let m = self.ring.len();
            out.push([
                self.ring[(k + m - 1) % m],
                self.ring[k],
                self.ring[(k + 1) % m],
            ]);
            self.ring.remove(k);
        }
        // What is left is a triangle, or a polygon without an ear: a fan.
        for k in 1..self.ring.len() - 1 {
            out.push([self.ring[0], self.ring[k], self.ring[k + 1]]);
        }
    }

    /// Whether the corner at position `k` of the ring is an ear.
    fn is_ear(&self, k: usize, turn: f64) -> bool {
        let m = self.ring.len();
        let (i, j, l) = (
            self.ring[(k + m - 1) % m],
            self.ring[k],
            self.ring[(k + 1) % m],
        );
        let (a, b, c) = (self.flat[i], self.flat[j], self.flat[l]);
        if cross(a, b, c) * turn <= 0.0 {
            return false; // a reflex corner, or three corners on a line
        }
        // No other corner may lie in the triangle (on its border counts); a corner
        // at the same place as one of the three does not.
        self.ring.iter().all(|&o| {
            if o == i || o == j || o == l {
                return true;
            }
            let p = self.flat[o];
            if p == a || p == b || p == c {
                return true;
            }
            let inside = cross(a, b, p) * turn >= 0.0
                && cross(b, c, p) * turn >= 0.0
                && cross(c, a, p) * turn >= 0.0;
            !inside
        })
    }
}

/// A whole number with an optional sign, as a face corner is written.
pub(crate) fn whole(word: &[u8]) -> Option<i64> {
    let (negative, digits) = match word.first()? {
        b'-' => (true, &word[1..]),
        b'+' => (false, &word[1..]),
        _ => (false, word),
    };
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let mut value: i64 = 0;
    for &digit in digits {
        value = value
            .checked_mul(10)?
            .checked_add(i64::from(digit - b'0'))?;
    }
    Some(if negative { -value } else { value })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Twice the area of a triangle and the signed amount along `normal`.
    fn along(normal: [f64; 3], t: [[f32; 3]; 3]) -> f64 {
        let [a, b, c] = t.map(|p| p.map(f64::from));
        let (u, v) = (
            [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
            [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
        );
        let cross = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        cross[0] * normal[0] + cross[1] * normal[1] + cross[2] * normal[2]
    }

    /// Cuts `polygon` (in the plane `z = 0`, with the signed `area` that says which way
    /// it turns) and checks what must hold: every corner is a corner of a triangle, the
    /// triangles are wound like the polygon, and their areas add up to its area.
    fn check_cut(polygon: &[[f32; 3]], area: f64) -> Vec<[usize; 3]> {
        let mut out = Vec::new();
        Cutter::default().cut(polygon, &mut out);
        assert_eq!(out.len(), polygon.len() - 2, "{polygon:?}");
        for corner in 0..polygon.len() {
            assert!(
                out.iter().any(|t| t.contains(&corner)),
                "corner {corner} unused"
            );
        }
        let normal = [0.0, 0.0, area.signum()];
        let mut total = 0.0;
        for t in &out {
            let triangle = t.map(|i| polygon[i]);
            let twice = along(normal, triangle);
            assert!(
                twice > 0.0,
                "a triangle turns the wrong way: {t:?} in {polygon:?}"
            );
            total += twice / 2.0;
        }
        assert!(
            (total - area.abs()).abs() < 1e-6 * area.abs().max(1.0),
            "{total} against {area}"
        );
        out
    }

    fn flat(points: &[[f32; 2]]) -> Vec<[f32; 3]> {
        points.iter().map(|p| [p[0], p[1], 0.0]).collect()
    }

    #[test]
    fn convex_quads_are_cut_into_two_triangles_whichever_way_they_turn() {
        let square = flat(&[[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]]);
        check_cut(&square, 4.0);
        let reversed: Vec<_> = square.iter().rev().copied().collect();
        check_cut(&reversed, -4.0);
    }

    #[test]
    fn a_convex_quad_is_cut_along_its_shorter_diagonal_whichever_corner_it_starts_at() {
        // A kite: the diagonal 0-2 is 4 long, the diagonal 1-3 is 2 long.
        let kite = flat(&[[0.0, 0.0], [1.0, 1.0], [4.0, 0.0], [1.0, -1.0]]);
        for turn in 0..4 {
            let rotated: Vec<_> = (0..4).map(|k| kite[(k + turn) % 4]).collect();
            let mut out = Vec::new();
            Cutter::default().cut(&rotated, &mut out);
            // The two triangles share the edge between the corners that are 2 apart.
            let shared: Vec<usize> = (0..4)
                .filter(|c| out.iter().all(|t| t.contains(c)))
                .collect();
            assert_eq!(shared.len(), 2, "{turn}: {out:?}");
            let (a, b) = (rotated[shared[0]], rotated[shared[1]]);
            let length = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
            assert!((length - 2.0).abs() < 1e-6, "{turn}: cut along {length}");
            check_cut(&rotated, -4.0); // it turns clockwise
        }
        // A quad that is not flat folds along its shorter diagonal too.
        let bent = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.2],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.2],
        ];
        let mut out = Vec::new();
        Cutter::default().cut(&bent, &mut out);
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn concave_polygons_are_cut_without_leaving_their_outline() {
        // An arrowhead (a concave quad): the diagonal that would leave it is not used.
        let arrow = flat(&[[0.0, 0.0], [4.0, 2.0], [0.0, 4.0], [1.0, 2.0]]);
        check_cut(&arrow, 6.0); // a 4 by 4 triangle less a notch of 2
        // An L, and the same turned the other way.
        let l = flat(&[
            [0.0, 0.0],
            [2.0, 0.0],
            [2.0, 1.0],
            [1.0, 1.0],
            [1.0, 2.0],
            [0.0, 2.0],
        ]);
        check_cut(&l, 3.0);
        let l_back: Vec<_> = l.iter().rev().copied().collect();
        check_cut(&l_back, -3.0);
        // A comb with five teeth: many reflex corners (its area: 9 + 5 * 2).
        let comb = [
            [0.0, 0.0],
            [9.0, 0.0],
            [9.0, 3.0],
            [8.0, 3.0],
            [8.0, 1.0],
            [7.0, 1.0],
            [7.0, 3.0],
            [6.0, 3.0],
            [6.0, 1.0],
            [5.0, 1.0],
            [5.0, 3.0],
            [4.0, 3.0],
            [4.0, 1.0],
            [3.0, 1.0],
            [3.0, 3.0],
            [2.0, 3.0],
            [2.0, 1.0],
            [1.0, 1.0],
            [1.0, 3.0],
            [0.0, 3.0],
        ];
        check_cut(&flat(&comb), 19.0);
    }

    #[test]
    fn a_corner_in_the_middle_of_an_edge_stays_a_corner() {
        // The rectangle has a point halfway along its bottom edge: it is a vertex of the
        // neighbour on that side, so the cut must use it.
        let rectangle = flat(&[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [2.0, 1.0], [0.0, 1.0]]);
        check_cut(&rectangle, 2.0);
        // Two such points, and the same in a polygon that is turned about the x axis,
        // so that the projection is on another plane.
        let more = flat(&[
            [0.0, 0.0],
            [1.0, 0.0],
            [2.0, 0.0],
            [3.0, 0.0],
            [3.0, 1.0],
            [2.0, 1.0],
            [0.0, 1.0],
        ]);
        check_cut(&more, 3.0);
    }

    #[test]
    fn polygons_in_any_plane_are_cut() {
        // The L of above standing in the plane x = 5 and in the plane y = -2.
        let l = [
            [0.0f32, 0.0],
            [2.0, 0.0],
            [2.0, 1.0],
            [1.0, 1.0],
            [1.0, 2.0],
            [0.0, 2.0],
        ];
        let turns: [fn([f32; 2]) -> [f32; 3]; 2] = [|p| [5.0, p[0], p[1]], |p| [p[1], -2.0, p[0]]];
        for turn in turns {
            let polygon: Vec<[f32; 3]> = l.iter().map(|&p| turn(p)).collect();
            let mut out = Vec::new();
            Cutter::default().cut(&polygon, &mut out);
            assert_eq!(out.len(), 4);
            // The triangles hold together: their areas add up to the 3 of the L, whatever
            // the plane, and they all turn the way the polygon does.
            let mut normal = [0.0; 3];
            let n = polygon.len();
            for i in 0..n {
                let (a, b) = (
                    polygon[i].map(f64::from),
                    polygon[(i + 1) % n].map(f64::from),
                );
                normal[0] += (a[1] - b[1]) * (a[2] + b[2]);
                normal[1] += (a[2] - b[2]) * (a[0] + b[0]);
                normal[2] += (a[0] - b[0]) * (a[1] + b[1]);
            }
            let length = normal.iter().map(|c| c * c).sum::<f64>().sqrt();
            let unit = normal.map(|c| c / length);
            let total: f64 = out
                .iter()
                .map(|t| along(unit, t.map(|i| polygon[i])) / 2.0)
                .sum();
            assert!((total - 3.0).abs() < 1e-9, "{total}");
            assert!(out.iter().all(|t| along(unit, t.map(|i| polygon[i])) > 0.0));
        }
    }

    #[test]
    fn a_degenerate_polygon_gets_a_fan_and_does_not_panic() {
        // All on a line, repeated corners, a corner folded back on itself.
        let line = flat(&[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [3.0, 0.0]]);
        let twice = flat(&[[0.0, 0.0], [1.0, 0.0], [1.0, 0.0], [0.0, 1.0]]);
        let folded = flat(&[[0.0, 0.0], [2.0, 0.0], [1.0, 0.0], [1.0, 1.0]]);
        let same = flat(&[[1.0, 1.0], [1.0, 1.0], [1.0, 1.0], [1.0, 1.0], [1.0, 1.0]]);
        for polygon in [line, twice, folded, same] {
            let mut out = Vec::new();
            Cutter::default().cut(&polygon, &mut out);
            assert_eq!(out.len(), polygon.len() - 2);
            assert!(out.iter().flatten().all(|&i| i < polygon.len()));
        }
    }
}
