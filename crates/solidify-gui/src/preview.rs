// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! A software picture of the window, for looking at the layout without opening
//! it (tests only).
//!
//! egui turns a frame into triangles with colours and texture coordinates; this
//! module draws those triangles into an image on the CPU, with the glyphs of the
//! font atlas, and writes it as a PPM file. It is a rough tool: the 3D view is a
//! grey-blue disc where the model would be framed, there is no gamma handling
//! beyond what egui itself does, and edges are as soft as egui makes them. But
//! text, colours, spacing, clipping and the order of the layers are the real ones.
//!
//! `cargo test -p solidify-gui render_previews -- --ignored` writes the pictures
//! into the folder named by the `SOLIDIFY_PREVIEW_DIR` environment variable.

use std::collections::HashMap;
use std::io::Write as _;
use std::path::Path;

use eframe::egui::epaint::{ClippedPrimitive, Primitive};
use eframe::egui::{Color32, ImageData, Pos2, Rect, TextureId, TexturesDelta, Vec2};

/// The textures egui has uploaded so far (mainly the atlas of the glyphs).
#[derive(Default)]
pub struct Textures {
    map: HashMap<TextureId, (usize, usize, Vec<Color32>)>,
}

impl Textures {
    /// Applies the new and changed textures of a frame.
    pub fn update(&mut self, delta: &TexturesDelta) {
        for (id, change) in &delta.set {
            let ImageData::Color(image) = &change.image;
            let [width, height] = image.size;
            match change.pos {
                None => {
                    self.map.insert(*id, (width, height, image.pixels.clone()));
                }
                Some([x0, y0]) => {
                    if let Some((full_width, _, pixels)) = self.map.get_mut(id) {
                        for row in 0..height {
                            let to = (y0 + row) * *full_width + x0;
                            pixels[to..to + width]
                                .copy_from_slice(&image.pixels[row * width..(row + 1) * width]);
                        }
                    }
                }
            }
        }
    }

    /// The colour of the texture at `uv`, bilinearly filtered, premultiplied.
    fn sample(&self, id: TextureId, u: f32, v: f32) -> [f32; 4] {
        let Some((width, height, pixels)) = self.map.get(&id) else {
            return [1.0; 4];
        };
        let x = (u * *width as f32 - 0.5).clamp(0.0, (*width - 1) as f32);
        let y = (v * *height as f32 - 0.5).clamp(0.0, (*height - 1) as f32);
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(*width - 1), (y0 + 1).min(*height - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let at = |px: usize, py: usize| {
            let c = pixels[py * *width + px];
            [c.r(), c.g(), c.b(), c.a()].map(|n| f32::from(n) / 255.0)
        };
        let (a, b, c, d) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
        std::array::from_fn(|i| {
            let top = a[i] + (b[i] - a[i]) * fx;
            let bottom = c[i] + (d[i] - c[i]) * fx;
            top + (bottom - top) * fy
        })
    }
}

/// The image being drawn: premultiplied RGBA, row by row.
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pixels: Vec<[f32; 4]>,
}

/// Where the 3D view would show the model: a disc in `color`.
pub struct ModelMarker {
    pub center: Pos2,
    pub radius: f32,
    pub color: [f32; 3],
}

impl Canvas {
    fn over(&mut self, x: usize, y: usize, src: [f32; 4]) {
        let dst = &mut self.pixels[y * self.width + x];
        let keep = 1.0 - src[3];
        for i in 0..4 {
            dst[i] = src[i] + dst[i] * keep;
        }
    }

    /// The colour of the pixel at (`x`, `y`) as bytes (the background is opaque).
    pub fn pixel(&self, x: usize, y: usize) -> [u8; 3] {
        let [r, g, b, _] =
            self.pixels[y * self.width + x].map(|c| (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
        [r, g, b]
    }

    /// Writes the image as a binary PPM (colours only; the background is opaque).
    pub fn save_ppm(&self, path: &Path) -> std::io::Result<()> {
        let mut out = std::io::BufWriter::new(std::fs::File::create(path)?);
        write!(out, "P6\n{} {}\n255\n", self.width, self.height)?;
        for pixel in &self.pixels {
            let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            out.write_all(&[byte(pixel[0]), byte(pixel[1]), byte(pixel[2])])?;
        }
        Ok(())
    }
}

/// Draws `primitives` (from `Context::tessellate` at `pixels_per_point`) on an
/// opaque `background`.
pub fn render(
    primitives: &[ClippedPrimitive],
    textures: &Textures,
    size: Vec2,
    pixels_per_point: f32,
    background: Color32,
    marker: Option<&ModelMarker>,
) -> Canvas {
    let (width, height) = (
        (size.x * pixels_per_point) as usize,
        (size.y * pixels_per_point) as usize,
    );
    let bg = [background.r(), background.g(), background.b(), 255].map(|n| f32::from(n) / 255.0);
    let mut canvas = Canvas {
        width,
        height,
        pixels: vec![bg; width * height],
    };

    for clipped in primitives {
        let clip = Rect::from_min_max(
            (clipped.clip_rect.min.to_vec2() * pixels_per_point).to_pos2(),
            (clipped.clip_rect.max.to_vec2() * pixels_per_point).to_pos2(),
        );
        match &clipped.primitive {
            Primitive::Mesh(mesh) => {
                for triangle in mesh.indices.chunks_exact(3) {
                    let [a, b, c] = [0, 1, 2].map(|i| &mesh.vertices[triangle[i] as usize]);
                    raster_triangle(
                        &mut canvas,
                        textures,
                        mesh.texture_id,
                        [a, b, c],
                        pixels_per_point,
                        clip,
                    );
                }
            }
            Primitive::Callback(_) => {
                if let Some(marker) = marker {
                    draw_marker(&mut canvas, marker, pixels_per_point, clip);
                }
            }
        }
    }
    canvas
}

fn raster_triangle(
    canvas: &mut Canvas,
    textures: &Textures,
    texture: TextureId,
    vertices: [&eframe::egui::epaint::Vertex; 3],
    ppp: f32,
    clip: Rect,
) {
    let p = vertices.map(|v| (v.pos.x * ppp, v.pos.y * ppp));
    let area = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[2].0 - p[0].0) * (p[1].1 - p[0].1);
    if area.abs() < 1e-6 {
        return;
    }
    let min_x = p
        .iter()
        .map(|q| q.0)
        .fold(f32::MAX, f32::min)
        .max(clip.min.x)
        .max(0.0);
    let max_x = p
        .iter()
        .map(|q| q.0)
        .fold(f32::MIN, f32::max)
        .min(clip.max.x)
        .min(canvas.width as f32);
    let min_y = p
        .iter()
        .map(|q| q.1)
        .fold(f32::MAX, f32::min)
        .max(clip.min.y)
        .max(0.0);
    let max_y = p
        .iter()
        .map(|q| q.1)
        .fold(f32::MIN, f32::max)
        .min(clip.max.y)
        .min(canvas.height as f32);
    let colors = vertices.map(|v| {
        [v.color.r(), v.color.g(), v.color.b(), v.color.a()].map(|n| f32::from(n) / 255.0)
    });

    for y in min_y.floor() as usize..max_y.ceil() as usize {
        for x in min_x.floor() as usize..max_x.ceil() as usize {
            if x >= canvas.width || y >= canvas.height {
                continue;
            }
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            if px < clip.min.x || px > clip.max.x || py < clip.min.y || py > clip.max.y {
                continue;
            }
            let w0 = ((p[1].0 - px) * (p[2].1 - py) - (p[2].0 - px) * (p[1].1 - py)) / area;
            let w1 = ((p[2].0 - px) * (p[0].1 - py) - (p[0].0 - px) * (p[2].1 - py)) / area;
            let w2 = 1.0 - w0 - w1;
            if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                continue;
            }
            let u = w0 * vertices[0].uv.x + w1 * vertices[1].uv.x + w2 * vertices[2].uv.x;
            let v = w0 * vertices[0].uv.y + w1 * vertices[1].uv.y + w2 * vertices[2].uv.y;
            let tex = textures.sample(texture, u, v);
            let src: [f32; 4] = std::array::from_fn(|i| {
                (w0 * colors[0][i] + w1 * colors[1][i] + w2 * colors[2][i]) * tex[i]
            });
            canvas.over(x, y, src);
        }
    }
}

/// A shaded disc standing for the 3D model.
fn draw_marker(canvas: &mut Canvas, marker: &ModelMarker, ppp: f32, clip: Rect) {
    let (cx, cy, r) = (
        marker.center.x * ppp,
        marker.center.y * ppp,
        marker.radius * ppp,
    );
    for y in (cy - r).max(0.0) as usize..((cy + r) as usize).min(canvas.height) {
        for x in (cx - r).max(0.0) as usize..((cx + r) as usize).min(canvas.width) {
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let d = (dx * dx + dy * dy).sqrt() / r;
            if d > 1.0 || !clip.contains(Pos2::new(x as f32, y as f32)) {
                continue;
            }
            // Lit from the top left, darker at the rim.
            let light = 0.45 + 0.55 * (1.0 - d * d).sqrt() * (0.7 - 0.3 * (dx + dy) / r);
            let rgb: [f32; 3] = std::array::from_fn(|i| (marker.color[i] * light).min(1.0));
            canvas.over(x, y, [rgb[0], rgb[1], rgb[2], 1.0]);
        }
    }
}
