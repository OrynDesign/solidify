// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! A small STEP reader used by the tests to check the files the writer
//! produces, independently of the code that wrote them.
//!
//! It understands exactly the entities the writer emits, resolves every
//! reference, and rebuilds the geometry from the file: faces, loops, shared
//! edges, planes, cylinders, cones, tori, spheres, circles and the volume of the
//! solid (a plane by the area of its loops, a surface of revolution by integrating
//! along its profile, a wall swept by a free-form curve by integrating along that
//! curve, a B-spline surface by evaluating it and integrating over the parameters
//! that its loops enclose, so none of it depends on how the writer computed anything).

use std::collections::{HashMap, HashSet};

pub(crate) struct Entity {
    pub name: String,
    pub args: String,
}

pub(crate) struct StepFile {
    pub entities: HashMap<u64, Entity>,
}

impl StepFile {
    pub(crate) fn parse(text: &str) -> StepFile {
        assert!(
            text.starts_with("ISO-10303-21;\nHEADER;"),
            "not a STEP file"
        );
        assert!(text.ends_with("END-ISO-10303-21;\n"), "missing end of file");
        let data = text.split_once("DATA;").expect("DATA section").1;
        let data = data.split_once("ENDSEC;").expect("end of DATA").0;
        let mut entities = HashMap::new();
        // Entities may span lines; none of the text they hold contains `;`.
        for statement in data.split(';') {
            let statement = statement.trim();
            if statement.is_empty() {
                continue;
            }
            let (id, rest) = statement.split_once('=').expect("`#id=...` statement");
            let id: u64 = id
                .trim()
                .strip_prefix('#')
                .expect("`#`")
                .parse()
                .expect("id");
            let rest = rest.trim();
            let (name, args) = if rest.starts_with('(') {
                (String::new(), rest.to_string()) // complex entity
            } else {
                let at = rest.find('(').expect("arguments");
                (rest[..at].to_string(), rest[at..].to_string())
            };
            let previous = entities.insert(id, Entity { name, args });
            assert!(previous.is_none(), "entity #{id} is defined twice");
        }
        StepFile { entities }
    }

    pub(crate) fn ids_named(&self, name: &str) -> Vec<u64> {
        let mut ids: Vec<u64> = self
            .entities
            .iter()
            .filter(|(_, e)| e.name == name)
            .map(|(&id, _)| id)
            .collect();
        ids.sort_unstable();
        ids
    }

    fn args(&self, id: u64) -> &str {
        &self.entities[&id].args
    }

    fn refs_of(&self, id: u64) -> Vec<u64> {
        refs(self.args(id))
    }

    /// Coordinates of a `CARTESIAN_POINT` or components of a `DIRECTION`.
    fn triple(&self, id: u64) -> [f64; 3] {
        let args = self.args(id);
        let inner = &args[args.rfind('(').expect("tuple") + 1..];
        let inner = &inner[..inner.find(')').expect("end of tuple")];
        let numbers: Vec<f64> = inner
            .split(',')
            .map(|n| {
                n.trim()
                    .parse()
                    .unwrap_or_else(|_| panic!("bad number `{n}` in #{id}"))
            })
            .collect();
        numbers
            .try_into()
            .unwrap_or_else(|_| panic!("#{id} is not a triple"))
    }

    /// A `B_SPLINE_CURVE_WITH_KNOTS`: its degree, control points and knots.
    fn spline(&self, id: u64) -> SplineCurve {
        assert_eq!(
            self.entities[&id].name, "B_SPLINE_CURVE_WITH_KNOTS",
            "#{id}"
        );
        let parts = fields(self.args(id));
        assert_eq!(parts.len(), 9, "#{id}: the fields of a B-spline curve");
        let degree: usize = parts[1].parse().expect("a degree");
        let controls: Vec<[f64; 3]> = refs(parts[2]).iter().map(|&c| self.triple(c)).collect();
        let multiplicities = numbers(parts[6]);
        let distinct = numbers(parts[7]);
        assert_eq!(multiplicities.len(), distinct.len(), "#{id}: knots");
        let mut knots = Vec::new();
        for (m, k) in multiplicities.iter().zip(&distinct) {
            knots.extend(std::iter::repeat_n(*k, *m as usize));
        }
        assert_eq!(
            knots.len(),
            controls.len() + degree + 1,
            "#{id}: knots and control points do not fit"
        );
        assert!(
            knots.windows(2).all(|w| w[0] <= w[1]),
            "#{id}: knots go back"
        );
        SplineCurve {
            degree,
            controls,
            knots,
        }
    }

    /// A `B_SPLINE_SURFACE_WITH_KNOTS`: its degrees, grid of control points and knots.
    fn surface(&self, id: u64) -> SplineSurface {
        assert_eq!(
            self.entities[&id].name, "B_SPLINE_SURFACE_WITH_KNOTS",
            "#{id}"
        );
        let parts = fields(self.args(id));
        assert_eq!(parts.len(), 13, "#{id}: the fields of a B-spline surface");
        let degree = [parts[1], parts[2]].map(|d| d.parse::<usize>().expect("a degree"));
        assert!(
            degree.iter().all(|&d| (1..=MAX_DEGREE).contains(&d)),
            "#{id}: degrees {degree:?}"
        );
        assert!(
            parts[5..8].iter().all(|flag| *flag == ".F."),
            "#{id}: a closed surface, or one that crosses itself, is not what the writer writes"
        );
        let rows: Vec<Vec<u64>> = fields(parts[3]).iter().map(|row| refs(row)).collect();
        let count = [rows.len(), rows[0].len()];
        assert!(
            rows.iter().all(|row| row.len() == count[1]),
            "#{id}: the rows of control points are not all as long"
        );
        let controls: Vec<[f64; 3]> = rows.iter().flatten().map(|&c| self.triple(c)).collect();
        let knots = [0, 1].map(|d| {
            let multiplicities = numbers(parts[8 + d]);
            let distinct = numbers(parts[10 + d]);
            assert_eq!(multiplicities.len(), distinct.len(), "#{id}: knots");
            let mut knots = Vec::new();
            for (m, k) in multiplicities.iter().zip(&distinct) {
                knots.extend(std::iter::repeat_n(*k, *m as usize));
            }
            assert_eq!(
                knots.len(),
                count[d] + degree[d] + 1,
                "#{id}: knots and control points do not fit"
            );
            assert!(
                knots.windows(2).all(|w| w[0] <= w[1]),
                "#{id}: knots go back"
            );
            assert!(
                knots[degree[d]] < knots[count[d]],
                "#{id}: a surface with no extent"
            );
            knots
        });
        SplineSurface {
            degree,
            count,
            controls,
            knots,
        }
    }

    fn vertex_position(&self, vertex: u64) -> [f64; 3] {
        let point = self.refs_of(vertex)[0];
        self.triple(point)
    }

    /// Location, axis and reference direction of an `AXIS2_PLACEMENT_3D`.
    fn placement(&self, id: u64) -> Placement {
        assert_eq!(self.entities[&id].name, "AXIS2_PLACEMENT_3D");
        let r = self.refs_of(id);
        let axis = self.triple(r[1]);
        // `$` for the reference direction: the reader chooses (what the standard says, see
        // `default_reference`).
        let reference = r
            .get(2)
            .map_or_else(|| default_reference(axis), |&d| self.triple(d));
        let placement = Placement {
            location: self.triple(r[0]),
            axis,
            reference,
        };
        assert!(
            (length(placement.axis) - 1.0).abs() < 1e-9,
            "#{id}: axis not unit"
        );
        assert!(
            (length(placement.reference) - 1.0).abs() < 1e-9,
            "#{id}: reference not unit"
        );
        // The standard asks of the reference direction that it is not parallel to the axis, and a
        // receiver takes the part along the axis out of it. The writer lends a plane the direction of
        // one of its edges (a plane does not care which way its reference points), which is
        // perpendicular to the normal as far as the corners of the face lie on the plane: 2.5e-9 on
        // the plane faces of a figure with many parallel planes. So the reference is read the way a receiver does: not
        // parallel, perpendicular to a millionth of a radian (a tenth of a micron over a face of a
        // hundred millimetres), and made exactly perpendicular here.
        assert!(
            length(cross(placement.axis, placement.reference)) > 1e-3,
            "#{id}: reference parallel to the axis"
        );
        assert!(
            dot(placement.reference, placement.axis).abs() < 1e-6,
            "#{id}: reference not perpendicular to the axis"
        );
        let flat = sub(
            placement.reference,
            placement
                .axis
                .map(|a| a * dot(placement.reference, placement.axis)),
        );
        Placement {
            reference: flat.map(|x| x / length(flat)),
            ..placement
        }
    }
}

/// A reference direction for a placement that has none (`$`): a reader may choose any direction
/// perpendicular to the axis, and a plane does not care which. This takes the X axis of the
/// coordinate system, or the Y axis when the placement's axis is nearly along X, with the part
/// along the axis taken out.
fn default_reference(axis: [f64; 3]) -> [f64; 3] {
    let v = if axis[0].abs() > 0.9 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let flat = sub(v, axis.map(|a| a * dot(v, axis)));
    flat.map(|x| x / length(flat))
}

/// A coordinate system: where, which way is up, and where the angle starts.
#[derive(Clone, Copy)]
struct Placement {
    location: [f64; 3],
    axis: [f64; 3],
    reference: [f64; 3],
}

impl Placement {
    /// The angle of `p` round the axis, from the reference direction, its height
    /// along the axis and its distance from it.
    fn polar(&self, p: [f64; 3]) -> (f64, f64, f64) {
        let d = sub(p, self.location);
        let height = dot(d, self.axis);
        let u = self.reference;
        let v = cross(self.axis, u);
        let radial = sub(d, self.axis.map(|a| a * height));
        (dot(radial, v).atan2(dot(radial, u)), height, length(radial))
    }
}

/// The number that ends the arguments of `CIRCLE('',#n,r)` or `CYLINDRICAL_SURFACE`.
fn last_number(args: &str) -> f64 {
    let text = args.rsplit_once(',').expect("a radius").1;
    text.trim()
        .trim_end_matches(')')
        .trim()
        .parse()
        .unwrap_or_else(|_| panic!("bad radius in {args}"))
}

/// The curve under an `EDGE_CURVE`.
enum Curve {
    Line,
    Circle {
        frame: Placement,
        radius: f64,
    },
    /// A B-spline, as points along it.
    Spline {
        samples: Vec<[f64; 3]>,
    },
}

/// A `B_SPLINE_CURVE_WITH_KNOTS` as the file gives it.
struct SplineCurve {
    degree: usize,
    controls: Vec<[f64; 3]>,
    /// All the knots, each as many times as its multiplicity says.
    knots: Vec<f64>,
}

impl SplineCurve {
    /// The point at parameter `u`, by the recursion of Cox and de Boor (nothing like the code
    /// that wrote the curve).
    fn at(&self, u: f64) -> [f64; 3] {
        let (first, last) = (self.knots[0], *self.knots.last().expect("knots"));
        let u = if u >= last {
            last - 1e-12 * (last - first)
        } else {
            u.max(first)
        };
        let mut p = [0.0; 3];
        for (i, c) in self.controls.iter().enumerate() {
            let b = basis(i, self.degree, u, &self.knots);
            if b != 0.0 {
                for k in 0..3 {
                    p[k] += b * c[k];
                }
            }
        }
        p
    }

    /// `n + 1` points evenly spread over the parameter, from the start to the end.
    fn sample(&self, n: usize) -> Vec<[f64; 3]> {
        let (first, last) = (self.knots[0], *self.knots.last().expect("knots"));
        (0..=n)
            .map(|k| {
                if k == n {
                    self.at(last)
                } else {
                    self.at(first + (last - first) * k as f64 / n as f64)
                }
            })
            .collect()
    }
}

fn basis(i: usize, p: usize, u: f64, knots: &[f64]) -> f64 {
    if p == 0 {
        return f64::from(u8::from(knots[i] <= u && u < knots[i + 1]));
    }
    let mut value = 0.0;
    let left = knots[i + p] - knots[i];
    if left > 0.0 {
        value += (u - knots[i]) / left * basis(i, p - 1, u, knots);
    }
    let right = knots[i + p + 1] - knots[i + 1];
    if right > 0.0 {
        value += (knots[i + p + 1] - u) / right * basis(i + 1, p - 1, u, knots);
    }
    value
}

/// A `B_SPLINE_SURFACE_WITH_KNOTS` as the file gives it: the evaluator of the tests, written from the
/// textbook (the triangle of Cox and de Boor), nothing like the code that fitted and wrote the surface.
struct SplineSurface {
    /// The degree along `u` and along `v`.
    degree: [usize; 2],
    /// The control points along `u` and along `v`.
    count: [usize; 2],
    /// The control points, row by row: the one at `(i, j)` is `controls[i * count[1] + j]`.
    controls: Vec<[f64; 3]>,
    /// All the knots along `u` and along `v`, each as many times as its multiplicity says.
    knots: [Vec<f64>; 2],
}

/// The span of the knots that holds `t`: the `k` of `degree..count` with `knots[k] <= t < knots[k + 1]`
/// (the last span for the end of the domain).
fn span(knots: &[f64], degree: usize, count: usize, t: f64) -> usize {
    let mut k = degree;
    while k + 1 < count && knots[k + 1] <= t {
        k += 1;
    }
    k
}

/// The highest degree that a surface read here may have.
const MAX_DEGREE: usize = 7;

/// The `degree + 1` basis functions of `degree` that are not zero in span `k` at `t` (the first `degree + 1`
/// of the array).
fn basis_functions(knots: &[f64], k: usize, t: f64, degree: usize) -> [f64; MAX_DEGREE + 1] {
    let mut n = [0.0; MAX_DEGREE + 1];
    n[0] = 1.0;
    let (mut left, mut right) = ([0.0; MAX_DEGREE + 1], [0.0; MAX_DEGREE + 1]);
    for j in 1..=degree {
        left[j] = t - knots[k + 1 - j];
        right[j] = knots[k + j] - t;
        let mut saved = 0.0;
        for r in 0..j {
            let part = n[r] / (right[r + 1] + left[j - r]);
            n[r] = saved + right[r + 1] * part;
            saved = left[j - r] * part;
        }
        n[j] = saved;
    }
    n
}

/// The same basis functions and their derivatives: `N'(i, p) = p (N(i, p - 1) / (t[i + p] - t[i])
/// - N(i + 1, p - 1) / (t[i + p + 1] - t[i + 1]))`.
fn basis_with_derivative(
    knots: &[f64],
    k: usize,
    t: f64,
    degree: usize,
) -> ([f64; MAX_DEGREE + 1], [f64; MAX_DEGREE + 1]) {
    let n = basis_functions(knots, k, t, degree);
    let lower = basis_functions(knots, k, t, degree - 1);
    let slope = |value: f64, width: f64| if width > 0.0 { value / width } else { 0.0 };
    let mut d = [0.0; MAX_DEGREE + 1];
    for (a, slot) in d.iter_mut().enumerate().take(degree + 1) {
        let i = k - degree + a;
        let mut x = 0.0;
        if a >= 1 {
            x += slope(lower[a - 1], knots[i + degree] - knots[i]);
        }
        if a < degree {
            x -= slope(lower[a], knots[i + degree + 1] - knots[i + 1]);
        }
        *slot = degree as f64 * x;
    }
    (n, d)
}

/// Gauss-Legendre over `[-1, 1]`, ten points (the five on one side and their mirror images): exact for
/// polynomials up to degree 19.
const GAUSS: [(f64, f64); 5] = [
    (0.148_874_338_981_631_2, 0.295_524_224_714_752_9),
    (0.433_395_394_129_247_2, 0.269_266_719_309_996_3),
    (0.679_409_568_299_024_4, 0.219_086_362_515_982),
    (0.865_063_366_688_984_5, 0.149_451_349_150_580_6),
    (0.973_906_528_517_171_7, 0.066_671_344_308_688_1),
];

/// The integral of `f` over `[a, b]` by ten Gauss points.
fn gauss(a: f64, b: f64, mut f: impl FnMut(f64) -> f64) -> f64 {
    let (half, middle) = ((b - a) / 2.0, (a + b) / 2.0);
    GAUSS
        .iter()
        .map(|&(x, w)| w * (f(middle - half * x) + f(middle + half * x)))
        .sum::<f64>()
        * half
}

impl SplineSurface {
    /// `[[u_low, u_high], [v_low, v_high]]`.
    fn domain(&self) -> [[f64; 2]; 2] {
        [0, 1].map(|d| [self.knots[d][self.degree[d]], self.knots[d][self.count[d]]])
    }

    /// The point of the surface at `(u, v)` and the two partial derivatives there; the parameters are
    /// held inside the domain.
    fn derivatives(&self, u: f64, v: f64) -> ([f64; 3], [f64; 3], [f64; 3]) {
        let domain = self.domain();
        let t = [u, v];
        let t = [0, 1].map(|d| t[d].clamp(domain[d][0], domain[d][1]));
        let k = [0, 1].map(|d| span(&self.knots[d], self.degree[d], self.count[d], t[d]));
        let (nu, du) = basis_with_derivative(&self.knots[0], k[0], t[0], self.degree[0]);
        let (nv, dv) = basis_with_derivative(&self.knots[1], k[1], t[1], self.degree[1]);
        let (mut p, mut pu, mut pv) = ([0.0; 3], [0.0; 3], [0.0; 3]);
        for a in 0..=self.degree[0] {
            for b in 0..=self.degree[1] {
                let i = k[0] - self.degree[0] + a;
                let j = k[1] - self.degree[1] + b;
                let c = self.controls[i * self.count[1] + j];
                for x in 0..3 {
                    p[x] += nu[a] * nv[b] * c[x];
                    pu[x] += du[a] * nv[b] * c[x];
                    pv[x] += nu[a] * dv[b] * c[x];
                }
            }
        }
        (p, pu, pv)
    }

    fn at(&self, u: f64, v: f64) -> [f64; 3] {
        self.derivatives(u, v).0
    }

    /// The nearest point of the surface to `p`: its parameters and its distance. Without a first guess
    /// the surface is sampled on a grid, so that the nearest of its folds is the one found; then Gauss
    /// and Newton, a step being halved until it does not take the point farther.
    fn nearest(&self, p: [f64; 3], guess: Option<[f64; 2]>) -> ([f64; 2], f64) {
        let [[u_low, u_high], [v_low, v_high]] = self.domain();
        let distance = |at: [f64; 2]| length(sub(self.at(at[0], at[1]), p));
        let mut at = guess.unwrap_or_else(|| {
            let cells = [0, 1].map(|d| 4 * (self.count[d] - self.degree[d]));
            let mut best = (f64::MAX, [u_low, v_low]);
            for i in 0..=cells[0] {
                for j in 0..=cells[1] {
                    let g = [
                        u_low + (u_high - u_low) * i as f64 / cells[0] as f64,
                        v_low + (v_high - v_low) * j as f64 / cells[1] as f64,
                    ];
                    let d = distance(g);
                    if d < best.0 {
                        best = (d, g);
                    }
                }
            }
            best.1
        });
        let mut best = distance(at);
        for _ in 0..60 {
            let (s, su, sv) = self.derivatives(at[0], at[1]);
            let r = sub(s, p);
            let (a, b, c) = (dot(su, su), dot(su, sv), dot(sv, sv));
            let (f, g) = (-dot(su, r), -dot(sv, r));
            let det = a * c - b * b;
            if det.abs() < 1e-30 {
                break;
            }
            let step = [(f * c - g * b) / det, (a * g - b * f) / det];
            let mut scale = 1.0;
            let mut moved = false;
            for _ in 0..8 {
                let next = [
                    (at[0] + scale * step[0]).clamp(u_low, u_high),
                    (at[1] + scale * step[1]).clamp(v_low, v_high),
                ];
                let d = distance(next);
                if d <= best {
                    at = next;
                    best = d;
                    moved = true;
                    break;
                }
                scale *= 0.5;
            }
            if !moved || (scale * step[0]).abs() + (scale * step[1]).abs() < 1e-14 {
                break;
            }
        }
        (at, best)
    }

    /// The distinct knots strictly inside the domain along `u` (`d = 0`) or `v` (`d = 1`): the places
    /// where what is integrated stops being one polynomial.
    fn cuts(&self, d: usize) -> impl Iterator<Item = f64> + '_ {
        let [low, high] = self.domain()[d];
        self.knots[d]
            .iter()
            .copied()
            .filter(move |&k| k > low && k < high)
    }

    /// The integral of `f(s, v)` for `s` from the start of the domain to `u`, span by span.
    fn along_u(&self, f: &dyn Fn(f64, f64) -> f64, u: f64, v: f64) -> f64 {
        let mut from = self.domain()[0][0];
        let mut total = 0.0;
        for cut in self.cuts(0) {
            if cut >= u {
                break;
            }
            if cut > from {
                total += gauss(from, cut, |s| f(s, v));
                from = cut;
            }
        }
        total + gauss(from, u, |s| f(s, v))
    }

    /// The integral of `f` over the part of the parameter square that the `loops` enclose, the way
    /// Green's theorem gives it: with `F(u, v)` the integral of `f` along `u` from the start of the
    /// domain, `f` integrates to the sum over the loops of the integral of `F dv` along them. It has the
    /// sign of the way the loops turn in `(u, v)` (counter-clockwise is positive, a hole turns the other
    /// way). The loops are polygons of parameters; every side is cut where it crosses a knot line, so
    /// that what is integrated (the volume's integrand is a polynomial of degree 8 in each of `u` and
    /// `v` between knots) is smooth in every piece, and each piece is integrated by ten Gauss points.
    fn loop_integral(&self, loops: &[Vec<[f64; 2]>], f: &dyn Fn(f64, f64) -> f64) -> f64 {
        let mut total = 0.0;
        for polygon in loops {
            for k in 0..polygon.len() {
                let (a, b) = (polygon[k], polygon[(k + 1) % polygon.len()]);
                let dv = b[1] - a[1];
                if dv == 0.0 {
                    continue;
                }
                let mut ts = vec![0.0, 1.0];
                for d in 0..2 {
                    for cut in self.cuts(d) {
                        let t = (cut - a[d]) / (b[d] - a[d]);
                        if t > 0.0 && t < 1.0 {
                            ts.push(t);
                        }
                    }
                }
                ts.sort_by(f64::total_cmp);
                ts.dedup();
                for w in ts.windows(2) {
                    total += gauss(w[0], w[1], |t| {
                        self.along_u(f, a[0] + t * (b[0] - a[0]), a[1] + t * dv)
                    }) * dv;
                }
            }
        }
        total
    }
}

/// The volume and the area that a face on a B-spline surface adds, from its loops as polygons of the
/// parameters of the surface (the corners, and the points of the arcs and curves, each taken to its
/// nearest point of the surface; the pieces of a chord are measured against the surface, not integrated
/// along). With `n dA = +- (S_u x S_v) du dv`, the sign being the sense of the face, a third of
/// `p . n` integrates over the parameters that the loops enclose, and so does `|S_u x S_v|` for the area.
/// The loops of a face turn about its normal, so in `(u, v)` they turn counter-clockwise when the normal
/// of the face is that of the surface: the signed area they enclose says whether the sense that the
/// face declares is right, and the volume does not depend on it (the sign of the integral and the sign of
/// the sense cancel).
fn nurbs_contribution(
    face: u64,
    surface: &SplineSurface,
    same_sense: bool,
    loops: &[Vec<[f64; 2]>],
) -> (f64, f64) {
    let signed = surface.loop_integral(loops, &|_, _| 1.0);
    assert_eq!(
        signed > 0.0,
        same_sense,
        "face #{face}: its loops turn {} the normal of its surface but it says it agrees ({same_sense})",
        if signed > 0.0 { "about" } else { "against" }
    );
    let volume = surface.loop_integral(loops, &|u, v| {
        let (p, su, sv) = surface.derivatives(u, v);
        dot(p, cross(su, sv))
    });
    let area = surface.loop_integral(loops, &|u, v| {
        let (_, su, sv) = surface.derivatives(u, v);
        length(cross(su, sv))
    });
    (volume / 3.0, signed.signum() * area)
}

/// The fields of the arguments of an entity, split at the commas outside brackets.
pub(crate) fn fields(args: &str) -> Vec<&str> {
    let inner = args.trim();
    let inner = &inner[1..inner.len() - 1];
    let (mut depth, mut start, mut out) = (0usize, 0usize, Vec::new());
    for (i, c) in inner.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                out.push(inner[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(inner[start..].trim());
    out
}

/// The numbers of a bracketed list: `(0.,0.5,1.)`.
pub(crate) fn numbers(list: &str) -> Vec<f64> {
    list.trim()
        .trim_start_matches('(')
        .trim_end_matches(')')
        .split(',')
        .map(|n| {
            n.trim()
                .parse()
                .unwrap_or_else(|_| panic!("bad number `{n}` in {list}"))
        })
        .collect()
}

/// The `#n` references in `args`, skipping text inside quotes.
pub(crate) fn refs(args: &str) -> Vec<u64> {
    let bytes = args.as_bytes();
    let (mut out, mut i, mut in_text) = (Vec::new(), 0, false);
    while i < bytes.len() {
        match bytes[i] {
            b'\'' => in_text = !in_text, // `''` inside text toggles twice: still correct
            b'#' if !in_text => {
                let digits = bytes[i + 1..]
                    .iter()
                    .take_while(|b| b.is_ascii_digit())
                    .count();
                out.push(
                    args[i + 1..i + 1 + digits]
                        .parse()
                        .expect("reference number"),
                );
                i += digits;
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// What [`verify`] found in a file.
#[derive(Debug, Default)]
pub(crate) struct Verified {
    pub faces: usize,
    pub edges: usize,
    pub vertices: usize,
    pub solids: usize,
    /// Cavities: the oriented shells that are voids of a solid.
    pub voids: usize,
    /// Loops that are holes of a face.
    pub holes: usize,
    /// Faces on a cylinder.
    pub cylinders: usize,
    /// Faces on a cone.
    pub cones: usize,
    /// Faces on a torus.
    pub tori: usize,
    /// Faces on a sphere.
    pub spheres: usize,
    /// Faces that are free-form walls (a curve swept along a line).
    pub extrusions: usize,
    /// Faces on a B-spline surface.
    pub nurbs: usize,
    /// The area of those faces, from the surfaces and their loops.
    pub nurbs_area: f64,
    /// Edges that are circles or arcs.
    pub circles: usize,
    /// Edges that are B-splines.
    pub splines: usize,
    /// Straight edges that are written as a polyline of their two end points.
    pub polylines: usize,
    /// The largest distance of an end vertex of an edge from its curve.
    pub edge_mismatch: f64,
    /// The uncertainty the file declares.
    pub uncertainty: f64,
    /// Volume enclosed by all the solids, rebuilt from the faces in the file: for each solid the
    /// volume its outer shell encloses minus those of its cavities.
    pub volume: f64,
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn length(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

/// The numbers that follow the placement in the arguments of a surface:
/// `CONICAL_SURFACE('',#n,radius,angle)` gives `[radius, angle]`.
fn trailing_numbers(args: &str) -> Vec<f64> {
    let inner = args.trim().trim_start_matches('(').trim_end_matches(')');
    inner
        .split(',')
        .map(str::trim)
        .skip_while(|t| !t.starts_with('#'))
        .skip(1)
        .map(|t| {
            t.parse()
                .unwrap_or_else(|_| panic!("bad number `{t}` in {args}"))
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Cylinder,
    Cone,
    Torus,
    Sphere,
}

/// A surface of revolution as the file declares it: a cylinder (radius), a cone
/// (radius at the placement, half angle), a torus (major and minor radius) or a
/// sphere (radius). Its profile is the curve it makes in a half plane through the
/// axis, a point of which is `(distance from the axis, height along it)`.
#[derive(Clone, Copy)]
struct Revolved {
    shape: Shape,
    frame: Placement,
    first: f64,
    second: f64,
}

impl Revolved {
    /// Signed distance of a point from the surface, near it.
    fn distance(&self, rho: f64, z: f64) -> f64 {
        match self.shape {
            Shape::Cylinder => rho - self.first,
            Shape::Cone => (rho - self.first - z * self.second.tan()) * self.second.cos(),
            Shape::Torus => (rho - self.first).hypot(z) - self.second,
            Shape::Sphere => rho.hypot(z) - self.first,
        }
    }

    /// `[rho, z, d rho / ds, d z / ds]` at the profile parameter `s`.
    fn profile(&self, s: f64) -> [f64; 4] {
        match self.shape {
            Shape::Cylinder => [self.first, s, 0.0, 1.0],
            Shape::Cone => {
                let (sin, cos) = self.second.sin_cos();
                [self.first + s * sin, s * cos, sin, cos]
            }
            Shape::Torus => {
                let (sin, cos) = s.sin_cos();
                let r = self.second;
                [self.first + r * cos, r * sin, -r * sin, r * cos]
            }
            Shape::Sphere => {
                let (sin, cos) = s.sin_cos();
                let r = self.first;
                [r * cos, r * sin, -r * sin, r * cos]
            }
        }
    }

    /// The profile parameter of a point of the surface.
    fn parameter(&self, rho: f64, z: f64) -> f64 {
        match self.shape {
            Shape::Cylinder => z,
            Shape::Cone => z / self.second.cos(),
            Shape::Torus => z.atan2(rho - self.first),
            Shape::Sphere => z.atan2(rho),
        }
    }

    /// After how much the parameter comes back to the same point, if it does.
    fn period(&self) -> Option<f64> {
        matches!(self.shape, Shape::Torus | Shape::Sphere).then_some(std::f64::consts::TAU)
    }

    /// The parameter of the point of the profile on the axis that is reached from `s`
    /// going the way `dir` says (the apex of a cone, a pole of a sphere).
    fn pole(&self, s: f64, dir: f64) -> Option<f64> {
        use std::f64::consts::{FRAC_PI_2, PI};
        match self.shape {
            Shape::Cone => {
                let apex = -self.first / self.second.sin();
                (dir * (apex - s) > 0.0).then_some(apex)
            }
            Shape::Sphere => {
                let k = (s - FRAC_PI_2) / PI;
                let k = if dir > 0.0 {
                    k.floor() + 1.0
                } else {
                    k.ceil() - 1.0
                };
                Some(FRAC_PI_2 + k * PI)
            }
            _ => None,
        }
    }
}

/// Simpson's rule over many small intervals: the profiles are smooth.
fn integrate(a: f64, b: f64, f: impl Fn(f64) -> f64) -> f64 {
    if a == b {
        return 0.0;
    }
    let n = 2000;
    let h = (b - a) / n as f64;
    let mut sum = f(a) + f(b);
    for k in 1..n {
        sum += f(a + k as f64 * h) * if k % 2 == 1 { 4.0 } else { 2.0 };
    }
    sum * h / 3.0
}

/// How many points of an arc the volume of a patch of a sphere is summed over.
const ARC_SAMPLES: usize = 400;

/// The volume a patch of a sphere contributes, from the loop that bounds it: a third of
/// `p . normal` over the patch, as an integral along the loop (Green's theorem, in
/// angle and latitude about an axis chosen so that the patch has no pole in it).
///
/// With the sphere at `c` and `p = c + R (cos(lat) rho(angle) + sin(lat) axis)`, the
/// integrand over (angle, latitude) is `R^2 cos(lat) (c . n + R) / 3`, `n` being the
/// outward normal, and the sum over the loop in the order it is run is the volume
/// whichever way the face looks.
fn sphere_patch_volume(face: u64, rev: &Revolved, trace: &[[f64; 3]]) -> f64 {
    let (c, r) = (rev.frame.location, rev.first);
    let direction = |p: [f64; 3]| {
        let d = sub(p, c);
        d.map(|x| x / length(d))
    };
    let mean = trace
        .iter()
        .fold([0.0; 3], |sum, &p| add(sum, direction(p)));
    let centre = mean.map(|x| x / length(mean));
    // An axis at right angles to the middle of the patch: no pole in the patch.
    let smallest = (0..3)
        .min_by(|&i, &j| centre[i].abs().total_cmp(&centre[j].abs()))
        .expect("three axes");
    let mut unit = [0.0; 3];
    unit[smallest] = 1.0;
    let axis = cross(centre, unit);
    let axis = axis.map(|x| x / length(axis));
    let (u, v) = (centre, cross(axis, centre));
    let (c_u, c_v, c_a) = (dot(c, u), dot(c, v), dot(c, axis));

    let angles: Vec<(f64, f64)> = trace
        .iter()
        .map(|&p| {
            let d = direction(p);
            (dot(d, v).atan2(dot(d, u)), dot(d, axis).asin())
        })
        .collect();
    // P(angle, latitude): minus the integral of the integrand from the equator.
    let potential = |angle: f64, lat: f64| {
        -(r * r / 3.0)
            * ((c_u * angle.cos() + c_v * angle.sin()) * (lat / 2.0 + (2.0 * lat).sin() / 4.0)
                + c_a * lat.sin().powi(2) / 2.0
                + r * lat.sin())
    };
    assert!(
        angles.iter().all(|a| a.0.abs() < 3.0),
        "face #{face}: a patch that goes round the sphere"
    );
    let mut volume = 0.0;
    for k in 0..angles.len() {
        let (a, b) = (angles[k], angles[(k + 1) % angles.len()]);
        volume += 0.5 * (potential(a.0, a.1) + potential(b.0, b.1)) * (b.0 - a.0);
    }
    volume
}

/// How a face uses a circle round the axis of its surface: where in the profile
/// the circle is and how far round it runs.
struct Ring {
    s: f64,
    turned: f64,
    from_angle: f64,
}

/// The surface of a face, as the file declares it (positions relative to the
/// first vertex).
enum Surface {
    Plane {
        point: [f64; 3],
        normal: [f64; 3],
    },
    Revolved(Revolved),
    /// A curve (as points along it) swept along `axis`.
    Extruded {
        axis: [f64; 3],
        profile: Vec<[f64; 3]>,
        closed: bool,
    },
    /// A B-spline surface, its control points relative to the first vertex.
    Nurbs(SplineSurface),
}

/// How many points of its curve the surface of an extrusion is made of.
const PROFILE_SAMPLES: usize = 2000;

/// In how many pieces a straight edge of a face on a B-spline surface is followed: it is a chord, which
/// may leave the surface between its ends.
const NURBS_EDGE_PIECES: usize = 8;

/// The distance of `p`, taken to the plane of the curve along `axis`, from the polyline of the
/// curve, and where on it (the parameter of the nearest point, a fraction of the whole).
fn nearest_on_profile(profile: &[[f64; 3]], axis: [f64; 3], p: [f64; 3]) -> (f64, f64) {
    let lift = dot(sub(p, profile[0]), axis);
    let q: [f64; 3] = std::array::from_fn(|i| p[i] - lift * axis[i]);
    let (mut best, mut at) = (f64::MAX, 0.0);
    for (j, w) in profile.windows(2).enumerate() {
        let d = sub(w[1], w[0]);
        let t = (dot(sub(q, w[0]), d) / dot(d, d)).clamp(0.0, 1.0);
        let off = length(sub(q, std::array::from_fn(|i| w[0][i] + t * d[i])));
        if off < best {
            best = off;
            at = (j as f64 + t) / (profile.len() - 1) as f64;
        }
    }
    (best, at)
}

/// Checks the file as a CAD system would and rebuilds its geometry: every
/// reference resolves, every edge is shared by two faces that run along it in
/// opposite directions (a seam is one face running up it and down it), every loop
/// is closed and lies on its surface (the outer loop of a plane turning the way
/// the normal points, each hole the other way, no vertex used twice), every face
/// belongs to one shell, and the result encloses a volume. Panics with a message
/// otherwise.
///
/// The volume of a flat face comes from the area of its loops. That of a face on a
/// surface of revolution comes from integrating along its profile: with the surface
/// `p(angle, s) = c + rho(s) u(angle) + z(s) axis`, a third of `p . normal` over the
/// face, which Green's theorem turns into a sum over the circles that bound it.
pub(crate) fn verify(file: &StepFile) -> Verified {
    verify_with(file, 1.0)
}

/// What the reader says of the faces on B-spline surfaces alone, for a file that has faces it cannot
/// read yet (a real small part has tori that end in chords): every edge and every corner of those faces
/// within the declared uncertainty of their surfaces, the sense of their loops, their area. The other
/// faces, the shells and the volume are not looked at.
pub(crate) fn verify_nurbs_faces(file: &StepFile) -> Verified {
    verify_inner(file, 1.0, true)
}

/// [`verify`], allowing a vertex to lie `leeway` times the uncertainty the file declares from its
/// surface or curve. The writer declares four times the largest distance of a vertex from its
/// surfaces and from the curves of its edges, so a leeway of 1 is what a file must meet.
pub(crate) fn verify_with(file: &StepFile, leeway: f64) -> Verified {
    verify_inner(file, leeway, false)
}

fn verify_inner(file: &StepFile, leeway: f64, only_nurbs: bool) -> Verified {
    // The uncertainty the file declares: how far a vertex may lie from a surface.
    let declared = {
        let measure = file.ids_named("UNCERTAINTY_MEASURE_WITH_UNIT");
        assert_eq!(measure.len(), 1, "one uncertainty expected");
        let args = file.args(measure[0]);
        let at = args.find("LENGTH_MEASURE(").expect("a length measure") + "LENGTH_MEASURE(".len();
        let text = &args[at..at + args[at..].find(')').expect("end of the measure")];
        text.parse::<f64>().expect("a number")
    };
    let uncertainty = leeway * declared;
    let slack = |scale: f64| uncertainty.max(1e-9 * scale);
    // How far an end vertex lies from the curve of its edge, at worst: it is below the uncertainty.
    let mut mismatch = 0.0f64;

    // Every reference points to an entity that exists.
    for (id, entity) in &file.entities {
        for target in refs(&entity.args) {
            assert!(
                file.entities.contains_key(&target),
                "#{id} refers to missing #{target}"
            );
        }
    }

    // Edges: geometry and use by faces.
    let mut uses: HashMap<u64, Vec<bool>> = HashMap::new();
    for id in file.ids_named("ORIENTED_EDGE") {
        let args = file.args(id);
        let target = file.refs_of(id);
        assert_eq!(target.len(), 1, "#{id}");
        uses.entry(target[0])
            .or_default()
            .push(args.ends_with(".T.)"));
    }
    let edge_curves = file.ids_named("EDGE_CURVE");
    let mut curves: HashMap<u64, Curve> = HashMap::new();
    let mut polylines = 0;
    for &edge in &edge_curves {
        let ways = uses.get(&edge).map_or(&[][..], Vec::as_slice);
        assert_eq!(
            ways.len(),
            2,
            "edge #{edge} must be used by exactly two faces (or twice by one)"
        );
        assert_ne!(
            ways[0], ways[1],
            "edge #{edge} must be run in opposite directions"
        );

        let r = file.refs_of(edge);
        let (start, end) = (file.vertex_position(r[0]), file.vertex_position(r[1]));
        match file.entities[&r[2]].name.as_str() {
            "LINE" => {
                let line = file.refs_of(r[2]);
                let origin = file.triple(line[0]);
                assert_eq!(
                    origin, start,
                    "edge #{edge}: the line must start at the start vertex"
                );
                let direction = file.triple(file.refs_of(line[1])[0]);
                assert!(
                    (length(direction) - 1.0).abs() < 1e-9,
                    "edge #{edge}: direction not unit"
                );
                let span = sub(end, start);
                let along = dot(span, direction);
                assert!(
                    along > 0.0,
                    "edge #{edge}: the line does not run to the end vertex"
                );
                // Each vertex is written to a thousandth of the declared uncertainty from where the
                // line (made from the unrounded corners) puts it: the far end is on the line to two
                // thousandths, and that of a short line to the 1e-9 of the numbers.
                let off_line = length(sub(span, direction.map(|d| d * along)));
                assert!(
                    off_line <= (2e-3 * uncertainty).max(1e-9 * (1.0 + along)),
                    "edge #{edge}: end vertex {off_line:e} off the line"
                );
                mismatch = mismatch.max(off_line);
                curves.insert(edge, Curve::Line);
            }
            "CIRCLE" => {
                assert!(
                    file.args(edge).ends_with(".T.)"),
                    "edge #{edge}: a circle is run along its own direction"
                );
                let frame = file.placement(file.refs_of(r[2])[0]);
                let radius = last_number(file.args(r[2]));
                assert!(radius > 0.0, "edge #{edge}: radius {radius}");
                for (name, p) in [("start", start), ("end", end)] {
                    let (_, height, distance) = frame.polar(p);
                    let scale = 1.0 + radius + length(frame.location);
                    assert!(
                        height.abs() <= slack(scale) && (distance - radius).abs() <= slack(scale),
                        "edge #{edge}: the {name} vertex is not on the circle"
                    );
                    mismatch = mismatch.max(height.hypot(distance - radius));
                }
                curves.insert(edge, Curve::Circle { frame, radius });
            }
            "POLYLINE" => {
                // A straight edge written as a polyline of its two end points.
                let points = file.refs_of(r[2]);
                assert_eq!(points.len(), 2, "edge #{edge}: a polyline of {points:?}");
                assert_eq!(
                    file.triple(points[0]),
                    start,
                    "edge #{edge}: the polyline starts elsewhere"
                );
                assert_eq!(
                    file.triple(points[1]),
                    end,
                    "edge #{edge}: the polyline ends elsewhere"
                );
                assert!(
                    file.args(edge).ends_with(".T.)"),
                    "edge #{edge}: a polyline is run along its own direction"
                );
                polylines += 1;
                curves.insert(edge, Curve::Line);
            }
            "B_SPLINE_CURVE_WITH_KNOTS" => {
                assert!(
                    file.args(edge).ends_with(".T.)"),
                    "edge #{edge}: a B-spline is run along its own direction"
                );
                let spline = file.spline(r[2]);
                let samples = spline.sample(ARC_SAMPLES);
                let scale = 1.0 + length(start) + length(end);
                for (name, vertex, point) in [
                    ("start", start, samples[0]),
                    ("end", end, samples[ARC_SAMPLES]),
                ] {
                    assert!(
                        length(sub(vertex, point)) <= slack(scale),
                        "edge #{edge}: the {name} vertex is not on the curve"
                    );
                    mismatch = mismatch.max(length(sub(vertex, point)));
                }
                curves.insert(edge, Curve::Spline { samples });
            }
            other => panic!("edge #{edge}: curve {other}"),
        }
    }

    // No two vertices at the same place: the mesh was welded.
    let vertices = file.ids_named("VERTEX_POINT");
    let mut places = HashSet::new();
    for &v in &vertices {
        let p = file.vertex_position(v);
        assert!(places.insert(p.map(f64::to_bits)), "two vertices at {p:?}");
    }

    // Faces.
    let origin = file.vertex_position(vertices[0]);
    let faces = file.ids_named("ADVANCED_FACE");
    // The closed shell every face belongs to, and what each shell adds up to: the faces of a
    // shell, as written, enclose its volume (positive when their normals point away from it).
    let mut shell_of_face: HashMap<u64, u64> = HashMap::new();
    for shell in file.ids_named("CLOSED_SHELL") {
        for face in file.refs_of(shell) {
            assert_eq!(file.entities[&face].name, "ADVANCED_FACE");
            assert!(
                shell_of_face.insert(face, shell).is_none(),
                "face #{face} is in two shells"
            );
        }
    }
    assert_eq!(
        shell_of_face.len(),
        faces.len(),
        "every face must belong to a shell"
    );
    let mut shell_volume: HashMap<u64, f64> = HashMap::new();
    let mut holes = 0;
    let (mut cylinders, mut cones, mut tori, mut spheres, mut extrusions) = (0, 0, 0, 0, 0);
    let (mut nurbs, mut nurbs_area) = (0, 0.0);
    for &face in &faces {
        let r = file.refs_of(face);
        assert!(r.len() >= 2, "face #{face}: bounds and a surface");
        let (&surface_id, bounds) = r.split_last().expect("a face has a surface");
        if only_nurbs && file.entities[&surface_id].name != "B_SPLINE_SURFACE_WITH_KNOTS" {
            continue;
        }
        let surface_args = file.refs_of(surface_id);
        let same_sense = file.args(face).ends_with(".T.)");
        let revolved = |shape: Shape| {
            let mut frame = file.placement(surface_args[0]);
            frame.location = sub(frame.location, origin);
            let sizes = trailing_numbers(file.args(surface_id));
            assert!(
                sizes.iter().all(|s| s.is_finite()) && sizes[0] > 0.0,
                "face #{face}: sizes {sizes:?}"
            );
            Surface::Revolved(Revolved {
                shape,
                frame,
                first: sizes[0],
                second: sizes.get(1).copied().unwrap_or(0.0),
            })
        };
        let surface = match file.entities[&surface_id].name.as_str() {
            "PLANE" => {
                assert!(same_sense, "face #{face}: same sense expected");
                let placement = file.placement(surface_args[0]);
                Surface::Plane {
                    point: sub(placement.location, origin),
                    normal: placement.axis,
                }
            }
            "CYLINDRICAL_SURFACE" => {
                cylinders += 1;
                revolved(Shape::Cylinder)
            }
            "CONICAL_SURFACE" => {
                cones += 1;
                revolved(Shape::Cone)
            }
            "TOROIDAL_SURFACE" => {
                tori += 1;
                revolved(Shape::Torus)
            }
            "SPHERICAL_SURFACE" => {
                spheres += 1;
                revolved(Shape::Sphere)
            }
            "SURFACE_OF_LINEAR_EXTRUSION" => {
                extrusions += 1;
                let curve = file.spline(surface_args[0]);
                let direction = file.triple(file.refs_of(surface_args[1])[0]);
                let axis = direction.map(|d| d * last_number(file.args(surface_args[1])));
                assert!(
                    (length(axis) - 1.0).abs() < 1e-9,
                    "face #{face}: the extrusion axis is not a unit vector"
                );
                let profile: Vec<[f64; 3]> = curve
                    .sample(PROFILE_SAMPLES)
                    .iter()
                    .map(|p| sub(*p, origin))
                    .collect();
                let closed = length(sub(profile[0], profile[PROFILE_SAMPLES])) < 1e-9;
                Surface::Extruded {
                    axis,
                    profile,
                    closed,
                }
            }
            "B_SPLINE_SURFACE_WITH_KNOTS" => {
                nurbs += 1;
                let mut spline = file.surface(surface_id);
                for c in &mut spline.controls {
                    *c = sub(*c, origin);
                }
                Surface::Nurbs(spline)
            }
            other => panic!("face #{face}: surface {other}"),
        };

        // A vertex belongs to one place of one loop of a plane.
        let mut used = HashSet::new();
        let mut total = [0.0; 3];
        let mut rings: Vec<Ring> = Vec::new();
        // How far round its circle the seam of a torus or a sphere goes.
        let mut seam_span: Option<f64> = None;
        // The points the loops of the face run through, loop by loop.
        let mut traced: Vec<Vec<[f64; 3]>> = Vec::new();
        // The same loops as polygons of the parameters of a B-spline surface.
        let mut parameters: Vec<Vec<[f64; 2]>> = Vec::new();
        // A free-form curve on a surface of revolution: where it meets another surface.
        let mut has_curve = false;
        for (i, &bound) in bounds.iter().enumerate() {
            let expected = if i == 0 {
                "FACE_OUTER_BOUND"
            } else {
                "FACE_BOUND"
            };
            assert_eq!(
                file.entities[&bound].name, expected,
                "face #{face}: bound {i}"
            );
            assert!(file.args(bound).ends_with(".T.)"));
            let lp = file.refs_of(bound)[0];
            assert_eq!(file.entities[&lp].name, "EDGE_LOOP");

            // The loop as a closed chain of vertices, and its area vector (twice
            // the area, as a vector: exact for lines and for arcs).
            let mut corners = Vec::new();
            let mut chain: Vec<(u64, u64)> = Vec::new();
            let mut area = [0.0; 3];
            let mut has_circle = false;
            let mut trace: Vec<[f64; 3]> = Vec::new();
            // The points of `trace` that are in a chord, between its ends: measured, not integrated along.
            let mut between: Vec<usize> = Vec::new();
            for oriented in file.refs_of(lp) {
                let edge = file.refs_of(oriented)[0];
                let ends = file.refs_of(edge);
                let forward = file.args(oriented).ends_with(".T.)");
                let (from, to) = if forward {
                    (ends[0], ends[1])
                } else {
                    (ends[1], ends[0])
                };
                if matches!(surface, Surface::Plane { .. }) {
                    assert!(
                        used.insert(from),
                        "face #{face}: vertex #{from} is used twice by its loops"
                    );
                }
                let (p, q) = (
                    sub(file.vertex_position(from), origin),
                    sub(file.vertex_position(to), origin),
                );
                corners.push(p);
                chain.push((from, to));
                match &curves[&edge] {
                    Curve::Line => {
                        if matches!(surface, Surface::Nurbs(_)) {
                            for k in 0..NURBS_EDGE_PIECES {
                                let t = k as f64 / NURBS_EDGE_PIECES as f64;
                                if k > 0 {
                                    between.push(trace.len());
                                }
                                trace.push(std::array::from_fn(|j| p[j] + t * (q[j] - p[j])));
                            }
                        } else {
                            trace.push(p);
                        }
                        area = add(area, cross(p, q));
                        if let Surface::Revolved(rev) = &surface {
                            // A straight edge of a surface of revolution lies on it.
                            for k in 0..=8 {
                                let t = k as f64 / 8.0;
                                let at: [f64; 3] =
                                    std::array::from_fn(|j| p[j] + t * (q[j] - p[j]));
                                let (_, z, rho) = rev.frame.polar(at);
                                assert!(
                                    rev.distance(rho, z).abs() <= slack(1.0 + length(at)),
                                    "face #{face}: a straight edge leaves its surface"
                                );
                            }
                        }
                        if let Surface::Extruded { axis, profile, .. } = &surface {
                            // A straight edge of a wall lies on it: its ends are on the curve.
                            for at in [p, q] {
                                let (off, _) = nearest_on_profile(profile, *axis, at);
                                assert!(
                                    off <= slack(1.0 + length(at)),
                                    "face #{face}: a straight edge leaves its wall by {off:e}"
                                );
                            }
                        }
                    }
                    Curve::Circle { frame, radius } => {
                        has_circle = true;
                        let circle = Placement {
                            location: sub(frame.location, origin),
                            ..*frame
                        };
                        let centre = circle.location;
                        // How far round the circle the edge goes, counter-clockwise
                        // from its start vertex to its end vertex.
                        let swept = if ends[0] == ends[1] {
                            std::f64::consts::TAU
                        } else {
                            let a = circle.polar(sub(file.vertex_position(ends[0]), origin)).0;
                            let b = circle.polar(sub(file.vertex_position(ends[1]), origin)).0;
                            let swept = (b - a).rem_euclid(std::f64::consts::TAU);
                            assert!(swept > 1e-9, "edge #{edge}: an arc of no length");
                            swept
                        };
                        let turned = if forward { swept } else { -swept };
                        // Where the arc goes, for a face that has no pair of circles.
                        let start = circle.polar(p).0;
                        let side = cross(circle.axis, circle.reference);
                        for k in 0..ARC_SAMPLES {
                            let angle = start + turned * k as f64 / ARC_SAMPLES as f64;
                            let (sin, cos) = angle.sin_cos();
                            trace.push(std::array::from_fn(|j| {
                                centre[j] + radius * (cos * circle.reference[j] + sin * side[j])
                            }));
                        }
                        // The integral of p x dp along the arc.
                        area = add(
                            area,
                            add(
                                cross(centre, sub(q, p)),
                                circle.axis.map(|a| a * radius * radius * turned),
                            ),
                        );
                        match &surface {
                            Surface::Plane { point, normal } => {
                                assert!(
                                    length(cross(circle.axis, *normal)) < 1e-9,
                                    "face #{face}: a circle must lie in the plane of its face"
                                );
                                let off = dot(sub(centre, *point), *normal).abs();
                                assert!(
                                    off <= slack(1.0 + length(centre)),
                                    "face #{face}: a circle {off:e} off its plane"
                                );
                            }
                            Surface::Revolved(rev) => {
                                let axis = rev.frame.axis;
                                if length(cross(circle.axis, axis)) < 1e-9 {
                                    // A ring round the axis of the surface.
                                    let (_, z, off_axis) = rev.frame.polar(centre);
                                    assert!(
                                        off_axis <= slack(*radius),
                                        "face #{face}: a ring that is not round the axis"
                                    );
                                    assert!(
                                        rev.distance(*radius, z).abs() <= slack(*radius + z.abs()),
                                        "face #{face}: a ring that is not on its surface"
                                    );
                                    let direction = dot(circle.axis, axis).signum();
                                    rings.push(Ring {
                                        s: rev.parameter(*radius, z),
                                        turned: turned * direction,
                                        from_angle: rev.frame.polar(p).0,
                                    });
                                } else {
                                    // The seam of a torus or a sphere: an arc across.
                                    seam_span = Some(swept);
                                    let start = circle.polar(p).0;
                                    let v = cross(circle.axis, circle.reference);
                                    for k in 0..=8 {
                                        let angle = start + turned * k as f64 / 8.0;
                                        let (sin, cos) = angle.sin_cos();
                                        let at: [f64; 3] = std::array::from_fn(|j| {
                                            centre[j]
                                                + radius * (cos * circle.reference[j] + sin * v[j])
                                        });
                                        let (_, z, rho) = rev.frame.polar(at);
                                        assert!(
                                            rev.distance(rho, z).abs()
                                                <= slack(*radius + length(at)),
                                            "face #{face}: a seam that leaves its surface"
                                        );
                                    }
                                }
                            }
                            Surface::Extruded { .. } => {
                                panic!("face #{face}: a circle on a free-form wall")
                            }
                            // its points are measured with the rest of the loop
                            Surface::Nurbs(_) => {}
                        }
                    }
                    Curve::Spline { samples } => {
                        has_circle = true;
                        has_curve |= matches!(surface, Surface::Revolved(_));
                        let mut points: Vec<[f64; 3]> =
                            samples.iter().map(|s| sub(*s, origin)).collect();
                        if !forward {
                            points.reverse();
                        }
                        for w in points.windows(2) {
                            area = add(area, cross(w[0], w[1]));
                        }
                        // Every point of the curve lies on the surface of the face.
                        for at in &points {
                            let off = match &surface {
                                Surface::Plane { point, normal } => {
                                    dot(sub(*at, *point), *normal).abs()
                                }
                                Surface::Extruded { axis, profile, .. } => {
                                    nearest_on_profile(profile, *axis, *at).0
                                }
                                Surface::Revolved(rev) => {
                                    // A curve where a surface of revolution meets another (the
                                    // miter of two chamfers): its points are on it.
                                    let (_, z, rho) = rev.frame.polar(*at);
                                    rev.distance(rho, z).abs()
                                }
                                // its points are measured with the rest of the loop
                                Surface::Nurbs(_) => 0.0,
                            };
                            assert!(
                                off <= slack(1.0 + length(*at)),
                                "face #{face}: a curve {off:e} off its surface"
                            );
                        }
                        points.pop(); // the end is where the next edge starts
                        trace.extend(points);
                    }
                }
            }
            assert!(
                corners.len() >= 3 || has_circle,
                "face #{face}: a loop needs 3 edges"
            );
            for k in 0..chain.len() {
                assert_eq!(
                    chain[k].1,
                    chain[(k + 1) % chain.len()].0,
                    "face #{face}: open loop"
                );
            }

            let scale = corners.iter().map(|c| length(*c)).fold(1.0, f64::max);
            match &surface {
                Surface::Plane { point, normal } => {
                    // The outer loop turns the way the normal points (right-hand
                    // rule); a hole turns the other way. Every corner lies in the
                    // plane.
                    // The corners of a face of a real mesh lie on its plane to within the
                    // uncertainty the file declares, which turns the loop's area vector away from
                    // the normal by about that over the size of the face: 1e-9 of the length
                    // for exact numbers, more for a face the noise of the mesh has touched.
                    let along = dot(*normal, area);
                    let size = length(area).sqrt().max(f64::MIN_POSITIVE);
                    let bend = 1e-9 + (4.0 * uncertainty / size).powi(2);
                    if i == 0 {
                        assert!(
                            along > length(area) * (1.0 - bend),
                            "face #{face}: the plane's normal must follow the outer loop"
                        );
                    } else {
                        assert!(
                            along < -length(area) * (1.0 - bend),
                            "face #{face}: hole {i} must turn against the normal"
                        );
                    }
                    for corner in &corners {
                        let off_plane = dot(sub(*corner, *point), *normal).abs();
                        assert!(
                            off_plane <= slack(scale),
                            "face #{face}: a corner is {off_plane:e} off its plane (declared {uncertainty:e})"
                        );
                    }
                }
                Surface::Revolved(rev) => {
                    for corner in &corners {
                        let (_, z, rho) = rev.frame.polar(*corner);
                        let off = rev.distance(rho, z).abs();
                        assert!(
                            off <= slack(scale),
                            "face #{face}: a corner is {off:e} off its surface (declared {uncertainty:e})"
                        );
                    }
                }
                Surface::Extruded { axis, profile, .. } => {
                    for corner in &corners {
                        let off = nearest_on_profile(profile, *axis, *corner).0;
                        assert!(
                            off <= slack(scale),
                            "face #{face}: a corner is {off:e} off its wall (declared {uncertainty:e})"
                        );
                    }
                }
                Surface::Nurbs(spline) => {
                    // Every point of the loop, the corners and the chords alike, is within the
                    // uncertainty the file declares of the surface of the face: each is taken to its
                    // nearest point, from the one before it.
                    let mut guess = None;
                    let mut polygon = Vec::with_capacity(trace.len());
                    for (k, p) in trace.iter().enumerate() {
                        let (at, off) = spline.nearest(*p, guess);
                        assert!(
                            off <= slack(scale),
                            "face #{face}: an edge is {off:e} off its surface (declared {uncertainty:e})"
                        );
                        guess = Some(at);
                        if between.binary_search(&k).is_err() {
                            polygon.push(at);
                        }
                    }
                    parameters.push(polygon);
                }
            }
            if i > 0 {
                holes += 1;
            }
            total = add(total, area);
            traced.push(trace);
        }

        let contribution = match &surface {
            // A third of the distance of the plane from the origin times the
            // area of the face (outer loop minus holes).
            Surface::Plane { point, normal } => dot(*normal, *point) * dot(*normal, total) / 6.0,
            // A patch of a sphere that is bounded by arcs of circles round different axes
            // (the corner of a box with rounded edges) has no pair of circles to go by.
            Surface::Revolved(rev)
                if rev.shape == Shape::Sphere
                    && (rings.is_empty() || (rings.len() == 1 && seam_span.is_some())) =>
            {
                traced
                    .iter()
                    .map(|trace| sphere_patch_volume(face, rev, trace))
                    .sum()
            }
            // A cylinder cut by another surface (a hole across it, a tilted plane) has curves
            // among its loops that are no circles: the whole outline goes into the integral.
            Surface::Revolved(rev) if rev.shape == Shape::Cylinder && has_curve => {
                cylinder_loops_volume(face, rev, same_sense, &traced)
            }
            Surface::Revolved(rev) => revolved_volume(
                face,
                rev,
                same_sense,
                &rings,
                seam_span,
                uncertainty,
                &traced,
            ),
            Surface::Extruded {
                axis,
                profile,
                closed,
            } => extruded_volume(face, *axis, profile, *closed, same_sense, &traced),
            Surface::Nurbs(spline) => {
                let (volume, area) = nurbs_contribution(face, spline, same_sense, &parameters);
                nurbs_area += area;
                volume
            }
        };
        *shell_volume.entry(shell_of_face[&face]).or_insert(0.0) += contribution;
    }

    if only_nurbs {
        return Verified {
            faces: faces.len(),
            nurbs,
            nurbs_area,
            uncertainty: declared,
            edge_mismatch: mismatch,
            ..Verified::default()
        };
    }

    // Shells and solids. A solid is a `MANIFOLD_SOLID_BREP` over one closed shell, or a
    // `BREP_WITH_VOIDS` over an outer closed shell and `ORIENTED_CLOSED_SHELL`s that hold its
    // cavities. ISO 10303-42 says that every void is oriented FALSE: the closed shell it refers to
    // is written like the shell of a solid, with its normals pointing away from the space it
    // encloses, and the flag turns it round to face into the cavity, away from the material. The
    // volume of a solid is therefore that of its outer shell minus those of its voids, each
    // taken as the volume the shell encloses (positive), and a void written the wrong way, or
    // with the wrong flag, is found out here: OpenCASCADE does not tell (it turns the shells of
    // the voids by itself).
    let shells = file.ids_named("CLOSED_SHELL");
    let simple = file.ids_named("MANIFOLD_SOLID_BREP");
    let with_voids = file.ids_named("BREP_WITH_VOIDS");
    let oriented = file.ids_named("ORIENTED_CLOSED_SHELL");
    let mut shell_use: HashMap<u64, &str> = HashMap::new();
    let mut claim = |shell: u64, what: &'static str| {
        assert_eq!(
            file.entities[&shell].name, "CLOSED_SHELL",
            "#{shell} must be a closed shell"
        );
        assert!(
            shell_use.insert(shell, what).is_none(),
            "closed shell #{shell} is used twice"
        );
    };
    let mut solid_volume: Vec<(u64, f64)> = Vec::new();
    let enclosed = |shell: u64| shell_volume.get(&shell).copied().unwrap_or(0.0);
    for &solid in &simple {
        let r = file.refs_of(solid);
        assert_eq!(r.len(), 1, "solid #{solid}");
        claim(r[0], "solid");
        assert!(
            enclosed(r[0]) > 0.0,
            "the shell of solid #{solid} must enclose a positive volume: its normals point away \
             from the material ({})",
            enclosed(r[0])
        );
        solid_volume.push((solid, enclosed(r[0])));
    }
    let mut voids = 0;
    let mut turned: HashSet<u64> = HashSet::new();
    for &solid in &with_voids {
        let r = file.refs_of(solid);
        assert!(
            r.len() >= 2,
            "a solid with voids has an outer shell and voids"
        );
        claim(r[0], "solid");
        assert!(
            enclosed(r[0]) > 0.0,
            "the outer shell of solid #{solid} must enclose a positive volume ({})",
            enclosed(r[0])
        );
        let mut net = enclosed(r[0]);
        for &void in &r[1..] {
            assert_eq!(
                file.entities[&void].name, "ORIENTED_CLOSED_SHELL",
                "a void of #{solid} must be an oriented closed shell"
            );
            assert!(turned.insert(void), "void #{void} is used twice");
            let parts = fields(file.args(void));
            assert_eq!(parts.len(), 4, "the fields of void #{void}");
            // ISO 10303-42, brep_with_voids WR1: every void is oriented FALSE.
            assert_eq!(
                parts[3].trim_end_matches(')'),
                ".F.",
                "void #{void} must be oriented FALSE"
            );
            let element = file.refs_of(void);
            assert_eq!(element.len(), 1, "void #{void}");
            claim(element[0], "void");
            let hollow = enclosed(element[0]);
            assert!(
                hollow > 0.0,
                "the shell of void #{void} must be written like a solid, its normals pointing \
                 away from the cavity and into the material (it encloses {hollow}); the flag turns \
                 it round"
            );
            net -= hollow;
            voids += 1;
        }
        assert!(
            net > 0.0,
            "solid #{solid}: its voids ({}) are not smaller than its outer shell ({})",
            enclosed(r[0]) - net,
            enclosed(r[0])
        );
        solid_volume.push((solid, net));
    }
    assert_eq!(
        turned.len(),
        oriented.len(),
        "every oriented closed shell must be a void of a solid"
    );
    assert_eq!(
        shell_use.len(),
        shells.len(),
        "every closed shell is the shell of a solid or of a void"
    );
    let solids: Vec<u64> = solid_volume.iter().map(|(id, _)| *id).collect();
    let volume: f64 = solid_volume.iter().map(|(_, v)| v).sum();
    let representation = file.ids_named("ADVANCED_BREP_SHAPE_REPRESENTATION");
    assert_eq!(representation.len(), 1);
    let items = file.refs_of(representation[0]);
    for solid in &solids {
        assert!(
            items.contains(solid),
            "solid #{solid} is not part of the representation"
        );
    }

    // The uncertainty the file declares covers every end vertex of every edge: a CAD that checks a
    // vertex against its curve to that has nothing to say.
    assert!(
        mismatch <= uncertainty,
        "an end vertex is {mismatch:e} from the curve of its edge and the file declares {uncertainty:e}"
    );

    Verified {
        faces: faces.len(),
        edges: edge_curves.len(),
        vertices: vertices.len(),
        solids: solids.len(),
        voids,
        holes,
        cylinders,
        cones,
        tori,
        spheres,
        extrusions,
        nurbs,
        nurbs_area,
        circles: curves
            .values()
            .filter(|c| matches!(c, Curve::Circle { .. }))
            .count(),
        splines: curves
            .values()
            .filter(|c| matches!(c, Curve::Spline { .. }))
            .count(),
        polylines,
        edge_mismatch: mismatch,
        uncertainty: declared,
        volume,
    }
}

/// The volume a face on a wall swept by a curve contributes: a third of `p . normal` summed over
/// the face, found from the loops that bound it.
///
/// A point of the wall is `p(t, s) = c(t) + s axis`, where `c` is the curve, and the normal times
/// the area element is `c'(t) x axis dt ds`, so `p . normal dA = g(t) dt ds` with
/// `g = c . (c' x axis)`, which does not depend on `s`. Green's theorem turns the integral of
/// `g` over the face into `-` the integral of `g(t) s dt` round its loops in the direction
/// they are listed (which turns the way the normal of the face points). The same sum with `g = 1`
/// is the signed area of the face in `(t, s)`: it is positive when the loops turn about the
/// normal of the surface, which is when the face has the same sense as the surface.
fn extruded_volume(
    face: u64,
    axis: [f64; 3],
    profile: &[[f64; 3]],
    closed: bool,
    same_sense: bool,
    traced: &[Vec<[f64; 3]>],
) -> f64 {
    let n = profile.len() - 1;
    // The integral of g from the start of the curve to each of its points.
    let mut gamma = vec![0.0; n + 1];
    for j in 0..n {
        let middle: [f64; 3] = std::array::from_fn(|i| (profile[j][i] + profile[j + 1][i]) / 2.0);
        let step = sub(profile[j + 1], profile[j]);
        gamma[j + 1] = gamma[j] + dot(middle, cross(step, axis));
    }
    let total = gamma[n];
    let integral = |t: f64| -> f64 {
        let (turns, t) = if closed {
            (t.floor(), t - t.floor())
        } else {
            (0.0, t.clamp(0.0, 1.0))
        };
        let x = t * n as f64;
        let j = (x.floor() as usize).min(n - 1);
        turns * total + gamma[j] + (x - j as f64) * (gamma[j + 1] - gamma[j])
    };
    let (mut volume, mut area) = (0.0, 0.0);
    for trace in traced {
        let m = trace.len();
        if m < 2 {
            continue;
        }
        let place: Vec<(f64, f64)> = trace
            .iter()
            .map(|p| (nearest_on_profile(profile, axis, *p).1, dot(*p, axis)))
            .collect();
        // The parameter, unwrapped where the curve is closed, and the closing step.
        let mut t = vec![place[0].0];
        for k in 1..=m {
            let (before, after) = (place[k - 1].0, place[k % m].0);
            let mut step = after - before;
            if closed {
                if step > 0.5 {
                    step -= 1.0;
                } else if step < -0.5 {
                    step += 1.0;
                }
            }
            t.push(t[k - 1] + step);
        }
        for k in 0..m {
            let s = (place[k].1 + place[(k + 1) % m].1) / 2.0;
            area -= s * (t[k + 1] - t[k]);
            volume -= s * (integral(t[k + 1]) - integral(t[k]));
        }
    }
    assert_eq!(
        area > 0.0,
        same_sense,
        "face #{face}: its loops turn {} the normal of its surface but it says it agrees ({same_sense})",
        if area > 0.0 { "about" } else { "against" }
    );
    volume / 3.0
}

/// The volume a face on a cylinder contributes when its loops are not just circles: a third of
/// `p . normal` over the face, as an integral along every loop.
///
/// With `p = c + R u(a) + z axis` the integrand over (angle `a`, height `z`) is
/// `R^2 / 3 + R / 3 c.u(a)` (the same as in [`revolved_volume`] for a profile that is a line
/// along the axis), and Green's theorem turns the integral over the face into minus the integral
/// along its loops of what the integrand adds up to from a fixed height, in the direction they
/// are listed. Each loop is a closed polyline of the points it runs through. The same sum with
/// the integrand 1 is the area in (angle, height), which is positive when the loops turn about the
/// normal of the surface, that is when the face agrees with it.
fn cylinder_loops_volume(
    face: u64,
    rev: &Revolved,
    same_sense: bool,
    traced: &[Vec<[f64; 3]>],
) -> f64 {
    let radius = rev.first;
    let frame = &rev.frame;
    let (u, a) = (frame.reference, frame.axis);
    let v = cross(a, u);
    let (c_u, c_v) = (dot(frame.location, u), dot(frame.location, v));
    let places: Vec<Vec<(f64, f64)>> = traced
        .iter()
        .map(|trace| {
            trace
                .iter()
                .map(|p| {
                    let (angle, z, _) = frame.polar(*p);
                    (angle, z)
                })
                .collect()
        })
        .collect();
    let reference = places[0][0].1;
    let (mut wall, mut unrolled, mut round) = (0.0, 0.0, 0.0);
    for place in &places {
        let m = place.len();
        for k in 0..m {
            let ((a1, z1), (a2, z2)) = (place[k], place[(k + 1) % m]);
            let mut step = a2 - a1;
            if step > std::f64::consts::PI {
                step -= std::f64::consts::TAU;
            } else if step <= -std::f64::consts::PI {
                step += std::f64::consts::TAU;
            }
            let a2 = a1 + step;
            let height = (z1 + z2) / 2.0 - reference;
            let ends = c_u * (a2.sin() - a1.sin()) - c_v * (a2.cos() - a1.cos());
            wall -= radius * radius / 3.0 * height * step + radius / 3.0 * height * ends;
            unrolled -= height * step;
            round += step;
        }
    }
    assert!(
        round.abs() < 1e-6,
        "face #{face}: its loops go {round} round the axis in all"
    );
    assert!(
        (unrolled > 0.0) == same_sense,
        "face #{face}: its sense does not match the way its loops run"
    );
    wall
}

/// How far round the profile of a surface of revolution the corners of a face go from the profile
/// parameter `from`, the way `direction` says (the corners that are on the first ring count as
/// nothing); none for a surface whose profile does not close.
fn span_of_chords(
    rev: &Revolved,
    from: f64,
    direction: f64,
    traced: &[Vec<[f64; 3]>],
) -> Option<f64> {
    let period = rev.period()?;
    let mut span = 0.0f64;
    for &p in traced.iter().flatten() {
        let (_, z, rho) = rev.frame.polar(p);
        let along = ((rev.parameter(rho, z) - from) * direction).rem_euclid(period);
        if along < period - 1e-6 {
            span = span.max(along);
        }
    }
    Some(span)
}

/// The volume a face on a surface of revolution contributes: a third of
/// `p . normal` summed over the face, found from the circles that bound it.
///
/// With `p = c + rho(s) u(a) + z(s) axis`, the integrand over (angle `a`, profile `s`)
/// is `f0(s) + f1(s) c.u(a)`, and Green's theorem turns the integral over the face
/// into minus the integral, along each bounding circle, of what the integrand adds
/// up to from a fixed `s` to the circle. The fixed `s` is the first circle, or the
/// pole where a face ends in a point.
fn revolved_volume(
    face: u64,
    rev: &Revolved,
    same_sense: bool,
    rings: &[Ring],
    seam_span: Option<f64>,
    uncertainty: f64,
    traced: &[Vec<[f64; 3]>],
) -> f64 {
    // A circle may be cut into arcs by the faces beside it (the bore of a part with tori is one circle of
    // four arcs against its flat faces, and another that is whole): every arc counts for the angle
    // it goes, and what the face has is one circle or two.
    let same = |a: f64, b: f64| (a - b).abs() <= 1e-9 * (1.0 + a.abs().max(b.abs()));
    let second = rings
        .iter()
        .map(|ring| ring.s)
        .find(|&s| !same(s, rings[0].s));
    assert!(
        !rings.is_empty()
            && rings
                .iter()
                .all(|ring| same(ring.s, rings[0].s) || second.is_some_and(|s| same(ring.s, s))),
        "face #{face}: more than two circles round its axis ({} arcs)",
        rings.len()
    );
    let sense = if same_sense { 1.0 } else { -1.0 };
    // The way the face lies from its first circle, along the profile.
    let direction = rings[0].turned.signum() * sense;
    let mut s: Vec<f64> = vec![rings[0].s];
    let reference = if let Some(raw) = second {
        s.push(match rev.period() {
            Some(period) => s[0] + direction * ((raw - s[0]) * direction).rem_euclid(period),
            None => raw,
        });
        // The seam must go the way the face does, not the other way round the circle
        // of the profile.
        if rev.period().is_some() {
            // The seam and the face agree to 1e-6 of a turn for exact numbers, and to about the
            // uncertainty over the radius of the profile for a face the noise of a mesh touched.
            let round = match rev.shape {
                Shape::Torus => rev.second,
                _ => rev.first,
            };
            let slack = 1e-6 + 4.0 * uncertainty / round;
            // The seam is an arc of the profile. A face that ends against a chain of chords (a
            // torus that meets flat faces) has none: how far round the profile it goes is how far
            // its corners are from the first ring, the way it lies.
            let (span, tolerance) = match seam_span {
                Some(span) => (span, slack),
                None => (
                    span_of_chords(rev, s[0], direction, traced)
                        .unwrap_or_else(|| panic!("face #{face}: it has no seam")),
                    slack.max(1e-3),
                ),
            };
            assert!(
                (span - (s[1] - s[0]).abs()).abs() < tolerance,
                "face #{face}: its seam goes {span} round the profile, the face {}",
                (s[1] - s[0]).abs()
            );
        }
        s[0]
    } else {
        rev.pole(s[0], direction)
            .unwrap_or_else(|| panic!("face #{face}: a face with one circle must end in a pole"))
    };

    let frame = &rev.frame;
    let (u, a) = (frame.reference, frame.axis);
    let v = cross(a, u);
    let c = frame.location;
    let (c_a, c_u, c_v) = (dot(c, a), dot(c, u), dot(c, v));
    let f0 = |s: f64| {
        let [rho, z, d_rho, d_z] = rev.profile(s);
        rho * (-d_rho * (c_a + z) + d_z * rho) / 3.0
    };
    let f1 = |s: f64| {
        let [rho, _, _, d_z] = rev.profile(s);
        rho * d_z / 3.0
    };
    let mut wall = 0.0;
    // The area the loops enclose in (angle, profile), signed by the way they run.
    let mut unrolled = 0.0;
    for ring in rings {
        let s_ring = if same(ring.s, rings[0].s) { s[0] } else { s[1] };
        let (from, to) = (ring.from_angle, ring.from_angle + ring.turned);
        let ends = c_u * (to.sin() - from.sin()) - c_v * (to.cos() - from.cos());
        wall -= integrate(reference, s_ring, f0) * ring.turned
            + integrate(reference, s_ring, f1) * ends;
        unrolled -= (s_ring - reference) * ring.turned;
    }
    assert!(
        (unrolled > 0.0) == same_sense,
        "face #{face}: its sense does not match the way its loops run"
    );
    wall
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{FRAC_PI_2, TAU};

    fn placement_with(reference: &str) -> Placement {
        let text = format!(
            "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n\
             #1=CARTESIAN_POINT('',(0.,0.,0.));\n#2=DIRECTION('',(0.,0.,1.));\n\
             #3=DIRECTION('',({reference}));\n#4=AXIS2_PLACEMENT_3D('',#1,#2,#3);\n\
             ENDSEC;\nEND-ISO-10303-21;\n"
        );
        StepFile::parse(&text).placement(4)
    }

    #[test]
    fn a_reference_that_is_perpendicular_to_a_millionth_of_a_radian_is_made_so() {
        // The writer lends a plane the direction of one of its edges: 2.5e-9 off perpendicular on the
        // figure with parallel planes, which the schema allows (it asks for not parallel).
        let placement = placement_with("1.,0.,2.5E-9");
        assert!(dot(placement.reference, placement.axis).abs() < 1e-15);
        assert!((length(placement.reference) - 1.0).abs() < 1e-15);
        assert!((placement.reference[0] - 1.0).abs() < 1e-15);
    }

    #[test]
    #[should_panic(expected = "not perpendicular to the axis")]
    fn a_reference_that_leans_by_ten_microradians_is_no_rounding() {
        placement_with("0.99999999995,0.,0.00001");
    }

    #[test]
    #[should_panic(expected = "parallel to the axis")]
    fn a_reference_along_the_axis_is_refused() {
        placement_with("0.,0.,1.");
    }

    /// The wall of a cylinder (radius 1, from height 0 to 2) as a face whose loops are `rings`: the
    /// volume it adds is a third of `p . normal` over it, 2 pi R^2 h / 3.
    fn wall(rings: &[Ring]) -> f64 {
        let rev = Revolved {
            shape: Shape::Cylinder,
            frame: Placement {
                location: [0.0; 3],
                axis: [0.0, 0.0, 1.0],
                reference: [1.0, 0.0, 0.0],
            },
            first: 1.0,
            second: 0.0,
        };
        revolved_volume(1, &rev, true, rings, None, 0.0, &[])
    }

    fn arcs(s: f64, whole: f64, count: usize) -> Vec<Ring> {
        (0..count)
            .map(|k| Ring {
                s,
                turned: whole / count as f64,
                from_angle: whole / count as f64 * k as f64,
            })
            .collect()
    }

    #[test]
    fn a_circle_cut_into_arcs_by_the_faces_beside_it_is_one_ring() {
        let expected = TAU * 2.0 / 3.0;
        let mut whole = arcs(0.0, TAU, 1);
        whole.extend(arcs(2.0, -TAU, 1));
        assert!((wall(&whole) - expected).abs() < 1e-9, "{}", wall(&whole));
        // The top circle in four arcs, which is how the bore of that part has its end against four flat
        // faces, listed first as the loop meets them...
        let mut cut = arcs(2.0, -TAU, 4);
        cut.extend(arcs(0.0, TAU, 1));
        assert!((wall(&cut) - expected).abs() < 1e-9, "{}", wall(&cut));
        // ...and both circles in arcs, the bottom one in three of different lengths.
        let mut both = arcs(0.0, TAU, 3);
        both.extend(arcs(2.0, -TAU, 4));
        assert!((wall(&both) - expected).abs() < 1e-9, "{}", wall(&both));
        // Arcs that add up to half a turn are half a wall: a face whose loops go half way round is
        // not asked about here (the seam closes the rest), but the sum of the angles is what counts.
        let half = [
            Ring {
                s: 0.0,
                turned: FRAC_PI_2,
                from_angle: 0.0,
            },
            Ring {
                s: 0.0,
                turned: FRAC_PI_2,
                from_angle: FRAC_PI_2,
            },
            Ring {
                s: 2.0,
                turned: -std::f64::consts::PI,
                from_angle: 0.0,
            },
        ];
        assert!(
            (wall(&half) - expected / 2.0).abs() < 1e-9,
            "{}",
            wall(&half)
        );
    }

    #[test]
    #[should_panic(expected = "more than two circles")]
    fn three_circles_round_one_axis_are_no_face() {
        let mut rings = arcs(0.0, TAU, 1);
        rings.extend(arcs(1.0, -TAU, 1));
        rings.extend(arcs(2.0, TAU, 1));
        wall(&rings);
    }

    /// A small deterministic stream of numbers in `[0, 1)`.
    fn stream(seed: u64) -> impl FnMut() -> f64 {
        let mut state = seed;
        move || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((state >> 33) as f64) / (1u64 << 31) as f64
        }
    }

    /// A bicubic surface with these knots whose control points are a random net about a plane.
    fn wavy(knots_u: Vec<f64>, knots_v: Vec<f64>) -> SplineSurface {
        let (nu, nv) = (knots_u.len() - 4, knots_v.len() - 4);
        let mut next = stream(7);
        let mut controls = Vec::new();
        for i in 0..nu {
            for j in 0..nv {
                controls.push([i as f64, j as f64, 0.6 * next()]);
            }
        }
        SplineSurface {
            degree: [3, 3],
            count: [nu, nv],
            controls,
            knots: [knots_u, knots_v],
        }
    }

    /// Knots over `[0, 2]` with a double knot inside and a single one.
    fn knots() -> Vec<f64> {
        vec![0.0, 0.0, 0.0, 0.0, 0.5, 1.0, 1.0, 1.5, 2.0, 2.0, 2.0, 2.0]
    }

    #[test]
    fn the_basis_functions_add_up_to_one_and_their_derivatives_to_nothing() {
        let knots = knots();
        let count = knots.len() - 4;
        for step in 0..=200 {
            let t = 2.0 * step as f64 / 200.0;
            let k = span(&knots, 3, count, t);
            assert!(knots[k] <= t && (t < knots[k + 1] || k == count - 1));
            let (n, d) = basis_with_derivative(&knots, k, t, 3);
            assert!((n.iter().sum::<f64>() - 1.0).abs() < 1e-14, "{t}");
            assert!(d.iter().sum::<f64>().abs() < 1e-12, "{t}");
            assert!(n.iter().all(|&x| x >= -1e-15));
        }
    }

    #[test]
    fn a_surface_is_evaluated_like_the_library_that_fits_it_and_its_derivatives_agree_with_differences()
     {
        use crate::nurbs::BSplineSurface;
        let surface = wavy(knots(), knots());
        let library = BSplineSurface::new(
            surface.knots[0].clone(),
            surface.knots[1].clone(),
            surface.count[0],
            surface.count[1],
            surface.controls.clone(),
        );
        let h = 1e-6;
        for &(u, v) in &[
            (0.0, 0.0),
            (0.3, 1.7),
            (0.5, 1.07),
            (1.0, 0.5),
            (1.2, 0.5),
            (1.99, 2.0),
            (2.0, 2.0),
        ] {
            let (p, pu, pv) = surface.derivatives(u, v);
            let q = library.point(u, v);
            assert!(length(sub(p, q)) < 1e-12, "{p:?} {q:?}");
            let (a, b) = (surface.at(u + h, v), surface.at(u - h, v));
            let (c, d) = (surface.at(u, v + h), surface.at(u, v - h));
            for k in 0..3 {
                if u > 0.01 && u < 1.98 {
                    assert!(
                        (pu[k] - (a[k] - b[k]) / (2.0 * h)).abs() < 1e-6,
                        "u {k} at {u} {v}"
                    );
                }
                if v > 0.01 && v < 1.98 {
                    assert!(
                        (pv[k] - (c[k] - d[k]) / (2.0 * h)).abs() < 1e-6,
                        "v {k} at {u} {v}"
                    );
                }
            }
        }
    }

    #[test]
    fn ten_gauss_points_integrate_a_polynomial_of_degree_nineteen_exactly() {
        let weights: f64 = GAUSS.iter().map(|g| 2.0 * g.1).sum();
        assert!((weights - 2.0).abs() < 1e-15, "{weights}");
        for degree in [0, 1, 6, 13, 19] {
            let found = gauss(-1.0, 1.0, |x| x.powi(degree));
            let exact = if degree % 2 == 1 {
                0.0
            } else {
                2.0 / (degree + 1) as f64
            };
            assert!((found - exact).abs() < 1e-14, "{degree}: {found} {exact}");
        }
        let found = gauss(0.0, 2.0, |x| 3.0 * x * x);
        assert!((found - 8.0).abs() < 1e-13, "{found}");
    }

    #[test]
    fn the_nearest_point_is_found_with_a_guess_and_without_one() {
        let surface = wavy(knots(), knots());
        for &(u, v) in &[(0.4, 0.6), (1.7, 0.3), (1.0, 1.9)] {
            let (p, pu, pv) = surface.derivatives(u, v);
            let normal = cross(pu, pv);
            let n = normal.map(|x| x / length(normal));
            let target = std::array::from_fn(|k| p[k] + 0.01 * n[k]);
            let (guess, off) = surface.nearest(target, Some([u + 0.05, v - 0.04]));
            assert!((off - 0.01).abs() < 1e-9, "{off}");
            assert!(
                (guess[0] - u).abs() < 1e-6 && (guess[1] - v).abs() < 1e-6,
                "{guess:?}"
            );
            let (found, off) = surface.nearest(target, None);
            assert!(
                (off - 0.01).abs() < 1e-9 && (found[0] - u).abs() < 1e-6,
                "{found:?} {off}"
            );
        }
        // far above the surface, over its corner: the nearest point is the corner
        let corner = surface.at(0.0, 0.0);
        let (at, off) = surface.nearest([corner[0] - 1.0, corner[1] - 1.0, corner[2]], None);
        assert!(
            at[0] < 1e-9 && at[1] < 1e-9 && (off - 2f64.sqrt()).abs() < 1e-6,
            "{at:?} {off}"
        );
    }

    /// A flat square over `[0, 2]^2`: `S(u, v) = (u, v, 0)`, which a bicubic surface is exactly.
    fn flat() -> SplineSurface {
        let knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 2.0, 2.0, 2.0];
        let greville = |i: usize| (knots[i + 1] + knots[i + 2] + knots[i + 3]) / 3.0;
        let mut controls = Vec::new();
        for i in 0..5 {
            for j in 0..5 {
                controls.push([greville(i), greville(j), 0.0]);
            }
        }
        SplineSurface {
            degree: [3, 3],
            count: [5, 5],
            controls,
            knots: [knots.clone(), knots],
        }
    }

    #[test]
    fn the_loops_enclose_what_they_say_and_a_hole_takes_its_area_out() {
        let surface = flat();
        let square = |a: f64, b: f64| vec![[a, a], [b, a], [b, b], [a, b]];
        let outer = square(0.0, 2.0);
        let mut hole = square(0.5, 1.5);
        hole.reverse();
        let measure = |u: f64, v: f64| {
            let (_, su, sv) = surface.derivatives(u, v);
            length(cross(su, sv))
        };
        let one = |_: f64, _: f64| 1.0;
        assert!((surface.loop_integral(std::slice::from_ref(&outer), &one) - 4.0).abs() < 1e-12);
        assert!((surface.loop_integral(&[outer.clone(), hole.clone()], &one) - 3.0).abs() < 1e-12);
        assert!(
            (surface.loop_integral(&[outer.clone(), hole.clone()], &measure) - 3.0).abs() < 1e-12
        );
        // clockwise loops give the area with a minus sign
        let mut turned = outer.clone();
        turned.reverse();
        assert!((surface.loop_integral(&[turned], &one) + 4.0).abs() < 1e-12);
        // a triangle that crosses the knot line at 1: half of the product of its legs
        let triangle = vec![[0.2, 0.3], [1.8, 0.3], [0.2, 1.9]];
        assert!((surface.loop_integral(&[triangle], &one) - 0.5 * 1.6 * 1.6).abs() < 1e-12);
        // the volume under the plane `z = 1` by `p . normal / 3` over the top of a box is its third
        let top = SplineSurface {
            controls: surface.controls.iter().map(|c| [c[0], c[1], 1.0]).collect(),
            ..flat()
        };
        let (volume, area) = nurbs_contribution(1, &top, true, &[outer]);
        assert!(
            (volume - 4.0 / 3.0).abs() < 1e-12 && (area - 4.0).abs() < 1e-12,
            "{volume} {area}"
        );
    }

    #[test]
    #[should_panic(expected = "but it says it agrees (false)")]
    fn a_sense_that_the_loops_do_not_follow_is_found() {
        let surface = flat();
        let loops = vec![vec![[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]]];
        nurbs_contribution(1, &surface, false, &loops);
    }
}
