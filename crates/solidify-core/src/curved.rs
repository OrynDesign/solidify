// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The curved surfaces the converter can recognise: cylinders, cones, tori and
//! spheres, and the surfaces that a free-form curve sweeps along a line.
//!
//! The first four are surfaces of revolution about an axis: each has a point on its
//! axis, a unit direction for the axis and a reference direction perpendicular to
//! it, where the angle about the axis starts. Every circle of such a surface that
//! lies in a plane perpendicular to the axis (a *ring*) is a circle of the CAD
//! file, which is why the rest of the converter can treat them alike: the edges
//! between these surfaces and their neighbours are rings, and the signed distance
//! of a point from the surface and its gradient are all that is needed to move a
//! corner onto it.
//!
//! * a **cylinder** has one radius;
//! * a **cone** has its apex, its axis pointing to the side where it widens, and
//!   its half angle (between the axis and a straight line of the surface);
//! * a **torus** has its centre, its axis, the radius of the circle its tube
//!   follows (`major`) and the radius of the tube (`minor`);
//! * a **sphere** has its centre and a radius. Its axis is only the direction its
//!   rings are seen from: every line through the centre would do.
//!
//! In the profile of a surface, the half plane at one angle with the axis as its
//! edge, a cylinder is a line parallel to the axis, a cone a slanted line, a torus a
//! circle that does not touch the axis and a sphere a circle centred on it.

use std::sync::Arc;

use crate::cylinder::Cylinder;
use crate::spline::BSpline;
use crate::validate::{cross, dot, norm, sub};

/// A cone: `radius = height * tan(half_angle)` at `height` along the axis from
/// the apex.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Cone {
    pub apex: [f64; 3],
    /// Unit direction of the axis, from the apex towards the side where it widens.
    pub axis: [f64; 3],
    pub ref_dir: [f64; 3],
    /// Angle between the axis and the surface, in radians, between 0 and a right angle.
    pub half_angle: f64,
    /// Height from the apex of the ring the file describes the cone by.
    pub base: f64,
    pub concave: bool,
}

/// A torus: the tube of radius `minor` that follows the circle of radius `major`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Torus {
    pub centre: [f64; 3],
    pub axis: [f64; 3],
    pub ref_dir: [f64; 3],
    pub major: f64,
    pub minor: f64,
    pub concave: bool,
}

/// A sphere (or the part of one a face covers).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Sphere {
    pub centre: [f64; 3],
    pub axis: [f64; 3],
    pub ref_dir: [f64; 3],
    pub radius: f64,
    pub concave: bool,
}

/// A wall of a free-form outline: the surface that a curve sweeps when it moves along a line
/// (an *extrusion*), the way a cylinder is swept by a circle.
///
/// The curve (`profile`) lies in the plane through `origin` perpendicular to `axis`; a
/// point of the surface is a point of the curve and a height along the axis. The normal of
/// the surface at a point is the tangent of the curve crossed with the axis, which for a
/// curve that runs counter-clockwise about the axis points away from it, as it does on a
/// cylinder.
#[derive(Debug, Clone)]
pub(crate) struct Extrusion {
    /// A point of the plane of the profile.
    pub origin: [f64; 3],
    /// Unit direction of the extrusion.
    pub axis: [f64; 3],
    /// A unit direction perpendicular to the axis, the same one a cylinder round this axis has.
    pub ref_dir: [f64; 3],
    pub profile: Arc<BSpline>,
    /// The normal of the face points against the normal of the surface.
    pub concave: bool,
}

impl Extrusion {
    /// `p` taken to the plane of the profile along the axis.
    fn flatten(&self, p: [f64; 3]) -> [f64; 3] {
        let lift = dot(sub(p, self.origin), self.axis);
        std::array::from_fn(|i| p[i] - lift * self.axis[i])
    }

    /// The parameter of the point of the profile nearest to `p`.
    pub(crate) fn parameter(&self, p: [f64; 3]) -> f64 {
        self.profile.closest(self.flatten(p)).0
    }

    /// Is the material outside the surface, as in a hole or a rounded inside corner, rather than
    /// inside it as in an outline? `concave` says how the normal of the face stands against that
    /// of the surface, which depends on the way the profile is run; this is what the wall is
    /// like: whether the normal of the solid points towards the middle of the curve. Summed all
    /// along the curve it is, for a closed one, minus twice the area it encloses where the solid
    /// is inside it and plus that where it is outside; an open one is judged the same way
    /// against the mean of its points.
    pub(crate) fn material_outside(&self) -> bool {
        const SAMPLES: usize = 64;
        let at = |k: usize| k as f64 / SAMPLES as f64;
        let closed = self.profile.is_closed();
        let count = if closed { SAMPLES } else { SAMPLES + 1 };
        let points: Vec<[f64; 3]> = (0..count).map(|k| self.profile.point(at(k))).collect();
        let middle: [f64; 3] =
            std::array::from_fn(|i| points.iter().map(|p| p[i]).sum::<f64>() / points.len() as f64);
        let outward = if self.concave { -1.0 } else { 1.0 };
        let towards: f64 = points
            .iter()
            .enumerate()
            .filter_map(|(k, &p)| {
                let normal = unit_or_none(cross(self.profile.tangent(at(k)), self.axis))?;
                Some(outward * dot(normal, sub(middle, p)))
            })
            .sum();
        towards > 0.0
    }

    /// `p` in the plane of the profile, the point of the profile nearest to it, and the unit
    /// normal of the surface there.
    fn nearest(&self, p: [f64; 3]) -> ([f64; 3], [f64; 3], [f64; 3]) {
        let flat = self.flatten(p);
        let (t, c) = self.profile.closest(flat);
        let normal = unit_or_none(cross(self.profile.tangent(t), self.axis)).unwrap_or([0.0; 3]);
        (flat, c, normal)
    }
}

/// One of the curved surfaces.
#[derive(Debug, Clone)]
pub(crate) enum Curved {
    Cylinder(Cylinder),
    Cone(Cone),
    Torus(Torus),
    Sphere(Sphere),
    Extrusion(Extrusion),
}

/// What a surface is, without its numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Cylinder,
    Cone,
    Torus,
    Sphere,
    Extrusion,
}

fn unit_or_none(v: [f64; 3]) -> Option<[f64; 3]> {
    let length = norm(v);
    (length > 0.0 && length.is_finite()).then(|| v.map(|x| x / length))
}

impl Curved {
    pub(crate) fn kind(&self) -> Kind {
        match self {
            Curved::Cylinder(_) => Kind::Cylinder,
            Curved::Cone(_) => Kind::Cone,
            Curved::Torus(_) => Kind::Torus,
            Curved::Sphere(_) => Kind::Sphere,
            Curved::Extrusion(_) => Kind::Extrusion,
        }
    }

    /// A point of the axis: the apex of a cone, the centre of a torus or a sphere,
    /// and for a cylinder the point its description starts from.
    pub(crate) fn origin(&self) -> [f64; 3] {
        match self {
            Curved::Cylinder(c) => c.origin,
            Curved::Cone(c) => c.apex,
            Curved::Torus(t) => t.centre,
            Curved::Sphere(s) => s.centre,
            Curved::Extrusion(e) => e.origin,
        }
    }

    pub(crate) fn axis(&self) -> [f64; 3] {
        match self {
            Curved::Cylinder(c) => c.axis,
            Curved::Cone(c) => c.axis,
            Curved::Torus(t) => t.axis,
            Curved::Sphere(s) => s.axis,
            Curved::Extrusion(e) => e.axis,
        }
    }

    /// The direction every circle of the surface starts from.
    pub(crate) fn ref_dir(&self) -> [f64; 3] {
        match self {
            Curved::Cylinder(c) => c.ref_dir,
            Curved::Cone(c) => c.ref_dir,
            Curved::Torus(t) => t.ref_dir,
            Curved::Sphere(s) => s.ref_dir,
            Curved::Extrusion(e) => e.ref_dir,
        }
    }

    /// The material is on the side of the axis that the surface bulges away from
    /// (a hole, a fillet of an inside corner): the normal of the face points the
    /// other way from the normal of the surface.
    pub(crate) fn concave(&self) -> bool {
        match self {
            Curved::Cylinder(c) => c.concave,
            Curved::Cone(c) => c.concave,
            Curved::Torus(t) => t.concave,
            Curved::Sphere(s) => s.concave,
            Curved::Extrusion(e) => e.concave,
        }
    }

    pub(crate) fn set_concave(&mut self, concave: bool) {
        match self {
            Curved::Cylinder(c) => c.concave = concave,
            Curved::Cone(c) => c.concave = concave,
            Curved::Torus(t) => t.concave = concave,
            Curved::Sphere(s) => s.concave = concave,
            Curved::Extrusion(e) => e.concave = concave,
        }
    }

    /// The same surface turned about the point of its axis nearest to `near` so that
    /// the axis is `axis` (a unit direction, pointing the same general way as the
    /// old one), with the reference direction every circle round that axis starts
    /// from. Nothing else about it changes: not the radii, the angle or the
    /// heights of its points along the axis.
    pub(crate) fn with_axis(&self, axis: [f64; 3], near: [f64; 3]) -> Curved {
        let (old, origin) = (self.axis(), self.origin());
        let pivot_height = dot(sub(near, origin), old);
        // The origin sits at `-pivot_height` from the pivot, along the axis: it keeps
        // that distance along the new one (and does not move at all when the axis
        // does not change).
        let moved: [f64; 3] =
            std::array::from_fn(|i| origin[i] + pivot_height * (old[i] - axis[i]));
        self.placed(axis, moved)
    }

    /// The same surface with its axis through `origin`, along `axis`.
    pub(crate) fn placed(&self, axis: [f64; 3], origin: [f64; 3]) -> Curved {
        let ref_dir = crate::cylinder::start_direction(axis);
        let mut surface = self.clone();
        match &mut surface {
            Curved::Cylinder(c) => (c.origin, c.axis, c.ref_dir) = (origin, axis, ref_dir),
            Curved::Cone(c) => (c.apex, c.axis, c.ref_dir) = (origin, axis, ref_dir),
            Curved::Torus(t) => (t.centre, t.axis, t.ref_dir) = (origin, axis, ref_dir),
            Curved::Sphere(s) => (s.centre, s.axis, s.ref_dir) = (origin, axis, ref_dir),
            // A free-form wall is not turned or moved: its profile stays where it is.
            Curved::Extrusion(_) => {}
        }
        surface
    }

    /// Turns the direction every circle of the surface starts from by `angle` about `axis`, a unit
    /// direction along the line of the surface's axis (the same one for surfaces whose axes point
    /// either way along it, so that they turn alike). A wall swept by a free-form curve has no
    /// such direction to speak of.
    pub(crate) fn turn_reference(&mut self, axis: [f64; 3], angle: f64) {
        let (s, c) = angle.sin_cos();
        let turned = |r: [f64; 3]| -> [f64; 3] {
            let side = cross(axis, r);
            std::array::from_fn(|i| c * r[i] + s * side[i])
        };
        match self {
            Curved::Cylinder(x) => x.ref_dir = turned(x.ref_dir),
            Curved::Cone(x) => x.ref_dir = turned(x.ref_dir),
            Curved::Torus(x) => x.ref_dir = turned(x.ref_dir),
            Curved::Sphere(x) => x.ref_dir = turned(x.ref_dir),
            Curved::Extrusion(_) => {}
        }
    }

    /// Height along the axis from the origin, and distance from the axis.
    pub(crate) fn profile(&self, p: [f64; 3]) -> (f64, f64) {
        if let Curved::Extrusion(e) = self {
            // The height along the axis and the distance from the profile.
            let (flat, c, _) = e.nearest(p);
            return (dot(sub(p, e.origin), e.axis), norm(sub(flat, c)));
        }
        let axis = self.axis();
        let r = sub(p, self.origin());
        let h = dot(r, axis);
        let flat = [r[0] - h * axis[0], r[1] - h * axis[1], r[2] - h * axis[2]];
        (h, norm(flat))
    }

    /// Angle of `p` about the axis, from the reference direction, counter-clockwise.
    pub(crate) fn angle(&self, p: [f64; 3]) -> f64 {
        let r = sub(p, self.origin());
        let side = cross(self.axis(), self.ref_dir());
        dot(r, side).atan2(dot(r, self.ref_dir()))
    }

    /// Unit direction from the axis to `p`; none when `p` is on the axis.
    pub(crate) fn radial(&self, p: [f64; 3]) -> Option<[f64; 3]> {
        if let Curved::Extrusion(e) = self {
            return Some(e.nearest(p).2);
        }
        let axis = self.axis();
        let r = sub(p, self.origin());
        let h = dot(r, axis);
        unit_or_none([r[0] - h * axis[0], r[1] - h * axis[1], r[2] - h * axis[2]])
    }

    /// Signed distance of `p` from the surface, positive on the side the normal
    /// of the surface points to: away from the axis for a cylinder, a cone, the
    /// tube of a torus and a sphere. Close to the surface it is the distance.
    pub(crate) fn distance(&self, p: [f64; 3]) -> f64 {
        if let Curved::Extrusion(e) = self {
            // Along the normal of the surface, which at the nearest point of the profile is the
            // direction to the point.
            let (flat, c, normal) = e.nearest(p);
            return dot(sub(flat, c), normal);
        }
        let (h, rho) = self.profile(p);
        match self {
            Curved::Cylinder(c) => rho - c.radius,
            Curved::Cone(c) => {
                let (s, k) = c.half_angle.sin_cos();
                rho * k - h * s
            }
            Curved::Torus(t) => ((rho - t.major).powi(2) + h * h).sqrt() - t.minor,
            Curved::Sphere(s) => ((rho * rho) + h * h).sqrt() - s.radius,
            Curved::Extrusion(_) => unreachable!("handled above"),
        }
    }

    /// Unit vector in which [`Curved::distance`] grows fastest (the normal of the
    /// surface); none where it is not defined.
    pub(crate) fn gradient(&self, p: [f64; 3]) -> Option<[f64; 3]> {
        if let Curved::Extrusion(e) = self {
            return unit_or_none(e.nearest(p).2);
        }
        let axis = self.axis();
        let (h, rho) = self.profile(p);
        let radial = self.radial(p);
        match self {
            Curved::Cylinder(_) => radial,
            Curved::Cone(c) => {
                let (s, k) = c.half_angle.sin_cos();
                let radial = radial?;
                Some(std::array::from_fn(|i| k * radial[i] - s * axis[i]))
            }
            Curved::Torus(t) => {
                let radial = radial.unwrap_or([0.0; 3]);
                let (dr, length) = (rho - t.major, ((rho - t.major).powi(2) + h * h).sqrt());
                (length > 0.0)
                    .then(|| std::array::from_fn(|i| (dr * radial[i] + h * axis[i]) / length))
            }
            Curved::Sphere(_) => {
                let r = sub(p, self.origin());
                unit_or_none(r)
            }
            Curved::Extrusion(_) => unreachable!("handled above"),
        }
    }

    /// [`Curved::gradient`] and [`Curved::distance`] of `p` together, from one look at where `p` is (none where the
    /// gradient is none).
    pub(crate) fn gradient_and_distance(&self, p: [f64; 3]) -> Option<([f64; 3], f64)> {
        if let Curved::Extrusion(_) = self {
            return Some((self.gradient(p)?, self.distance(p)));
        }
        let axis = self.axis();
        let r = sub(p, self.origin());
        let h = dot(r, axis);
        let flat = [r[0] - h * axis[0], r[1] - h * axis[1], r[2] - h * axis[2]];
        let rho = norm(flat);
        let radial = (rho > 0.0 && rho.is_finite()).then(|| flat.map(|x| x / rho));
        match self {
            Curved::Cylinder(c) => Some((radial?, rho - c.radius)),
            Curved::Cone(c) => {
                let (s, k) = c.half_angle.sin_cos();
                let radial = radial?;
                Some((
                    std::array::from_fn(|i| k * radial[i] - s * axis[i]),
                    rho * k - h * s,
                ))
            }
            Curved::Torus(t) => {
                let radial = radial.unwrap_or([0.0; 3]);
                let (dr, length) = (rho - t.major, ((rho - t.major).powi(2) + h * h).sqrt());
                let gradient = (length > 0.0)
                    .then(|| std::array::from_fn(|i| (dr * radial[i] + h * axis[i]) / length))?;
                Some((gradient, length - t.minor))
            }
            Curved::Sphere(s) => Some((unit_or_none(r)?, ((rho * rho) + h * h).sqrt() - s.radius)),
            Curved::Extrusion(_) => unreachable!("handled above"),
        }
    }

    /// The point of the ring of the surface at height `h` (from the origin) and
    /// distance `rho` from the axis, at an angle about the axis.
    pub(crate) fn ring_point(&self, angle: f64, h: f64, rho: f64) -> [f64; 3] {
        let (s, c) = angle.sin_cos();
        let (axis, u) = (self.axis(), self.ref_dir());
        let side = cross(axis, u);
        let origin = self.origin();
        std::array::from_fn(|i| origin[i] + h * axis[i] + rho * (c * u[i] + s * side[i]))
    }
}

impl From<Cylinder> for Curved {
    fn from(cylinder: Cylinder) -> Self {
        Curved::Cylinder(cylinder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cylinder::frame_of;

    fn frame(axis: [f64; 3]) -> ([f64; 3], [f64; 3]) {
        let (u, _) = frame_of(axis);
        (axis, u)
    }

    #[test]
    fn a_point_on_each_surface_is_at_distance_zero_and_the_gradient_points_out() {
        let (axis, ref_dir) = frame([0.0, 0.0, 1.0]);
        let cone = Curved::Cone(Cone {
            apex: [1.0, 2.0, 3.0],
            axis,
            ref_dir,
            half_angle: 0.5,
            base: 4.0,
            concave: false,
        });
        let torus = Curved::Torus(Torus {
            centre: [1.0, 2.0, 3.0],
            axis,
            ref_dir,
            major: 5.0,
            minor: 1.5,
            concave: false,
        });
        let sphere = Curved::Sphere(Sphere {
            centre: [1.0, 2.0, 3.0],
            axis,
            ref_dir,
            radius: 2.5,
            concave: false,
        });
        let cylinder = Curved::Cylinder(Cylinder {
            origin: [1.0, 2.0, 3.0],
            axis,
            ref_dir,
            radius: 2.0,
            concave: false,
        });
        // a point at angle 0.7 about the axis
        let angle: f64 = 0.7;
        let ring = |c: &Curved, h: f64, rho: f64| c.ring_point(angle, h, rho);
        let samples = [
            (cylinder.clone(), ring(&cylinder, 1.3, 2.0)),
            (cone.clone(), ring(&cone, 4.0, 4.0 * 0.5f64.tan())),
            (
                torus.clone(),
                ring(&torus, 1.5 * 0.4f64.sin(), 5.0 + 1.5 * 0.4f64.cos()),
            ),
            (
                sphere.clone(),
                ring(&sphere, 2.5 * 0.9f64.sin(), 2.5 * 0.9f64.cos()),
            ),
        ];
        for (surface, p) in samples {
            assert!(
                surface.distance(p).abs() < 1e-12,
                "{:?}: {}",
                surface.kind(),
                surface.distance(p)
            );
            // Walking along the gradient leaves the surface by the same distance.
            let g = surface.gradient(p).expect("a gradient");
            assert!((norm(g) - 1.0).abs() < 1e-12);
            let moved = std::array::from_fn(|i| p[i] + 1e-4 * g[i]);
            let d = surface.distance(moved);
            assert!((d - 1e-4).abs() < 1e-8, "{:?}: {d}", surface.kind());
            // The angle about the axis comes back.
            assert!(
                (surface.angle(p) - angle).abs() < 1e-12,
                "{:?}",
                surface.kind()
            );
        }
    }

    #[test]
    fn the_gradient_and_the_distance_together_are_the_two_alone_to_the_last_bit() {
        let mut seed = 21u64;
        let mut random = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5
        };
        for size in [0.1, 1.0, 10.0] {
            // Surfaces of every kind about an axis of no particular direction, at a place of their own, both ways round.
            let axis = unit_or_none([0.3, -0.7, 1.9]).unwrap();
            let (ref_dir, _) = frame_of(axis);
            let origin = [1.0 * size, 2.0 * size, -3.0 * size];
            for concave in [false, true] {
                let surfaces = [
                    Curved::Cylinder(Cylinder {
                        origin,
                        axis,
                        ref_dir,
                        radius: 2.0 * size,
                        concave,
                    }),
                    Curved::Cone(Cone {
                        apex: origin,
                        axis,
                        ref_dir,
                        half_angle: 0.5,
                        base: 4.0 * size,
                        concave,
                    }),
                    Curved::Torus(Torus {
                        centre: origin,
                        axis,
                        ref_dir,
                        major: 5.0 * size,
                        minor: 1.5 * size,
                        concave,
                    }),
                    Curved::Sphere(Sphere {
                        centre: origin,
                        axis,
                        ref_dir,
                        radius: 2.5 * size,
                        concave,
                    }),
                ];
                for surface in &surfaces {
                    // Near the surface, far from it, at the origin, and on the axis.
                    let mut points: Vec<[f64; 3]> = (0..300)
                        .map(|k| {
                            let spread = size * [0.5, 3.0, 12.0][k % 3];
                            std::array::from_fn(|i| origin[i] + spread * random())
                        })
                        .collect();
                    points.push(origin);
                    points.push(std::array::from_fn(|i| origin[i] + 2.0 * size * axis[i]));
                    for p in points {
                        let (alone, together) = (
                            surface.gradient(p).map(|g| (g, surface.distance(p))),
                            surface.gradient_and_distance(p),
                        );
                        let bits = |x: Option<([f64; 3], f64)>| {
                            x.map(|(g, d)| (g.map(f64::to_bits), d.to_bits()))
                        };
                        assert_eq!(bits(alone), bits(together), "{:?} at {p:?}", surface.kind());
                    }
                }
            }
        }
    }

    #[test]
    fn a_cone_is_its_own_tangent_along_a_straight_line() {
        let (axis, ref_dir) = frame([0.0, 1.0, 0.0]);
        let cone = Curved::Cone(Cone {
            apex: [0.0; 3],
            axis,
            ref_dir,
            half_angle: 0.3,
            base: 2.0,
            concave: false,
        });
        // Points along one straight line of the cone are all on it.
        for h in [0.5, 1.0, 7.0] {
            let p = cone.ring_point(1.1, h, h * 0.3f64.tan());
            assert!(cone.distance(p).abs() < 1e-12);
        }
        // The normal is perpendicular to that line.
        let (a, b) = (
            cone.ring_point(1.1, 1.0, 0.3f64.tan()),
            cone.ring_point(1.1, 3.0, 3.0 * 0.3f64.tan()),
        );
        let g = cone.gradient(a).unwrap();
        assert!(dot(g, sub(b, a)).abs() < 1e-12);
    }

    /// An extrusion along z of the curve through `points`.
    fn extrusion_of(points: &[[f64; 3]], concave: bool) -> Extrusion {
        let (axis, ref_dir) = frame([0.0, 0.0, 1.0]);
        Extrusion {
            origin: [0.0; 3],
            axis,
            ref_dir,
            profile: Arc::new(BSpline::interpolate(points).expect("a curve")),
            concave,
        }
    }

    #[test]
    fn a_wall_faces_inwards_where_the_normal_of_the_solid_points_to_the_middle_of_its_curve() {
        // A closed curve, counter-clockwise: the normal of the surface points out. The face is
        // against it (`concave`) when the solid is inside, so that is a hole, and the other
        // way round when it is not.
        let (a, b) = (6.0f64, 4.0f64);
        let mut round: Vec<[f64; 3]> = (0..24)
            .map(|k| {
                let t = std::f64::consts::TAU * f64::from(k) / 24.0;
                // a flattened circle that bends unevenly
                [
                    a * t.cos().powi(3).signum() * t.cos().abs().powf(0.5),
                    b * t.sin(),
                    0.0,
                ]
            })
            .collect();
        round.push(round[0]);
        let reversed: Vec<[f64; 3]> = round.iter().rev().copied().collect();
        for (points, concave, expected) in [
            (&round, false, false), // a boss: the solid is inside, the face is not against
            (&round, true, true),   // a hole
            (&reversed, false, true), // run the other way, the same face needs the other flag
            (&reversed, true, false),
        ] {
            assert_eq!(extrusion_of(points, concave).material_outside(), expected);
        }
        // An open curve, an arc about the origin run counter-clockwise: the same judgement.
        let arc: Vec<[f64; 3]> = (0..=12)
            .map(|k| {
                let t = std::f64::consts::FRAC_PI_2 * f64::from(k) / 12.0;
                [5.0 * t.cos(), 5.0 * t.sin(), 0.0]
            })
            .collect();
        assert!(!extrusion_of(&arc, false).material_outside());
        assert!(extrusion_of(&arc, true).material_outside());
    }
}
