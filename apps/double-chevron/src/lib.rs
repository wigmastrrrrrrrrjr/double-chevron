//! Double Chevron — 0.0.1 First Light.
//!
//! One sprite, two renderers: wgpu on the GPU path, the `dc-render-cpu`
//! software rasterizer as fallback. See `featureplans.md` §14.4.

pub mod app;
pub mod gpu;
pub mod sprite;

use std::path::PathBuf;

use dc_core::RendererKind;
use dc_render_cpu::Framebuffer;

pub const VERSION: &str = "0.0.1";

#[derive(Debug, Clone)]
pub enum Mode {
    /// Interactive window; `forced` pins a backend when the user asked.
    Gui { forced: Option<RendererKind> },
    /// Render one CPU frame offscreen to a PPM and exit (golden images).
    CpuShot(PathBuf),
    /// Render one GPU frame offscreen to a PPM and exit.
    GpuShot(PathBuf),
}

pub fn parse_args(args: &[String]) -> Result<Mode, String> {
    let mut forced: Option<RendererKind> = None;
    let mut iter = args.iter().peekable();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--cpu" => forced = Some(RendererKind::Cpu),
            "--gpu" => forced = Some(RendererKind::Gpu),
            "--cpu-shot" => {
                let path = iter
                    .next()
                    .ok_or("--cpu-shot needs a path, e.g. --cpu-shot shot.ppm")?;
                return Ok(Mode::CpuShot(PathBuf::from(path)));
            }
            "--gpu-shot" => {
                let path = iter
                    .next()
                    .ok_or("--gpu-shot needs a path, e.g. --gpu-shot shot.ppm")?;
                return Ok(Mode::GpuShot(PathBuf::from(path)));
            }
            "--help" | "-h" => return Err(USAGE.to_string()),
            other => return Err(format!("unknown argument: {other}\n{USAGE}")),
        }
    }
    Ok(Mode::Gui { forced })
}

pub const USAGE: &str = "usage: double-chevron [--cpu|--gpu] [--cpu-shot <path.ppm>|--gpu-shot <path.ppm>]\n\
                         \n  (no flags)    GPU window (CPU fallback if GPU init fails)\n  \
                         --cpu         CPU software renderer window\n  \
                         --gpu         require GPU window\n  \
                         --cpu-shot    render one CPU frame to PPM, exit\n  \
                         --gpu-shot    render one GPU frame to PPM, exit";

pub fn run_cpu_shot(path: &std::path::Path) -> Result<(), String> {
    let sprite = sprite::chevron_sprite();
    let mut fb = Framebuffer::new(512, 512);
    app::render_cpu_scene(&mut fb, &sprite);
    fb.write_ppm(path)
        .map_err(|e| format!("write {}: {e}", path.display()))?;
    println!("[double-chevron] cpu shot written to {}", path.display());
    Ok(())
}

pub fn run_gpu_shot(path: &std::path::Path) -> Result<(), String> {
    match gpu::render_offscreen_ppm(path, 512) {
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
