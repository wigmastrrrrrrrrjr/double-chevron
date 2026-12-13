//! Double Chevron — 0.0.2 Sprite Core.
//!
//! Batched sprites from a single-page atlas, drawn identically on the
//! wgpu GPU path and the `dc-render-cpu` software path: parallax band,
//! 9-sliced centre panel, stress grid. See `featureplans.md` §14.4.

pub mod app;
pub mod gpu;
pub mod scene;
pub mod sprite;
pub mod text;

use std::path::PathBuf;

use dc_core::RendererKind;
use dc_render_cpu::Framebuffer;

pub const VERSION: &str = "0.0.2";

#[derive(Debug, Clone, Default)]
pub struct GuiOptions {
    pub forced: Option<RendererKind>,
    /// Fullscreen at native screen resolution (default) vs windowed.
    pub windowed: bool,
    /// Frame-rate cap override in Hz. `Some(0)` = uncapped,
    /// `None` = cap to the display refresh rate.
    pub fps_cap: Option<u32>,
}

#[derive(Debug, Clone)]
pub enum Mode {
    /// Interactive window at native display resolution.
    Gui(GuiOptions),
    /// Render one CPU frame offscreen to a PPM and exit (golden images).
    CpuShot { path: PathBuf, screen: scene::Screen },
    /// Render one GPU frame offscreen to a PPM and exit.
    GpuShot { path: PathBuf, screen: scene::Screen },
}

pub fn parse_args(args: &[String]) -> Result<Mode, String> {
    let mut options = GuiOptions::default();
    let mut shot_screen = scene::Screen::default();
    let mut iter = args.iter().peekable();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--cpu" => options.forced = Some(RendererKind::Cpu),
            "--gpu" => options.forced = Some(RendererKind::Gpu),
            "--windowed" => options.windowed = true,
            "--screen" => {
                let value = iter
                    .next()
                    .ok_or("--screen needs menu, playing, or settings")?;
                shot_screen = match value.as_str() {
                    "menu" => scene::Screen::Menu,
                    "playing" => scene::Screen::Playing,
                    "settings" => scene::Screen::Settings,
                    other => return Err(format!("unknown screen {other} (menu|playing|settings)")),
                };
            }
            "--fps" => {
                let value = iter
                    .next()
                    .ok_or("--fps needs a number, e.g. --fps 60 (0 = uncapped)")?;
                options.fps_cap = Some(
                    value
                        .parse::<u32>()
                        .map_err(|_| format!("--fps needs a whole number, got {value}"))?,
                );
            }
            "--cpu-shot" => {
                let path = iter
                    .next()
                    .ok_or("--cpu-shot needs a path, e.g. --cpu-shot shot.ppm")?;
                return Ok(Mode::CpuShot {
                    path: PathBuf::from(path),
                    screen: shot_screen,
                });
            }
            "--gpu-shot" => {
                let path = iter
                    .next()
                    .ok_or("--gpu-shot needs a path, e.g. --gpu-shot shot.ppm")?;
                return Ok(Mode::GpuShot {
                    path: PathBuf::from(path),
                    screen: shot_screen,
                });
            }
            "--help" | "-h" => return Err(USAGE.to_string()),
            other => return Err(format!("unknown argument: {other}\n{USAGE}")),
        }
    }
    Ok(Mode::Gui(options))
}

pub const USAGE: &str = "usage: double-chevron [--cpu|--gpu] [--windowed] [--fps <hz>] [--screen <menu|playing|settings>] [--cpu-shot <path.ppm>|--gpu-shot <path.ppm>]\n\
                         \n  (no flags)    fullscreen at screen resolution, fps capped to refresh\n  \
                         --cpu         CPU software renderer\n  \
                         --gpu         require GPU renderer\n  \
                         --windowed    960x640 window instead of fullscreen\n  \
                         --fps <hz>    frame cap override (0 = uncapped)\n  \
                         --cpu-shot    render one CPU frame to PPM, exit\n  \
                         --gpu-shot    render one GPU frame to PPM, exit";

pub fn run_cpu_shot(path: &std::path::Path, screen: scene::Screen) -> Result<(), String> {
    let ui = scene::UiState {
        screen,
        ..scene::UiState::default()
    };
    let scene = scene::build_scene(512, 512, &dc_core::Camera2D::default(), &ui);
    let mut fb = Framebuffer::new(512, 512);
    fb.clear(app::BACKGROUND_RGBA);
    let stats = dc_render_cpu::batch::render_instances(&mut fb, &scene.atlas.image, &scene.instances);
    fb.write_ppm(path)
        .map_err(|e| format!("write {}: {e}", path.display()))?;
    println!(
        "[double-chevron] cpu shot written to {} ({} instances, {} draw call)",
        path.display(),
        stats.instances,
        stats.pages
    );
    Ok(())
}

pub fn run_gpu_shot(path: &std::path::Path, screen: scene::Screen) -> Result<(), String> {
    match gpu::render_offscreen_ppm(path, 512, screen) {
        Ok(adapter) => {
            println!(
                "[double-chevron] gpu shot written to {} via {adapter}",
                path.display()
            );
            Ok(())
        }
        Err(e) => Err(format!("gpu shot unavailable: {e}")),
    }
}

#[cfg(target_os = "android")]
#[allow(unsafe_code)]
#[no_mangle]
pub fn android_main(app: android_activity::AndroidApp) {
    app::run_android(app);
}
