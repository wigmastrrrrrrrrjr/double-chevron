//! Shared scene + main-menu UI, built once and drawn by both backends.
//!
//! Screens: `Menu` (logo panel, title, Play/Settings/Quit), `Playing`
//! (the 0.0.2 demo scene with a Back button), and `Settings`
//! (display / fps-cap buttons). The same `SpriteInstance` list feeds
//! the CPU rasterizer and the wgpu instanced draw, so headless shots
//! compare the two paths directly. Layout lives here (not in the app
//! shell) so hit-testing and drawing can never disagree.

use std::collections::BTreeMap;

use dc_core::Camera2D;
use dc_render_cpu::batch::{nine_slice, AtlasBuilder, RectI, RectU, SpriteInstance};
use dc_render_cpu::Image;

use crate::sprite::chevron_sprite;
use crate::text;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Screen {
    #[default]
    Menu,
    Playing,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonId {
    Play,
    Settings,
    Quit,
    Back,
    ToggleDisplay,
    CycleFps,
}

#[derive(Debug, Clone)]
pub struct UiState {
    pub screen: Screen,
    pub hover: Option<ButtonId>,
    pub pressed: Option<ButtonId>,
    pub fullscreen: bool,
    pub fps_label: String,
    pub renderer_label: &'static str,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            screen: Screen::Menu,
            hover: None,
            pressed: None,
            fullscreen: true,
            fps_label: "REFRESH".to_string(),
            renderer_label: "AUTO",
        }
    }
}

pub struct Atlas {
    pub image: Image,
    pub chevron: RectU,
    pub tile: RectU,
    pub panel: RectU,
    pub glyphs: BTreeMap<char, RectU>,
}

/// 64x64 checker used by the background tile field.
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
        dx * dx + dy * dy <= radius * radius
            && x >= inset
            && y >= inset
            && x < size as f32 - inset
            && y < size as f32 - inset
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
    let mut glyphs = BTreeMap::new();
    for c in text::UI_CHARS.chars().chain("BCDGHKLMNPRSTUVWXY026346789%".chars()) {
        if c == ' ' {
            continue;
        }
        glyphs.entry(c).or_insert_with(|| {
            builder.add(text::glyph_image(c).expect("glyph exists for UI char"))
        });
    }
    Atlas {
        image: builder.finish(),
        chevron,
        tile,
        panel,
        glyphs,
    }
}

fn settings_panel(view_w: i32, view_h: i32) -> RectI {
    let pw = (view_w * 64 / 100).clamp(320, 600).min(view_w - 32);
    let ph = (view_h * 62 / 100).clamp(360, 440).min(view_h - 32);
    RectI::new((view_w - pw) / 2, (view_h - ph) / 2, pw, ph)
}

/// The rect a button occupies on a given screen (hit-test = draw-test).
pub fn button_rect(id: ButtonId, screen: Screen, view_w: i32, view_h: i32) -> Option<RectI> {
    match (screen, id) {
        (Screen::Menu, ButtonId::Play | ButtonId::Settings | ButtonId::Quit) => {
            let bw = (view_w * 32 / 100).clamp(200, 320);
            let index = match id {
                ButtonId::Play => 0,
                ButtonId::Settings => 1,
                _ => 2,
            };
            Some(RectI::new(
                (view_w - bw) / 2,
                view_h * 55 / 100 + index * 66,
                bw,
                52,
            ))
        }
        (Screen::Playing, ButtonId::Back) => Some(RectI::new(16, 16, 132, 42)),
        (Screen::Settings, ButtonId::ToggleDisplay | ButtonId::CycleFps) => {
            let panel = settings_panel(view_w, view_h);
            let row = if id == ButtonId::ToggleDisplay { 0 } else { 1 };
            // Width adapts to narrow panels so row labels never collide.
            let bw = (panel.w * 52 / 100).min(232);
            Some(RectI::new(
                panel.x + panel.w - 28 - bw,
                panel.y + 92 + row * 62,
                bw,
                44,
            ))
        }
        (Screen::Settings, ButtonId::Back) => {
            let panel = settings_panel(view_w, view_h);
            Some(RectI::new(
                panel.x + (panel.w - 210) / 2,
                panel.y + panel.h - 70,
                210,
                44,
            ))
        }
        _ => None,
    }
}

pub fn hit_test(screen: Screen, view_w: i32, view_h: i32, x: i32, y: i32) -> Option<ButtonId> {
    const BUTTONS: [ButtonId; 6] = [
        ButtonId::Play,
        ButtonId::Settings,
        ButtonId::Quit,
        ButtonId::Back,
        ButtonId::ToggleDisplay,
        ButtonId::CycleFps,
    ];
    BUTTONS.into_iter().find(|&id| {
        button_rect(id, screen, view_w, view_h).is_some_and(|r| {
            x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
        })
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Align {
    Left,
    Center,
    Right,
}

fn text_instances(
    atlas: &Atlas,
    text_str: &str,
    anchor_x: i32,
    y: i32,
    scale: i32,
    tint: [u8; 4],
    align: Align,
) -> Vec<SpriteInstance> {
    let width = text::text_width(text_str, scale);
    let mut x = match align {
        Align::Left => anchor_x,
        Align::Center => anchor_x - width / 2,
        Align::Right => anchor_x - width,
    };
    let mut out = Vec::new();
    for c in text_str.chars() {
        if c != ' ' {
            if let Some(&src) = atlas.glyphs.get(&c) {
                out.push(SpriteInstance::tinted(
                    src,
                    RectI::new(x, y, (text::GLYPH_W as i32) * scale, (text::GLYPH_H as i32) * scale),
                    tint,
                ));
            }
        }
        x += text::ADVANCE * scale;
    }
    out
}

const WHITE: [u8; 4] = [245, 245, 247, 255];
const DIM: [u8; 4] = [170, 180, 195, 255];
const ACCENT: [u8; 4] = [198, 255, 61, 255];

fn add_button(
    instances: &mut Vec<SpriteInstance>,
    atlas: &Atlas,
    id: ButtonId,
    rect: RectI,
    label: &str,
    ui: &UiState,
) {
    let (panel_tint, text_tint) = if ui.pressed == Some(id) {
        ([120, 255, 170, 255], [16, 20, 18, 255])
    } else if ui.hover == Some(id) {
        (WHITE, [16, 18, 22, 255])
    } else {
        ([165, 175, 190, 255], WHITE)
    };
    for mut part in nine_slice(atlas.panel, rect, 14, 9) {
        part.tint = panel_tint;
        instances.push(part);
    }
    let scale = 2;
    let text_y = rect.y + (rect.h - (text::GLYPH_H as i32) * scale) / 2;
    instances.extend(text_instances(
        atlas,
        label,
        rect.x + rect.w / 2,
        text_y,
        scale,
        text_tint,
        Align::Center,
    ));
}

pub struct BuiltScene {
    pub atlas: Atlas,
    pub instances: Vec<SpriteInstance>,
}

impl BuiltScene {
    /// One draw call per atlas page; 0.0.x uses a single page.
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

pub fn build_scene(view_w: i32, view_h: i32, camera: &Camera2D, ui: &UiState) -> BuiltScene {
    let atlas = build_atlas();
    let (vw, vh) = (view_w as f32, view_h as f32);
    let zoom = camera.zoom;

    // Background tile field (drawn first): 40x27 = 1080 instances at
    // 960x640 in the single draw call.
    let bg_tint = match ui.screen {
        Screen::Playing => [74, 80, 92, 255],
        _ => [40, 46, 56, 255],
    };
    let mut instances = Vec::new();
    let cell = 24i32;
    let mut y = grid_origin(view_h, camera.center[1], zoom, cell);
    while y < view_h {
        let mut x = grid_origin(view_w, camera.center[0], zoom, cell);
        while x < view_w {
            instances.push(SpriteInstance::tinted(
                atlas.tile,
                RectI::new(x, y, cell, cell),
                bg_tint,
            ));
            x += cell;
        }
        y += cell;
    }

    match ui.screen {
        Screen::Playing => {
            // Parallax chevron band along the top.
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

            // Centre 9-sliced panel with the mark inside.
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

            instances.extend(text_instances(
                &atlas,
                "DEMO SCENE",
                view_w / 2,
                18,
                3,
                WHITE,
                Align::Center,
            ));
            if let Some(rect) = button_rect(ButtonId::Back, ui.screen, view_w, view_h) {
                add_button(&mut instances, &atlas, ButtonId::Back, rect, "BACK", ui);
            }
        }
        Screen::Menu => {
            // Logo panel with the mark, then title, then buttons.
            let pw = (view_w * 36 / 100).clamp(180, 380).min(view_w - 32);
            let ph = pw * 42 / 100;
            let panel = RectI::new((view_w - pw) / 2, view_h * 7 / 100, pw, ph);
            instances.extend(nine_slice(atlas.panel, panel, 14, 12));
            let inner = ph * 80 / 100;
            instances.push(SpriteInstance::new(
                atlas.chevron,
                RectI::new(
                    panel.x + (pw - inner) / 2,
                    panel.y + (ph - inner) / 2,
                    inner,
                    inner,
                ),
            ));

            let title_scale = (view_w / 220).clamp(3, 5);
            let title_y = panel.y + panel.h + 20;
            instances.extend(text_instances(
                &atlas,
                "DOUBLE CHEVRON",
                view_w / 2,
                title_y,
                title_scale,
                WHITE,
                Align::Center,
            ));
            instances.extend(text_instances(
                &atlas,
                "0.0.2  SPRITE CORE",
                view_w / 2,
                title_y + (text::GLYPH_H as i32) * title_scale + 12,
                2,
                ACCENT,
                Align::Center,
            ));

            for (id, label) in [
                (ButtonId::Play, "PLAY"),
                (ButtonId::Settings, "SETTINGS"),
                (ButtonId::Quit, "QUIT"),
            ] {
                if let Some(rect) = button_rect(id, ui.screen, view_w, view_h) {
                    add_button(&mut instances, &atlas, id, rect, label, ui);
                }
            }
        }
        Screen::Settings => {
            let panel = settings_panel(view_w, view_h);
            instances.extend(nine_slice(atlas.panel, panel, 14, 12));
            instances.extend(text_instances(
                &atlas,
                "SETTINGS",
                panel.x + panel.w / 2,
                panel.y + 26,
                4,
                WHITE,
                Align::Center,
            ));

            let labels_y = [panel.y + 104, panel.y + 166, panel.y + 228];
            for (i, label) in ["DISPLAY", "FPS CAP", "RENDERER"].iter().enumerate() {
                instances.extend(text_instances(
                    &atlas,
                    label,
                    panel.x + 28,
                    labels_y[i] + 11,
                    2,
                    DIM,
                    Align::Left,
                ));
            }
            instances.extend(text_instances(
                &atlas,
                ui.renderer_label,
                panel.x + panel.w - 28,
                labels_y[2] + 11,
                2,
                WHITE,
                Align::Right,
            ));

            if let Some(rect) = button_rect(ButtonId::ToggleDisplay, ui.screen, view_w, view_h) {
                add_button(
                    &mut instances,
                    &atlas,
                    ButtonId::ToggleDisplay,
                    rect,
                    if ui.fullscreen { "FULLSCREEN" } else { "WINDOWED" },
                    ui,
                );
            }
            if let Some(rect) = button_rect(ButtonId::CycleFps, ui.screen, view_w, view_h) {
                add_button(
                    &mut instances,
                    &atlas,
                    ButtonId::CycleFps,
                    rect,
                    &ui.fps_label,
                    ui,
                );
            }
            if let Some(rect) = button_rect(ButtonId::Back, ui.screen, view_w, view_h) {
                add_button(&mut instances, &atlas, ButtonId::Back, rect, "BACK", ui);
            }
        }
    }

    BuiltScene { atlas, instances }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_at_desktop_size_is_a_real_batch() {
        for screen in [Screen::Menu, Screen::Playing, Screen::Settings] {
            let scene = build_scene(
                960,
                640,
                &Camera2D::default(),
                &UiState {
                    screen,
                    ..UiState::default()
                },
            );
            assert!(
                scene.instances.len() >= 1000,
                "{screen:?}: expected >=1000 instances, got {}",
                scene.instances.len()
            );
            assert_eq!(scene.draw_calls(), 1);
        }
    }

    #[test]
    fn atlas_places_sprites_and_glyphs() {
        let atlas = build_atlas();
        assert_eq!(atlas.chevron.w, 128);
        assert_eq!(atlas.tile.w, 64);
        for c in "DOUBLECHEVRNP AYSETINGUQBWFL%0.:-".chars() {
            if c != ' ' {
                assert!(atlas.glyphs.contains_key(&c), "atlas missing glyph {c:?}");
            }
        }
    }

    #[test]
    fn hit_test_finds_menu_buttons() {
        let play = button_rect(ButtonId::Play, Screen::Menu, 960, 640).unwrap();
        assert_eq!(
            hit_test(Screen::Menu, 960, 640, play.x + 5, play.y + 5),
            Some(ButtonId::Play)
        );
        assert_eq!(hit_test(Screen::Menu, 960, 640, 10, 10), None);
        let back = button_rect(ButtonId::Back, Screen::Playing, 960, 640).unwrap();
        assert_eq!(
            hit_test(Screen::Playing, 960, 640, back.x + 2, back.y + 2),
            Some(ButtonId::Back)
        );
        assert_eq!(hit_test(Screen::Playing, 960, 640, 500, 300), None);
    }

    #[test]
    fn menu_buttons_do_not_overlap() {
        let rects: Vec<RectI> = [ButtonId::Play, ButtonId::Settings, ButtonId::Quit]
            .iter()
            .map(|&id| button_rect(id, Screen::Menu, 960, 640).unwrap())
            .collect();
        for i in 0..rects.len() {
            for j in i + 1..rects.len() {
                let (a, b) = (rects[i], rects[j]);
                assert!(
                    a.y + a.h <= b.y || b.y + b.h <= a.y,
                    "menu buttons {i} and {j} overlap vertically"
                );
            }
        }
    }
}
