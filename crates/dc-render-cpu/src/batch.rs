//! Sprite batching primitives for 0.0.2: shelf-packed atlas, instanced
//! draw list, 9-slice expansion, and tiled blits.
//!
//! Format shared by both backends: a CPU `Framebuffer` draws the list
//! with `render_instances`; the GPU path uploads the same list as
//! instance attributes and draws it in one call per atlas page
//! (one page exists in 0.0.2).

use crate::{blend_over, Framebuffer, Image};

/// Integer rect in atlas/image pixel space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RectU {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl RectU {
    pub fn new(x: u32, y: u32, w: u32, h: u32) -> Self {
        Self { x, y, w, h }
    }
}

/// Integer rect in framebuffer space (may go negative; clipped on draw).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RectI {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl RectI {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
}

/// One batched sprite draw: atlas sub-rect -> destination rect, tinted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpriteInstance {
    pub src: RectU,
    pub dst: RectI,
    pub tint: [u8; 4],
}

impl SpriteInstance {
    pub fn new(src: RectU, dst: RectI) -> Self {
        Self {
            src,
            dst,
            tint: [255, 255, 255, 255],
        }
    }

    pub fn tinted(src: RectU, dst: RectI, tint: [u8; 4]) -> Self {
        Self { src, dst, tint }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DrawStats {
    pub instances: u32,
    /// Atlas pages touched (always 1 in 0.0.2's single-page atlas).
    pub pages: u32,
}

/// Minimal shelf packer: fixed page width, rows grow downward.
/// Deterministic (insertion order), which keeps golden images stable.
pub struct AtlasBuilder {
    page_width: u32,
    cursor_x: u32,
    cursor_y: u32,
    row_height: u32,
    pending: Vec<(Image, RectU)>,
    used_height: u32,
}

impl AtlasBuilder {
    pub fn new(page_width: u32) -> Self {
        Self {
            page_width,
            cursor_x: 0,
            cursor_y: 0,
            row_height: 0,
            pending: Vec::new(),
            used_height: 0,
        }
    }

    /// Place `image` in the atlas and return its rect.
    pub fn add(&mut self, image: Image) -> RectU {
        assert!(
            image.width <= self.page_width,
            "image wider than atlas page"
        );
        if self.cursor_x + image.width > self.page_width {
            self.cursor_x = 0;
            self.cursor_y += self.row_height;
            self.row_height = 0;
        }
        let rect = RectU::new(self.cursor_x, self.cursor_y, image.width, image.height);
        self.pending.push((image.clone(), rect));
        self.cursor_x += image.width;
        self.row_height = self.row_height.max(image.height);
        self.used_height = self.cursor_y + self.row_height;
        rect
    }

    /// Bake the packed page. Transparent where nothing was placed.
    pub fn finish(self) -> Image {
        let mut pixels = vec![0u8; (self.page_width * self.used_height.max(1) * 4) as usize];
        for (image, rect) in &self.pending {
            for row in 0..image.height {
                let src_start = ((row * image.width) * 4) as usize;
                let dst_start =
                    (((rect.y + row) * self.page_width + rect.x) * 4) as usize;
                let len = (image.width * 4) as usize;
                pixels[dst_start..dst_start + len]
                    .copy_from_slice(&image.pixels[src_start..src_start + len]);
            }
        }
        Image::new(self.page_width, self.used_height.max(1), pixels)
    }
}

fn tinted(src: [u8; 4], tint: [u8; 4]) -> [u8; 4] {
    [
        (src[0] as u32 * tint[0] as u32 / 255) as u8,
        (src[1] as u32 * tint[1] as u32 / 255) as u8,
        (src[2] as u32 * tint[2] as u32 / 255) as u8,
        (src[3] as u32 * tint[3] as u32 / 255) as u8,
    ]
}

impl Image {
    fn texel_at(&self, x: u32, y: u32) -> [u8; 4] {
        let i = (((y * self.width) + x) * 4) as usize;
        [
            self.pixels[i],
            self.pixels[i + 1],
            self.pixels[i + 2],
            self.pixels[i + 3],
        ]
    }
}

/// Draw an instanced batch into a framebuffer (nearest neighbour).
/// Instances are drawn in list order; scene builders sort by layer.
pub fn render_instances(
    fb: &mut Framebuffer,
    atlas: &Image,
    instances: &[SpriteInstance],
) -> DrawStats {
    for inst in instances {
        if inst.dst.w <= 0 || inst.dst.h <= 0 || inst.src.w == 0 || inst.src.h == 0 {
            continue;
        }
        for dy in 0..inst.dst.h {
            let sy = inst.src.y + ((dy as u64 * inst.src.h as u64) / inst.dst.h as u64) as u32;
            for dx in 0..inst.dst.w {
                let sx =
                    inst.src.x + ((dx as u64 * inst.src.w as u64) / inst.dst.w as u64) as u32;
                if sx >= atlas.width || sy >= atlas.height {
                    continue;
                }
                let px = tinted(atlas.texel_at(sx, sy), inst.tint);
                fb.put(inst.dst.x + dx, inst.dst.y + dy, px);
            }
        }
        let _ = blend_over; // (blend happens inside `put`)
    }
    DrawStats {
        instances: instances.len() as u32,
        pages: 1,
    }
}

/// Expand a 9-slice into 9 destination/source pairs.
///
/// Corners keep their source size; edges/center stretch. Destination
/// edges are shared integers, so adjacent slices never gap or overlap:
/// the 9 rects exactly tile `dst`.
pub fn nine_slice(
    src: RectU,
    dst: RectI,
    src_border: u32,
    dst_border: i32,
) -> Vec<SpriteInstance> {
    let sx = [
        src.x as i32,
        src.x as i32 + src_border as i32,
        src.x as i32 + src.w as i32 - src_border as i32,
        src.x as i32 + src.w as i32,
    ];
    let sy = [
        src.y as i32,
        src.y as i32 + src_border as i32,
        src.y as i32 + src.h as i32 - src_border as i32,
        src.y as i32 + src.h as i32,
    ];
    let dx = [dst.x, dst.x + dst_border, dst.x + dst.w - dst_border, dst.x + dst.w];
    let dy = [dst.y, dst.y + dst_border, dst.y + dst.h - dst_border, dst.y + dst.h];

    let mut out = Vec::with_capacity(9);
    for row in 0..3 {
        for col in 0..3 {
            let s = RectU::new(
                sx[col] as u32,
                sy[row] as u32,
                (sx[col + 1] - sx[col]) as u32,
                (sy[row + 1] - sy[row]) as u32,
            );
            let d = RectI::new(
                dx[col],
                dy[row],
                dx[col + 1] - dx[col],
                dy[row + 1] - dy[row],
            );
            if s.w > 0 && s.h > 0 && d.w > 0 && d.h > 0 {
                out.push(SpriteInstance::new(s, d));
            }
        }
    }
    out
}

/// Repeat `sprite` to cover `region`, starting the pattern at
/// `(origin_x, origin_y)` so camera movement scrolls it naturally.
pub fn blit_tiled(
    fb: &mut Framebuffer,
    sprite: &Image,
    region: RectI,
    origin_x: i32,
    origin_y: i32,
) {
    if sprite.width == 0 || sprite.height == 0 {
        return;
    }
    let (tw, th) = (sprite.width as i32, sprite.height as i32);
    // First tile column/row intersecting the region (Euclidean modulo).
    let first_x = region.x - (region.x - origin_x).rem_euclid(tw);
    let first_y = region.y - (region.y - origin_y).rem_euclid(th);
    let (mut y, mut row) = (first_y, 0);
    while y < region.y + region.h {
        let mut x = first_x;
        let mut col = 0;
        while x < region.x + region.w {
            // Blit one tile, clipped to the region via framebuffer put().
            for ty in 0..th {
                for tx in 0..tw {
                    let px = x + tx;
                    let py = y + ty;
                    if px < region.x || py < region.y || px >= region.x + region.w || py >= region.y + region.h {
                        continue;
                    }
                    fb.put(px, py, sprite.texel_at(tx as u32, ty as u32));
                }
            }
            x += tw;
            col += 1;
            let _ = col;
        }
        y += th;
        row += 1;
        let _ = row;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Framebuffer;

    fn coverage(fb_w: i32, fb_h: i32, instances: &[SpriteInstance]) -> Vec<u32> {
        let mut grid = vec![0u32; (fb_w * fb_h) as usize];
        for inst in instances {
            for y in inst.dst.y..inst.dst.y + inst.dst.h {
                for x in inst.dst.x..inst.dst.x + inst.dst.w {
                    if x >= 0 && y >= 0 && x < fb_w && y < fb_h {
                        grid[(y * fb_w + x) as usize] += 1;
                    }
                }
            }
        }
        grid
    }

    #[test]
    fn atlas_packs_side_by_side() {
        let mut b = AtlasBuilder::new(16);
        let a = b.add(Image::solid(8, 4, [255, 0, 0, 255]));
        let c = b.add(Image::solid(8, 4, [0, 255, 0, 255]));
        assert_eq!(a, RectU::new(0, 0, 8, 4));
        assert_eq!(c, RectU::new(8, 0, 8, 4));
        let page = b.finish();
        assert_eq!(page.width, 16);
        assert_eq!(page.texel_at(0, 0), [255, 0, 0, 255]);
        assert_eq!(page.texel_at(15, 3), [0, 255, 0, 255]);
    }

    #[test]
    fn atlas_wraps_to_next_row() {
        let mut b = AtlasBuilder::new(16);
        let _ = b.add(Image::solid(10, 4, [255, 0, 0, 255]));
        let second = b.add(Image::solid(10, 6, [0, 255, 0, 255]));
        assert_eq!(second.y, 4);
        assert_eq!(b.finish().height, 10);
    }

    #[test]
    fn nine_slice_tiles_dst_exactly() {
        let src = RectU::new(0, 0, 64, 64);
        let dst = RectI::new(3, 5, 100, 40);
        let parts = nine_slice(src, dst, 16, 10);
        assert_eq!(parts.len(), 9);
        let grid = coverage(120, 60, &parts);
        for y in 0..60i32 {
            for x in 0..120i32 {
                let inside = (5..45).contains(&y) && (3..103).contains(&x);
                let count = grid[(y * 120 + x) as usize];
                assert_eq!(count, u32::from(inside), "coverage at ({x},{y}) = {count}");
            }
        }
    }

    #[test]
    fn instances_render_and_tint() {
        let mut b = AtlasBuilder::new(64);
        let src = b.add(Image::solid(4, 4, [200, 100, 50, 255]));
        let atlas = b.finish();
        let mut fb = Framebuffer::new(8, 8);
        fb.clear([0, 0, 0, 255]);
        let stats = render_instances(
            &mut fb,
            &atlas,
            &[SpriteInstance::tinted(
                src,
                RectI::new(2, 2, 4, 4),
                [255, 0, 255, 255],
            )],
        );
        assert_eq!(stats.instances, 1);
        let i = ((3 * 8 + 3) * 4) as usize;
        assert_eq!(&fb.pixels[i..i + 4], &[200, 0, 50, 255]);
    }

    #[test]
    fn tiled_fills_region_with_pattern() {
        // 2x2 tile: red green / blue white, repeated over 4x4.
        let tile = Image::new(
            2,
            2,
            vec![
                255, 0, 0, 255, 0, 255, 0, 255, //
                0, 0, 255, 255, 255, 255, 255, 255,
            ],
        );
        let mut fb = Framebuffer::new(4, 4);
        fb.clear([9, 9, 9, 255]);
        blit_tiled(&mut fb, &tile, RectI::new(0, 0, 4, 4), 0, 0);
        let at = |x: u32, y: u32| {
            let i = (((y * 4) + x) * 4) as usize;
            [fb.pixels[i], fb.pixels[i + 1], fb.pixels[i + 2]]
        };
        assert_eq!(at(0, 0), [255, 0, 0]);
        assert_eq!(at(1, 0), [0, 255, 0]);
        assert_eq!(at(0, 1), [0, 0, 255]);
        assert_eq!(at(3, 3), [255, 255, 255]);
        assert!(fb.pixels.as_chunks::<4>().0.iter().all(|p| p != &[9, 9, 9, 255]));
    }
}
