//! winit application shell: window, lifecycle, renderer selection,
//! per-frame stats. GPU mode uses `gpu::GpuRenderer`; CPU mode presents
//! the software framebuffer through `softbuffer` on desktop.

use std::sync::Arc;
use std::time::Instant;

use dc_core::{Camera2D, FrameStats, RendererChoice, RendererKind};
use dc_render_cpu::batch::{render_instances, SpriteInstance};
use dc_render_cpu::{Framebuffer, Image};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowAttributes, WindowId};

use crate::gpu::{log, GpuRenderer};

pub const BACKGROUND_RGBA: [u8; 4] = [11, 11, 12, 255];

/// The shared 0.0.1 scene: background clear + centered sprite at 80%
/// of the smaller window dimension. Used by the CPU presenter and the
/// headless CPU screenshot so both paths draw the same picture.
pub fn render_cpu_scene(fb: &mut Framebuffer, sprite: &Image) {
    fb.clear(BACKGROUND_RGBA);
    let side = fb.width.min(fb.height) * 4 / 5;
    if side == 0 {
        return;
    }
    let x = (fb.width.saturating_sub(side) / 2) as i32;
    let y = (fb.height.saturating_sub(side) / 2) as i32;
    fb.blit_scaled(sprite, x, y, side, side);
}

#[cfg(not(target_os = "android"))]
struct CpuPresenter {
    surface: softbuffer::Surface<Arc<Window>, Arc<Window>>,
    fb: Framebuffer,
}

#[cfg(not(target_os = "android"))]
impl CpuPresenter {
    fn new(window: Arc<Window>) -> Result<Self, String> {
        let context = softbuffer::Context::new(window.clone())
            .map_err(|e| format!("softbuffer context: {e:?}"))?;
        let surface = softbuffer::Surface::new(&context, window)
            .map_err(|e| format!("softbuffer surface: {e:?}"))?;
        Ok(Self {
            surface,
            fb: Framebuffer::new(1, 1),
        })
    }

    fn present(&mut self, atlas: &Image, instances: &[SpriteInstance], width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.fb.resize(width, height);
        self.fb.clear(BACKGROUND_RGBA);
        render_instances(&mut self.fb, atlas, instances);
        let Some(width_nz) = std::num::NonZeroU32::new(width) else {
            return;
        };
        let Some(height_nz) = std::num::NonZeroU32::new(height) else {
            return;
        };
        if self.surface.resize(width_nz, height_nz).is_err() {
            return;
        }
        let Ok(mut buffer) = self.surface.buffer_mut() else {
            return;
        };
        buffer.copy_from_slice(&self.fb.as_softbuffer());
        let _ = buffer.present();
    }
}

#[cfg(target_os = "android")]
struct CpuPresenter {
    fb: Framebuffer,
}

#[cfg(target_os = "android")]
impl CpuPresenter {
    fn new(_window: Arc<Window>) -> Result<Self, String> {
        // ANativeWindow presentation lands with the Android CPU presenter
        // in a later 0.0.x; until then Android CPU mode renders offscreen
        // and logs. Desktop CPU presentation (softbuffer) is complete.
        Ok(Self {
            fb: Framebuffer::new(1, 1),
        })
    }

    fn present(&mut self, atlas: &Image, instances: &[SpriteInstance], width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.fb.resize(width, height);
        self.fb.clear(BACKGROUND_RGBA);
        render_instances(&mut self.fb, atlas, instances);
        log::info("cpu presenter ready (Android window presenting arrives in a later 0.0.x)");
    }
}

enum Backend {
    Gpu(Box<GpuRenderer>),
    Cpu(Box<CpuPresenter>),
}

struct App {
    forced: Option<RendererKind>,
    choice: Option<RendererChoice>,
    window: Option<Arc<Window>>,
    backend: Option<Backend>,
    stats: FrameStats,
    started: Instant,
    last_log: Instant,
}

impl App {
    fn new(forced: Option<RendererKind>) -> Self {
        Self {
            forced,
            choice: None,
            window: None,
            backend: None,
            stats: FrameStats::new(),
            started: Instant::now(),
            last_log: Instant::now(),
        }
    }

    fn start(&mut self, event_loop: &ActiveEventLoop) {
        let window = Arc::new(
            event_loop
                .create_window(
                    WindowAttributes::default()
                        .with_title(format!("Double Chevron {} — Sprite Core", crate::VERSION))
                        .with_inner_size(winit::dpi::LogicalSize::new(960.0, 640.0)),
                )
                .expect("create window"),
        );

        let atlas_image = crate::scene::build_atlas().image;
        let backend = match self.forced {
            Some(RendererKind::Cpu) => {
                HardwareFallback::cpu(window.clone(), "user forced --cpu")
            }
            Some(RendererKind::Gpu) => match pollster::block_on(GpuRenderer::new(window.clone(), &atlas_image)) {
                Ok(gpu) => (Backend::Gpu(Box::new(gpu)), RendererChoice::gpu("user forced --gpu")),
                Err(e) => {
                    log::info(&format!("--gpu requested but GPU init failed: {e}; exiting"));
                    event_loop.exit();
                    return;
                }
            },
            None => match pollster::block_on(GpuRenderer::new(window.clone(), &atlas_image)) {
                Ok(gpu) => (Backend::Gpu(Box::new(gpu)), RendererChoice::gpu("wgpu adapter created")),
                Err(e) => {
                    log::info(&format!("GPU unavailable ({e}); falling back to CPU renderer"));
                    HardwareFallback::cpu(window.clone(), format!("gpu init failed: {e}"))
                }
            },
        };

        self.choice = Some(backend.1.clone());
        self.backend = Some(backend.0);
        log::info(&format!(
            "renderer={} reason=\"{}\"",
            backend.1.kind.label(),
            backend.1.reason
        ));
        if backend.1.kind == RendererKind::Cpu {
            log::info("running in compatibility mode (CPU renderer)");
        }
        self.window = Some(window);
    }

    fn draw(&mut self) {
        let Some(window) = self.window.clone() else {
            return;
        };
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        let started = Instant::now();
        // Slow pixel-perfect camera pan (world units), deterministic per run second.
        let t = self.started.elapsed().as_secs_f32();
        let camera = Camera2D {
            center: [(t * 24.0).sin() * 60.0, 0.0],
            zoom: 1.0,
            pixel_perfect: true,
        };
        let scene = crate::scene::build_scene(size.width as i32, size.height as i32, &camera);
        let instance_count = scene.instances.len();
        match &mut self.backend {
            Some(Backend::Gpu(gpu)) => {
                if let Err(e) = gpu.render(&scene.instances) {
                    // Lost/outdated surfaces are recovered on the next
                    // resize; a transient error just skips this frame.
                    if self.last_log.elapsed().as_secs() >= 2 {
                        log::info(&format!("render skipped: {e}"));
                        self.last_log = Instant::now();
                    }
                }
            }
            Some(Backend::Cpu(cpu)) => {
                cpu.present(&scene.atlas.image, &scene.instances, size.width, size.height)
            }
            None => return,
        }
        self.stats.record(started.elapsed().as_secs_f32() * 1000.0);
        if self.stats.frames().is_multiple_of(60) {
            let kind = self.choice.as_ref().map(|c| c.kind.label()).unwrap_or("?");
            window.set_title(&format!(
                "Double Chevron {} — Sprite Core [{}] | {} sprites, 1 draw call | {}",
                crate::VERSION,
                kind,
                instance_count,
                self.stats.title_suffix()
            ));
        }
        window.request_redraw();
    }
}

struct HardwareFallback;

impl HardwareFallback {
    fn cpu(window: Arc<Window>, reason: impl Into<String>) -> (Backend, RendererChoice) {
        let presenter = CpuPresenter::new(window).expect("cpu presenter");
        (Backend::Cpu(Box::new(presenter)), RendererChoice::cpu(reason))
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none() {
            self.start(event_loop);
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        let is_ours = self
            .window
            .as_ref()
            .is_some_and(|w| w.id() == window_id);
        if !is_ours {
            return;
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        state: ElementState::Pressed,
                        logical_key: Key::Named(NamedKey::Escape),
                        ..
                    },
                ..
            } => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(Backend::Gpu(gpu)) = &mut self.backend {
                    gpu.resize(size.width, size.height);
                }
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => self.draw(),
            _ => {}
        }
    }
}

fn run_with_event_loop(forced: Option<RendererKind>, event_loop: EventLoop<()>) {
    let mut app = App::new(forced);
    if let Err(e) = event_loop.run_app(&mut app) {
        log::info(&format!("event loop exited with error: {e:?}"));
    }
}

/// Desktop entry point.
pub fn run(forced: Option<RendererKind>) {
    let event_loop = EventLoop::new().expect("create event loop");
    run_with_event_loop(forced, event_loop);
}

/// Android entry point, called from `android_main` (see lib.rs).
#[cfg(target_os = "android")]
pub fn run_android(app: android_activity::AndroidApp) {
    use winit::platform::android::EventLoopBuilderExtAndroid;
    let mut builder = EventLoop::builder();
    builder.with_android_app(app);
    let event_loop = builder.build().expect("create android event loop");
    run_with_event_loop(None, event_loop);
}
