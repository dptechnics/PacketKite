//! Direct, uncached egui rasterizer adapted for PacketKite. See ../README.md.
extern crate alloc;
use crate::{
    color::{AvailableImpl, swizzle_rgba_bgra},
    egui_texture::EguiTexture,
    render::{draw_egui_mesh, egui_orient2df},
};
use core::ops::Range;
use egui::{Color32, Vec2};
use std::collections::HashMap;
// Preserve the upstream SIMD implementations intact, including cache-only blits.
#[allow(dead_code)]
mod color;
mod egui_texture;
mod math;
mod raster;
mod render;

/// Used to define the color swizzle order. Some backends require Rgba and others require Bgra. The renderer swizzles
/// textures as they are loaded so they can later be rasterized directly onto the frame buffer.
#[derive(Copy, Clone, Default)]
pub enum ColorFieldOrder {
    #[default]
    Rgba,
    Bgra,
}

/// Owns the renderer texture mirror, never a second framebuffer.
pub struct EguiSoftwareRender {
    textures: HashMap<egui::TextureId, EguiTexture>,
    output_field_order: ColorFieldOrder,
    simd_impl: AvailableImpl,
}
impl EguiSoftwareRender {
    pub fn new(output_field_order: ColorFieldOrder) -> Self {
        Self {
            textures: Default::default(),
            output_field_order,
            simd_impl: Default::default(),
        }
    }
    /// Consumes the tessellated mesh coordinates and colors in place.
    pub fn render(
        &mut self,
        direct_draw_buffer: &mut BufferMutRef,
        paint_jobs: &mut [egui::ClippedPrimitive],
        textures_delta: &egui::TexturesDelta,
        pixels_per_point: f32,
    ) {
        self.set_textures(textures_delta);
        for egui::ClippedPrimitive {
            clip_rect,
            primitive,
        } in paint_jobs.iter_mut()
        {
            let input_mesh = match primitive {
                egui::epaint::Primitive::Clear(_) => continue,
                egui::epaint::Primitive::Mesh(input_mesh) => input_mesh,
                egui::epaint::Primitive::Callback(_) => {
                    #[cfg(feature = "log")]
                    log::error!("egui::epaint::Primitive::Callback(PaintCallback) not supported");
                    continue;
                }
            };

            if input_mesh.vertices.is_empty() || input_mesh.indices.is_empty() {
                continue;
            }

            let clip_rect = egui::Rect {
                min: clip_rect.min * pixels_per_point,
                max: clip_rect.max * pixels_per_point,
            };

            let mut mesh_min = egui::Vec2::splat(f32::MAX);
            let mut mesh_max = egui::Vec2::splat(-f32::MAX);

            let px_mesh = input_mesh;

            for v in px_mesh.vertices.iter_mut() {
                v.pos *= pixels_per_point;

                match self.output_field_order {
                    ColorFieldOrder::Rgba => (), // egui uses rgba
                    ColorFieldOrder::Bgra => {
                        let d = swizzle_rgba_bgra(v.color.to_array());
                        v.color = Color32::from_rgba_premultiplied(d[0], d[1], d[2], d[3]);
                    }
                }

                mesh_min = mesh_min.min(v.pos.to_vec2());
                mesh_max = mesh_max.max(v.pos.to_vec2());
            }

            // Make all the tris face forward (ccw) to simplify rasterization.
            // TODO perf: could store the area so it's not recomputed later.
            for i in (0..px_mesh.indices.len()).step_by(3) {
                let i0 = px_mesh.indices[i] as usize;
                let i1 = px_mesh.indices[i + 1] as usize;
                let i2 = px_mesh.indices[i + 2] as usize;
                let v0 = px_mesh.vertices[i0];
                let v1 = px_mesh.vertices[i1];
                let v2 = px_mesh.vertices[i2];
                let area = egui_orient2df(&v0.pos, &v1.pos, &v2.pos);
                if area < 0.0 {
                    px_mesh.indices.swap(i + 1, i + 2);
                }
            }
            let mesh_size = mesh_max - mesh_min;
            let render_in_low_precision = mesh_size.x > 4096.0 || mesh_size.y > 4096.0;
            if render_in_low_precision {
                draw_egui_mesh::<2>(
                    self.simd_impl,
                    &self.textures,
                    direct_draw_buffer,
                    &clip_rect,
                    px_mesh,
                    Vec2::ZERO,
                    true,
                    true,
                    #[cfg(all(feature = "raster_stats", not(feature = "rayon")))]
                    &mut self.stats,
                );
            } else {
                draw_egui_mesh::<8>(
                    self.simd_impl,
                    &self.textures,
                    direct_draw_buffer,
                    &clip_rect,
                    px_mesh,
                    Vec2::ZERO,
                    true,
                    true,
                    #[cfg(all(feature = "raster_stats", not(feature = "rayon")))]
                    &mut self.stats,
                );
            }
        }

        self.free_textures(textures_delta);
    }
    fn set_textures(&mut self, textures_delta: &egui::TexturesDelta) {
        #[cfg(feature = "raster_stats")]
        let start = std::time::Instant::now();
        for (id, delta) in textures_delta
            .set
            .iter()
            .flat_map(|(id, ds)| ds.iter().map(move |d| (id, d)))
        {
            if delta.options.magnification != delta.options.minification {
                // Would need helper lanes to impl?
                #[cfg(feature = "log")]
                log::warn!(
                    "TextureOptions magnification and minification not matching is unsupported."
                );
            }
            let pixels = match &delta.image {
                egui::ImageData::Color(image) => {
                    assert_eq!(image.width() * image.height(), image.pixels().len());
                    image.pixels()
                }
            };
            let size = delta.image.resolution();
            if let Some(pos) = delta.pos {
                if let Some(texture) = self.textures.get_mut(id) {
                    for y in 0..size[1] {
                        for x in 0..size[0] {
                            let src_pos = x + y * size[0];
                            let dest_pos = (x + pos[0]) + (y + pos[1]) * texture.width;
                            texture.data[dest_pos] = match self.output_field_order {
                                ColorFieldOrder::Rgba => pixels[src_pos].to_array(),
                                ColorFieldOrder::Bgra => {
                                    swizzle_rgba_bgra(pixels[src_pos].to_array())
                                }
                            };
                        }
                    }
                }
            } else {
                let new_texture =
                    EguiTexture::new(self.output_field_order, delta.options, size, pixels);

                self.textures.insert(*id, new_texture);
            }
        }
        #[cfg(feature = "raster_stats")]
        {
            self.stats.set_textures = start.elapsed().as_secs_f32();
        }
    }

    fn free_textures(&mut self, textures_delta: &egui::TexturesDelta) {
        for free in &textures_delta.free {
            self.textures.remove(free);
        }
    }
}

/// A mutable reference to a slice of image buffer data and corresponding image extents.
#[derive(Debug)]
pub struct BufferMutRef<'a> {
    pub data: &'a mut [[u8; 4]],
    pub width: usize,
    pub height: usize,
    pub width_extent: usize,
    pub height_extent: usize,
}

impl<'a> BufferMutRef<'a> {
    pub fn new(data: &'a mut [[u8; 4]], width: usize, height: usize) -> Self {
        assert!(width > 0);
        assert!(height > 0);
        BufferMutRef {
            data,
            width,
            height,
            width_extent: width - 1,
            height_extent: height - 1,
        }
    }

    #[inline(always)]
    pub fn get_range(&self, start: usize, end: usize, y: usize) -> Range<usize> {
        let row_start = y * self.width;
        let start = row_start + start;
        let end = row_start + end;
        start..end
    }

    #[inline(always)]
    pub fn get_mut_span(&mut self, start: usize, end: usize, y: usize) -> &mut [[u8; 4]] {
        let range = self.get_range(start, end, y);
        &mut self.data[range]
    }

    #[inline(always)]
    pub fn get_mut_clamped(&mut self, x: usize, y: usize) -> &mut [u8; 4] {
        let x = x.min(self.width_extent);
        let y = y.min(self.height_extent);
        &mut self.data[x + y * self.width]
    }

    #[inline(always)]
    pub fn get_mut(&mut self, x: usize, y: usize) -> &mut [u8; 4] {
        &mut self.data[x + y * self.width]
    }
}

/// A reference to a slice of image buffer data and corresponding image extents.
#[derive(Debug)]
pub struct BufferRef<'a> {
    pub data: &'a [[u8; 4]],
    pub width: usize,
    pub height: usize,
    pub width_extent: usize,
    pub height_extent: usize,
}

impl<'a> BufferRef<'a> {
    #[inline(always)]
    pub fn get_ref_clamped(&self, x: usize, y: usize) -> &[u8; 4] {
        let x = x.min(self.width_extent);
        let y = y.min(self.height_extent);
        &self.data[x + y * self.width]
    }

    #[inline(always)]
    pub fn get_ref(&self, x: usize, y: usize) -> &[u8; 4] {
        &self.data[x + y * self.width]
    }
}
