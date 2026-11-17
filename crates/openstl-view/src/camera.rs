// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Orbit ("turntable") camera and the matrices that describe it.
//!
//! The camera looks at a target point from a distance and moves on a sphere
//! around it: dragging changes yaw (around the model's up axis) and pitch
//! (elevation). Zooming changes the distance, panning moves the target.
//! Computations use `f64`; the matrices are returned as `f32` in the
//! column-major layout OpenGL expects.

use std::f64::consts::PI;

/// Vertical field of view.
const FOV_Y: f64 = 40.0 * PI / 180.0;
/// Rotation caused by one point of mouse drag (half a degree).
pub const ORBIT_RADIANS_PER_POINT: f64 = 0.5 * PI / 180.0;
/// Pitch is kept just short of the poles so the view never flips.
const MAX_PITCH: f64 = PI / 2.0 - 0.01;
const DEFAULT_PITCH: f64 = 25.0 * PI / 180.0;
/// Closest and farthest the camera may be, in model radii.
const MIN_DISTANCE: f64 = 0.01;
const MAX_DISTANCE: f64 = 50.0;

type Vec3 = [f64; 3];

/// Axis that points up in the model.
///
/// STL files do not say, so the user picks: 3D-printing tools usually use Z,
/// Fusion exports Y by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UpAxis {
    /// Z points up.
    #[default]
    Z,
    /// Y points up.
    Y,
}

impl UpAxis {
    /// Every axis, in the order shown to the user.
    pub const ALL: [UpAxis; 2] = [UpAxis::Z, UpAxis::Y];

    /// Human readable name.
    pub fn name(self) -> &'static str {
        match self {
            UpAxis::Z => "Z up",
            UpAxis::Y => "Y up",
        }
    }

    /// Right-handed frame `(a, b, up)`: yaw turns from `a` towards `b`.
    fn frame(self) -> (Vec3, Vec3, Vec3) {
        match self {
            UpAxis::Z => ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
            UpAxis::Y => ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        }
    }

    /// Yaw of the default view: the front of the model, turned a bit to the right.
    fn default_yaw(self) -> f64 {
        match self {
            UpAxis::Z => -50.0 * PI / 180.0, // looking from -Y, towards +X
            UpAxis::Y => 40.0 * PI / 180.0,  // looking from +Z, towards +X
        }
    }
}

/// An orbit camera looking at a model.
#[derive(Debug, Clone, PartialEq)]
pub struct Camera {
    up_axis: UpAxis,
    /// Centre and radius of the model's bounding sphere.
    center: Vec3,
    radius: f64,
    target: Vec3,
    distance: f64,
    yaw: f64,
    pitch: f64,
}

impl Camera {
    /// Frames a model given the corners of its bounding box.
    pub fn fit(bounds_min: [f64; 3], bounds_max: [f64; 3], up_axis: UpAxis) -> Self {
        let center: Vec3 = std::array::from_fn(|i| (bounds_min[i] + bounds_max[i]) * 0.5);
        let radius = norm(sub(bounds_max, bounds_min)) * 0.5;
        let usable = center.iter().all(|c| c.is_finite()) && radius.is_finite() && radius > 0.0;
        let (center, radius) = if usable {
            (center, radius)
        } else {
            ([0.0; 3], 1.0)
        };
        let mut camera = Camera {
            up_axis,
            center,
            radius,
            target: center,
            distance: 1.0,
            yaw: 0.0,
            pitch: 0.0,
        };
        camera.reset();
        camera
    }

    /// Goes back to the default view of the whole model.
    pub fn reset(&mut self) {
        self.target = self.center;
        self.distance = self.radius / (FOV_Y * 0.5).sin() * 1.1;
        self.yaw = self.up_axis.default_yaw();
        self.pitch = DEFAULT_PITCH;
        self.clamp_distance();
    }

    /// Changes the up axis and goes back to the default view.
    pub fn set_up_axis(&mut self, up_axis: UpAxis) {
        self.up_axis = up_axis;
        self.reset();
    }

    /// The current up axis.
    pub fn up_axis(&self) -> UpAxis {
        self.up_axis
    }

    /// Distance from the eye to the target.
    pub fn distance(&self) -> f64 {
        self.distance
    }

    /// Radius of the model's bounding sphere.
    pub fn radius(&self) -> f64 {
        self.radius
    }

    /// The point the camera looks at.
    pub fn target(&self) -> [f64; 3] {
        self.target
    }

    /// Orbits around the target by a mouse drag of `dx`, `dy` points.
    ///
    /// Dragging right brings the near side of the model to the right and
    /// dragging down brings it down, as if the model were grabbed.
    pub fn orbit(&mut self, dx: f64, dy: f64) {
        self.yaw -= dx * ORBIT_RADIANS_PER_POINT;
        self.pitch = (self.pitch + dy * ORBIT_RADIANS_PER_POINT).clamp(-MAX_PITCH, MAX_PITCH);
    }

    /// Zooms by `factor`: above 1 moves closer, below 1 moves away.
    pub fn zoom(&mut self, factor: f64) {
        if factor.is_finite() && factor > 0.0 {
            self.distance /= factor;
            self.clamp_distance();
        }
    }

    /// Slides the view by a mouse drag of `dx`, `dy` points in a viewport that
    /// is `viewport_height` points tall: the model follows the cursor.
    pub fn pan(&mut self, dx: f64, dy: f64, viewport_height: f64) {
        if viewport_height <= 0.0 {
            return;
        }
        let per_point = 2.0 * self.distance * (FOV_Y * 0.5).tan() / viewport_height;
        let (right, up, _) = self.basis();
        for i in 0..3 {
            self.target[i] += (-right[i] * dx + up[i] * dy) * per_point;
        }
    }

    /// Position of the eye.
    pub fn eye(&self) -> [f64; 3] {
        let dir = self.eye_direction();
        std::array::from_fn(|i| self.target[i] + dir[i] * self.distance)
    }

    /// Near and far clipping distances that enclose the whole model.
    pub fn near_far(&self) -> (f64, f64) {
        let to_center = norm(sub(self.eye(), self.center));
        let near = ((to_center - self.radius) * 0.9).max(0.001 * self.radius);
        let far = to_center + self.radius * 1.1;
        (near, far)
    }

    /// World-to-view matrix, column-major.
    pub fn view_matrix(&self) -> [f32; 16] {
        let (right, up, forward) = self.basis();
        let eye = self.eye();
        to_gl([
            [right[0], right[1], right[2], -dot(right, eye)],
            [up[0], up[1], up[2], -dot(up, eye)],
            [-forward[0], -forward[1], -forward[2], dot(forward, eye)],
            [0.0, 0.0, 0.0, 1.0],
        ])
    }

    /// Perspective projection matrix (OpenGL clip space), column-major.
    pub fn projection_matrix(&self, aspect: f64) -> [f32; 16] {
        let aspect = if aspect.is_finite() && aspect > 0.0 {
            aspect
        } else {
            1.0
        };
        let (near, far) = self.near_far();
        let f = 1.0 / (FOV_Y * 0.5).tan();
        to_gl([
            [f / aspect, 0.0, 0.0, 0.0],
            [0.0, f, 0.0, 0.0],
            [
                0.0,
                0.0,
                (far + near) / (near - far),
                2.0 * far * near / (near - far),
            ],
            [0.0, 0.0, -1.0, 0.0],
        ])
    }

    /// Unit vector from the target towards the eye.
    fn eye_direction(&self) -> Vec3 {
        let (a, b, up) = self.up_axis.frame();
        let (cp, sp) = (self.pitch.cos(), self.pitch.sin());
        let (cy, sy) = (self.yaw.cos(), self.yaw.sin());
        std::array::from_fn(|i| a[i] * cp * cy + b[i] * cp * sy + up[i] * sp)
    }

    /// Camera axes in world space: `(right, up, forward)`.
    fn basis(&self) -> (Vec3, Vec3, Vec3) {
        let (_, _, world_up) = self.up_axis.frame();
        let dir = self.eye_direction();
        let forward = dir.map(|c| -c);
        let right = normalize(cross(forward, world_up));
        let up = cross(right, forward);
        (right, up, forward)
    }

    fn clamp_distance(&mut self) {
        self.distance = self
            .distance
            .clamp(MIN_DISTANCE * self.radius, MAX_DISTANCE * self.radius);
    }
}

/// Rows of a matrix to the column-major `f32` array OpenGL wants.
fn to_gl(rows: [[f64; 4]; 4]) -> [f32; 16] {
    std::array::from_fn(|i| rows[i % 4][i / 4] as f32)
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm(a: Vec3) -> f64 {
    dot(a, a).sqrt()
}

fn normalize(a: Vec3) -> Vec3 {
    let n = norm(a);
    a.map(|c| c / n)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Multiplies a column-major matrix with the point `(p, 1)`.
    fn apply(m: &[f32; 16], p: Vec3) -> [f64; 4] {
        std::array::from_fn(|row| {
            (0..3)
                .map(|c| f64::from(m[c * 4 + row]) * p[c])
                .sum::<f64>()
                + f64::from(m[12 + row])
        })
    }

    fn assert_close(a: f64, b: f64, tolerance: f64) {
        assert!((a - b).abs() <= tolerance, "{a} is not close to {b}");
    }

    fn camera(up_axis: UpAxis) -> Camera {
        Camera::fit([-1.0, -2.0, -3.0], [3.0, 2.0, 1.0], up_axis)
    }

    #[test]
    fn fit_looks_at_the_centre_from_outside_the_model() {
        let c = camera(UpAxis::Z);
        assert_eq!(c.target(), [1.0, 0.0, -1.0]);
        assert!(c.distance() > c.radius());
        let view = apply(&c.view_matrix(), c.target());
        assert_close(view[0], 0.0, 1e-5);
        assert_close(view[1], 0.0, 1e-5);
        assert_close(view[2], -c.distance(), 1e-4);
    }

    #[test]
    fn the_eye_sits_at_the_origin_of_view_space() {
        let c = camera(UpAxis::Y);
        let eye = apply(&c.view_matrix(), c.eye());
        for coordinate in &eye[..3] {
            assert_close(*coordinate, 0.0, 1e-4);
        }
    }

    #[test]
    fn up_is_up_on_screen_for_both_axes() {
        for axis in UpAxis::ALL {
            let c = camera(axis);
            let (_, _, world_up) = axis.frame();
            let above: Vec3 = std::array::from_fn(|i| c.target()[i] + world_up[i]);
            let v = apply(&c.view_matrix(), above);
            assert!(
                v[1] > 0.5,
                "{}: up must go up on screen, got {v:?}",
                axis.name()
            );
            assert_close(v[0], 0.0, 1e-5);
        }
    }

    #[test]
    fn the_default_view_is_from_above_for_both_axes() {
        for axis in UpAxis::ALL {
            let c = camera(axis);
            let (_, _, world_up) = axis.frame();
            let height = dot(sub(c.eye(), c.target()), world_up);
            assert!(height > 0.0, "{}: eye below the model", axis.name());
        }
    }

    #[test]
    fn dragging_right_brings_the_near_side_to_the_right() {
        let mut c = camera(UpAxis::Z);
        let near_side: Vec3 = std::array::from_fn(|i| c.target()[i] + c.eye_direction()[i]);
        assert_close(apply(&c.view_matrix(), near_side)[0], 0.0, 1e-5);
        c.orbit(50.0, 0.0);
        assert!(apply(&c.view_matrix(), near_side)[0] > 0.1);
    }

    #[test]
    fn dragging_down_brings_the_near_side_down() {
        let mut c = camera(UpAxis::Y);
        let near_side: Vec3 = std::array::from_fn(|i| c.target()[i] + c.eye_direction()[i]);
        c.orbit(0.0, 50.0);
        assert!(apply(&c.view_matrix(), near_side)[1] < -0.05);
    }

    #[test]
    fn a_full_turn_returns_to_the_same_view() {
        let mut c = camera(UpAxis::Z);
        let before = c.eye();
        c.orbit(2.0 * PI / ORBIT_RADIANS_PER_POINT, 0.0);
        for (now, then) in c.eye().into_iter().zip(before) {
            assert_close(now, then, 1e-9);
        }
    }

    #[test]
    fn pitch_never_reaches_the_poles() {
        for axis in UpAxis::ALL {
            for dy in [1e9, -1e9] {
                let mut c = camera(axis);
                c.orbit(0.0, dy);
                let (_, _, world_up) = axis.frame();
                let height = dot(sub(c.eye(), c.target()), world_up).abs();
                assert!(height < c.distance(), "the view would flip");
                assert!(c.view_matrix().iter().all(|v| v.is_finite()));
            }
        }
    }

    #[test]
    fn zoom_scales_the_distance_within_limits() {
        let mut c = camera(UpAxis::Z);
        let start = c.distance();
        c.zoom(2.0);
        assert_close(c.distance(), start / 2.0, 1e-12);
        c.zoom(1.0);
        assert_close(c.distance(), start / 2.0, 1e-12);
        c.zoom(1e12);
        assert_close(c.distance(), MIN_DISTANCE * c.radius(), 1e-12);
        c.zoom(1e-12);
        assert_close(c.distance(), MAX_DISTANCE * c.radius(), 1e-9);
        c.zoom(f64::NAN);
        c.zoom(-3.0);
        assert_close(c.distance(), MAX_DISTANCE * c.radius(), 1e-9);
    }

    #[test]
    fn pan_makes_the_model_follow_the_cursor() {
        let mut c = camera(UpAxis::Z);
        let old_target = c.target();
        let per_point = 2.0 * c.distance() * (FOV_Y * 0.5).tan() / 600.0;
        // Drag 10 points right and 4 points down (screen y grows downwards).
        c.pan(10.0, 4.0, 600.0);
        let v = apply(&c.view_matrix(), old_target);
        assert_close(v[0], 10.0 * per_point, 1e-4); // the old target moved right...
        assert_close(v[1], -4.0 * per_point, 1e-4); // ...and down, like the cursor
        assert_close(v[2], -c.distance(), 1e-4);
    }

    #[test]
    fn reset_restores_the_default_view() {
        let mut c = camera(UpAxis::Z);
        let initial = c.clone();
        c.orbit(40.0, -20.0);
        c.zoom(3.0);
        c.pan(30.0, 30.0, 500.0);
        assert_ne!(c, initial);
        c.reset();
        assert_eq!(c, initial);
    }

    #[test]
    fn changing_the_up_axis_reframes_the_model() {
        let mut c = camera(UpAxis::Z);
        c.set_up_axis(UpAxis::Y);
        assert_eq!(c, camera(UpAxis::Y));
        assert_eq!(c.up_axis(), UpAxis::Y);
    }

    #[test]
    fn projection_maps_the_view_axis_and_the_frustum_edge() {
        let c = camera(UpAxis::Z);
        let p = c.projection_matrix(2.0);
        let project = |v: Vec3| {
            let q = apply(&p, v);
            [q[0] / q[3], q[1] / q[3], q[2] / q[3]]
        };
        let d = c.distance();
        let on_axis = project([0.0, 0.0, -d]);
        assert_close(on_axis[0], 0.0, 1e-6);
        assert_close(on_axis[1], 0.0, 1e-6);
        assert!(on_axis[2] > -1.0 && on_axis[2] < 1.0);
        // The top of the frustum at distance d is at y = d * tan(fov / 2); x is squeezed by the aspect.
        let top = project([0.0, d * (FOV_Y * 0.5).tan(), -d]);
        assert_close(top[1], 1.0, 1e-5);
        let side = project([d * (FOV_Y * 0.5).tan() * 2.0, 0.0, -d]);
        assert_close(side[0], 1.0, 1e-5);
    }

    #[test]
    fn clipping_planes_enclose_the_whole_model() {
        let mut c = camera(UpAxis::Z);
        for factor in [0.05, 1.0, 20.0] {
            c.reset();
            c.zoom(factor);
            let (near, far) = c.near_far();
            let to_center = norm(sub(c.eye(), [1.0, 0.0, -1.0]));
            assert!(near > 0.0 && near < far);
            assert!(far >= to_center + c.radius(), "far plane cuts the model");
            assert!(near <= (to_center - c.radius()).max(0.001 * c.radius()) + 1e-12);
        }
    }

    #[test]
    fn degenerate_bounds_still_give_a_usable_camera() {
        for bounds in [([0.0; 3], [0.0; 3]), ([f64::NAN; 3], [1.0; 3])] {
            let c = Camera::fit(bounds.0, bounds.1, UpAxis::Z);
            assert!(c.radius() > 0.0 && c.distance() > 0.0);
            assert!(c.view_matrix().iter().all(|v| v.is_finite()));
            assert!(c.projection_matrix(1.5).iter().all(|v| v.is_finite()));
        }
    }
}
