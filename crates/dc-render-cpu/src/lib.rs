//! CPU software 2D rasterizer — the fallback backend (plan §4.7).
//!
//! Renders into an owned RGBA8 framebuffer with straight (non-premultiplied)
//! alpha in memory and produces premultiplied output on write, which is what
//! both `softbuffer` presenters and the PPM headless writer expect.
//!
//! 0.0.1 scope: solid clear, one scaled sprite blit with nearest-neighbour
//! sampling and source-over alpha blending, clipped to the framebuffer.
//! Tile binning, dirty rectangles and SIMD land in later 0.0.x versions.

pub mod batch;

/// An unpremultiplied RGBA sprite / image.
#[derive(Debug, Clone)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// Row-major RGBA8, tightly packed (`width * height * 4` bytes).
    pub pixels: Vec<u8>,
}

impl Image {
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Self {
        assert_eq!(
            pixels.len(),
            (width * height * 4) as usize,
            "pixel buffer size does not match {width}x{height} RGBA"
        );
        Self {
            width,
            height,
            pixels,
        }
    }

    pub fn solid(width: u32, height: u32, rgba: [u8; 4]) -> Self {
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        for px in pixels.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&rgba);
        }
        Self {
            width,
            height,
            pixels,
        }
    }

    fn texel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) * 4) as usize;
        [
            self.pixels[i],
            self.pixels[i + 1],
            self.pixels[i + 2],
            self.pixels[i + 3],
        ]
    }
}

/// A software-rendered frame. `pixels` is RGBA8, row-major.
#[derive(Debug, Clone)]
pub struct Framebuffer {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Framebuffer {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; (width * height * 4) as usize],
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width != self.width || height != self.height {
            self.width = width;
            self.height = height;
            self.pixels.clear();
            self.pixels.resize((width * height * 4) as usize, 0);
        }
    }

    pub fn clear(&mut self, rgba: [u8; 4]) {
        for px in self.pixels.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&rgba);
        }
    }

    fn put(&mut self, x: i32, y: i32, src: [u8; 4]) {
        if x < 0 || y < 0 || x as u32 >= self.width || y as u32 >= self.height {
            return;
        }
        let i = ((y as u32 * self.width + x as u32) * 4) as usize;
        let dst = [
            self.pixels[i],
            self.pixels[i + 1],
            self.pixels[i + 2],
            self.pixels[i + 3],
        ];
        let out = blend_over(dst, src);
        self.pixels[i..i + 4].copy_from_slice(&out);
    }

    /// Blit `sprite` scaled (nearest neighbour) into the destination rect
    /// `(dst_x, dst_y, dst_w, dst_h)`, source-over. Negative/overflowing
    /// rects are clipped per pixel, so callers never need to pre-clip.
    pub fn blit_scaled(&mut self, sprite: &Image, dst_x: i32, dst_y: i32, dst_w: u32, dst_h: u32) {
        if dst_w == 0 || dst_h == 0 || sprite.width == 0 || sprite.height == 0 {
            return;
        }
        for dy in 0..dst_h as i32 {
            let sy = ((dy as u64 * sprite.height as u64) / dst_h as u64) as u32;
            for dx in 0..dst_w as i32 {
                let sx = ((dx as u64 * sprite.width as u64) / dst_w as u64) as u32;
                self.put(dst_x + dx, dst_y + dy, sprite.texel(sx, sy));
            }
        }
    }

    /// View the frame as packed `0x00RRGGBB` words for `softbuffer`.
    pub fn as_softbuffer(&self) -> Vec<u32> {
        self.pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| {
                ((p[0] as u32) << 16) | ((p[1] as u32) << 8) | (p[2] as u32)
            })
            .collect()
    }

    /// Write the frame as a binary PPM (P6). Deliberately dependency-free;
    /// used by the headless golden-image path (`--cpu-shot`).
    pub fn write_ppm(&self, path: &std::path::Path) -> std::io::Result<()> {
        use std::io::Write;
        let mut file = std::fs::File::create(path)?;
        file.write_all(format!("P6\n{} {}\n255\n", self.width, self.height).as_bytes())?;
        for px in self.pixels.as_chunks::<4>().0 {
            file.write_all(&px[..3])?;
        }
        Ok(())
    }
}

/// Standard source-over alpha compositing for straight-alpha pixels.
pub fn blend_over(dst: [u8; 4], src: [u8; 4]) -> [u8; 4] {
    let sa = src[3] as f32 / 255.0;
    let da = dst[3] as f32 / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 0.0 {
        return [0, 0, 0, 0];
    }
    let mut out = [0u8; 4];
    for c in 0..3 {
        let v = (src[c] as f32 * sa + dst[c] as f32 * da * (1.0 - sa)) / out_a;
        out[c] = v.round().clamp(0.0, 255.0) as u8;
    }
    out[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(fb: &Framebuffer, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * fb.width + x) * 4) as usize;
        [
            fb.pixels[i],
            fb.pixels[i + 1],
            fb.pixels[i + 2],
            fb.pixels[i + 3],
        ]
    }

    #[test]
    fn opaque_blit_lands_exactly() {
        let sprite = Image::solid(2, 2, [255, 0, 0, 255]);
        let mut fb = Framebuffer::new(4, 4);
        fb.clear([0, 0, 0, 255]);
        fb.blit_scaled(&sprite, 1, 1, 2, 2);
        assert_eq!(px(&fb, 1, 1), [255, 0, 0, 255]);
        assert_eq!(px(&fb, 2, 2), [255, 0, 0, 255]);
        assert_eq!(px(&fb, 0, 0), [0, 0, 0, 255]);
    }

    #[test]
    fn scaling_uses_nearest_neighbour() {
        // 2x1 sprite [red, green] stretched to 4x1 => RRGG.
        let sprite = Image::new(2, 1, vec![255, 0, 0, 255, 0, 255, 0, 255]);
        let mut fb = Framebuffer::new(4, 1);
        fb.clear([0, 0, 0, 255]);
        fb.blit_scaled(&sprite, 0, 0, 4, 1);
        assert_eq!(px(&fb, 0, 0), [255, 0, 0, 255]);
        assert_eq!(px(&fb, 3, 0), [0, 255, 0, 255]);
    }

    #[test]
    fn half_alpha_blends_over() {
        let sprite = Image::solid(1, 1, [255, 255, 255, 128]);
        let mut fb = Framebuffer::new(1, 1);
        fb.clear([0, 0, 0, 255]);
        fb.blit_scaled(&sprite, 0, 0, 1, 1);
        let out = px(&fb, 0, 0);
        assert!(out[0] > 120 && out[0] < 135, "blended grey = {:?}", out);
        assert_eq!(out[3], 255);
    }

    #[test]
    fn blit_clips_at_edges() {
        let sprite = Image::solid(4, 4, [0, 255, 0, 255]);
        let mut fb = Framebuffer::new(2, 2);
        fb.clear([0, 0, 0, 255]);
        fb.blit_scaled(&sprite, -2, -2, 4, 4); // must not panic
        assert_eq!(px(&fb, 0, 0), [0, 255, 0, 255]);
        fb.blit_scaled(&sprite, 1, 1, 4, 4);
        assert_eq!(px(&fb, 1, 1), [0, 255, 0, 255]);
    }

    #[test]
    fn blend_over_edges() {
        assert_eq!(blend_over([1, 2, 3, 4], [9, 9, 9, 0]), [1, 2, 3, 4]);
        assert_eq!(blend_over([0, 0, 0, 0], [0, 0, 0, 0]), [0, 0, 0, 0]);
        assert_eq!(
            blend_over([0, 0, 0, 255], [255, 255, 255, 255]),
            [255, 255, 255, 255]
        );
    }
}
