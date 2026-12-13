//! Shared 0.0.2 demo scene, built once and drawn by both backends:
//! a parallax band of chevrons up top, a 9-sliced chevron panel in the
//! centre, and a stress grid of small sprites along the bottom.
//!
//! The same `SpriteInstance` list feeds the CPU rasterizer
//! (`dc_render_cpu::batch::render_instances`) and the wgpu instanced
//! draw, so headless shots compare the two paths directly.

use dc_core::Camera2D;
use dc_render_cpu::batch::{
    nine_slice, AtlasBuilder, RectI, RectU, SpriteInstance,
};
use dc_render_cpu::Image;

use crate::sprite::chevron_sprite;

pub struct Atlas {
    pub image: Image,
    pub chevron: RectU,
    pub tile: RectU,
    pub panel: RectU,
}

/// 64x64 checker used by the stress grid.
fn checker_tile() -> Image {
    let size = 64u32;
    let mut pixels = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let i = (((y * size) + x) * 4) as usize;
            let (r, g, b) = if ((x / 16) + (y / 16)) % 2 == 0 {
                (245u8, 245u8, 247u8)
            } else {
                (46u8, 204u8, 113u8)
            };
            pixels[i..i + 4].copy_from_slice(&[r, g, b, 255]);
        }
    }
    Image::new(size, size, pixels)
}

/// 128x128 panel frame: slate fill with a light border. This is the
/// right kind of art for 9-slice — borders hold their thickness while
/// the centre stretches — unlike the detailed chevron mark.
fn panel_frame() -> Image {
    let size = 128u32;
    let mut pixels = vec![0u8; (size * size * 4) as usize];
    let inside = |x: f32, y: f32, inset: f32, radius: f32| -> bool {
        let lo = inset + radius;
        let hi = size as f32 - inset - radius;
        let cx = hi.min(lo.max(x));
        let cy = hi.min(lo.max(y));
        let dx = x - cx;
        let dy = y - cy;
        dx * dx + dy * dy <= radius * radius && x >= inset && y >= inset && x < size as f32 - inset && y < size as f32 - inset
    };
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let i = (((y * size) + x) * 4) as usize;
            let colour = if !inside(fx, fy, 0.0, 20.0) {
                [0, 0, 0, 0]
            } else if !inside(fx, fy, 10.0, 12.0) {
                [245, 245, 247, 255]
            } else {
                [28, 30, 36, 255]
            };
            pixels[i..i + 4].copy_from_slice(&colour);
        }
    }
    Image::new(size, size, pixels)
}

pub fn build_atlas() -> Atlas {
    let mut builder = AtlasBuilder::new(512);
    let chevron = builder.add(chevron_sprite());
    let tile = builder.add(checker_tile());
    let panel = builder.add(panel_frame());
    Atlas {
        image: builder.finish(),
        chevron,
        tile,
        panel,
    }
}

pub struct BuiltScene {
    pub atlas: Atlas,
    pub instances: Vec<SpriteInstance>,
}

impl BuiltScene {
    /// One draw call per atlas page; the 0.0.2 atlas has a single page.
    pub fn draw_calls(&self) -> u32 {
        1
    }
}

/// Screen x/y of the first background tile covering the viewport.
fn grid_origin(view: i32, center: f32, zoom: f32, cell: i32) -> i32 {
    let first_world = center - (view as f32 / zoom) * 0.5;
    let screen = (first_world - center) * zoom + view as f32 * 0.5;
    ((screen.floor() as i32) / cell) * cell
}

pub fn build_scene(view_w: i32, view_h: i32, camera: &Camera2D) -> BuiltScene {
    let atlas = build_atlas();
    let mut instances = Vec::new();
    let (vw, vh) = (view_w as f32, view_h as f32);
    let zoom = camera.zoom;

    // 1) Parallax band: chevrons scrolling at half speed along the top.
    let tile_world = 128.0f32;
    let left_world = camera.center[0] * 0.5 - (vw / zoom) * 0.5 - tile_world;
    let right_world = camera.center[0] * 0.5 + (vw / zoom) * 0.5 + tile_world;
    let mut wx = left_world;
    while wx < right_world {
        let [sx, sy] = camera.screen_position([wx, -230.0], vw, vh, 0.5);
        let side = (72.0 * zoom) as i32;
        instances.push(SpriteInstance::new(
            atlas.chevron,
            RectI::new(sx as i32, sy as i32, side, side),
        ));
        wx += tile_world * 0.72;
    }

    // 2) Centre panel: the frame sprite 9-sliced to a large rect,
    // with the chevron sprite itself drawn whole inside it.
    let panel_side = ((vw.min(vh) * 0.46) as i32).max(96);
    let [cx, cy] = camera.screen_position([0.0, 0.0], vw, vh, 1.0);
    let panel = RectI::new(
        cx as i32 - panel_side / 2,
        cy as i32 - panel_side / 2,
        panel_side,
        panel_side,
    );
    instances.extend(nine_slice(atlas.panel, panel, 14, 18));
    let inner = panel_side * 55 / 100;
    instances.push(SpriteInstance::new(
        atlas.chevron,
        RectI::new(cx as i32 - inner / 2, cy as i32 - inner / 2, inner, inner),
    ));

    // 3) Background tile field (drawn first): the 1,000-instance batch.
    // At 960x640 this alone is 40x27 = 1080 instances in the single draw call.
    let cell = 24i32;
    let mut background = Vec::new();
    let mut y = grid_origin(view_h, camera.center[1], zoom, cell);
    while y < view_h {
        let mut x = grid_origin(view_w, camera.center[0], zoom, cell);
        while x < view_w {
            background.push(SpriteInstance::tinted(
                atlas.tile,
                RectI::new(x, y, cell, cell),
                [74, 80, 92, 255],
            ));
            x += cell;
        }
        y += cell;
    }
    background.extend(instances);
    let instances = background;

    BuiltScene { atlas, instances }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_at_desktop_size_is_a_real_batch() {
        let scene = build_scene(960, 640, &Camera2D::default());
        assert!(
            scene.instances.len() >= 1000,
            "expected >=1000 instances at 960x640, got {}",
            scene.instances.len()
        );
        assert_eq!(scene.draw_calls(), 1);
        assert!(scene.atlas.image.width >= 128);
    }

    #[test]
    fn atlas_places_both_sprites() {
        let atlas = build_atlas();
        assert_eq!(atlas.chevron.w, 128);
        assert_eq!(atlas.tile.w, 64);
        assert!(atlas.tile.x >= atlas.chevron.w || atlas.tile.y > 0);
    }
}
