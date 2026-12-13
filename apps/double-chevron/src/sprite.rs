//! Procedural first sprite: the Double Chevron mark on a black rounded tile.
//!
//! Generated in code so 0.0.1 needs no asset files. The drawing is a
//! distance-to-segment stroke test, which is also the shape the CPU
//! rasterizer's vector path will reuse later.

use dc_render_cpu::Image;

pub const SPRITE_SIZE: u32 = 128;

const BLACK: [u8; 4] = [11, 11, 12, 255];
const WHITE: [u8; 4] = [245, 245, 247, 255];
const TRANSPARENT: [u8; 4] = [0, 0, 0, 0];

fn dist_to_segment(px: f32, py: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (ax, ay) = a;
    let (bx, by) = b;
    let dx = bx - ax;
    let dy = by - ay;
    let len2 = dx * dx + dy * dy;
    let t = if len2 <= f32::EPSILON {
        0.0
    } else {
        (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0)
    };
    let cx = ax + t * dx;
    let cy = ay + t * dy;
    ((px - cx) * (px - cx) + (py - cy) * (py - cy)).sqrt()
}

fn inside_rounded_rect(x: f32, y: f32, size: f32, radius: f32) -> bool {
    // Distance outside the shrunk rect decides the corner rounding.
    let cx = (size - radius).min(radius.max(x));
    let cy = (size - radius).min(radius.max(y));
    let dx = x - cx;
    let dy = y - cy;
    dx * dx + dy * dy <= radius * radius
}

pub fn chevron_sprite() -> Image {
    let size = SPRITE_SIZE as f32;
    // Left chevron points right `>`; right chevron points left `<`.
    // Their tips leave the negative-space diamond gap from the logo.
    let left = [((28.0, 32.0), (54.0, 64.0)), ((54.0, 64.0), (28.0, 96.0))];
    let right = [((100.0, 32.0), (74.0, 64.0)), ((74.0, 64.0), (100.0, 96.0))];
    let half_stroke = 7.0;

    let mut pixels = vec![0u8; (SPRITE_SIZE * SPRITE_SIZE * 4) as usize];
    for y in 0..SPRITE_SIZE {
        for x in 0..SPRITE_SIZE {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let i = (((y * SPRITE_SIZE) + x) * 4) as usize;
            if !inside_rounded_rect(fx, fy, size, 22.0) {
                pixels[i..i + 4].copy_from_slice(&TRANSPARENT);
                continue;
            }
            let on_left = left
                .iter()
                .any(|&(a, b)| dist_to_segment(fx, fy, a, b) <= half_stroke);
            let on_right = right
                .iter()
                .any(|&(a, b)| dist_to_segment(fx, fy, a, b) <= half_stroke);
            let colour = if on_left || on_right { WHITE } else { BLACK };
            pixels[i..i + 4].copy_from_slice(&colour);
        }
    }
    Image::new(SPRITE_SIZE, SPRITE_SIZE, pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_transparent_centre_gap_dark() {
        let img = chevron_sprite();
        let at = |x: u32, y: u32| {
            let i = (((y * SPRITE_SIZE) + x) * 4) as usize;
            [
                img.pixels[i],
                img.pixels[i + 1],
                img.pixels[i + 2],
                img.pixels[i + 3],
            ]
        };
        assert_eq!(at(0, 0), [0, 0, 0, 0], "rounded corner is transparent");
        assert_eq!(at(64, 64), BLACK, "diamond gap stays dark");
        // Points on the left chevron arms should be light.
        let light = [at(40, 44), at(40, 84), at(88, 44), at(88, 84)]
            .iter()
            .filter(|p| p[0] > 200)
            .count();
        assert!(light >= 3, "expected chevron arms lit, got {light}/4");
    }
}
