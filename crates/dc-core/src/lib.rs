//! Double Chevron core types shared by every renderer backend.
//!
//! Kept deliberately tiny for 0.0.1: a wall-clock frame timer and rolling
//! frame statistics. No platform or GPU code lives here.

use std::time::{Duration, Instant};

/// Rolling frame-time statistics, updated once per presented frame.
#[derive(Debug, Clone)]
pub struct FrameStats {
    frames: u64,
    window_start: Instant,
    window_frames: u64,
    avg_frame_ms: f32,
    pub fps: f32,
    pub last_frame_ms: f32,
}

impl Default for FrameStats {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameStats {
    pub fn new() -> Self {
        Self {
            frames: 0,
            window_start: Instant::now(),
            window_frames: 0,
            avg_frame_ms: 0.0,
            fps: 0.0,
            last_frame_ms: 0.0,
        }
    }

    /// Record a frame that took `duration_ms` (CPU + GPU submit, measured by the caller).
    pub fn record(&mut self, duration_ms: f32) {
        self.frames += 1;
        self.window_frames += 1;
        self.last_frame_ms = duration_ms;
        // Exponential moving average, alpha tuned for a stable readout.
        self.avg_frame_ms = if self.frames == 1 {
            duration_ms
        } else {
            self.avg_frame_ms * 0.9 + duration_ms * 0.1
        };

        let elapsed = self.window_start.elapsed().as_secs_f32();
        if elapsed >= 0.5 {
            self.fps = self.window_frames as f32 / elapsed;
            self.window_frames = 0;
            self.window_start = Instant::now();
        }
    }

    pub fn frames(&self) -> u64 {
        self.frames
    }

    pub fn avg_frame_ms(&self) -> f32 {
        self.avg_frame_ms
    }

    /// One-line summary suitable for a window title or log line.
    pub fn title_suffix(&self) -> String {
        format!(
            "{:.0} fps | {:.2} ms/frame (avg {:.2}) | {} frames",
            self.fps,
            self.last_frame_ms,
            self.avg_frame_ms,
            self.frames
        )
    }
}

/// Which renderer backend a run selected, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RendererKind {
    /// wgpu (Vulkan / Metal / DX12 / WebGPU depending on platform).
    Gpu,
    /// Software CPU rasterizer (`dc-render-cpu`).
    Cpu,
}

impl RendererKind {
    pub fn label(self) -> &'static str {
        match self {
            RendererKind::Gpu => "gpu",
            RendererKind::Cpu => "cpu",
        }
    }
}

/// The outcome of renderer selection at startup.
///
/// Selection policy (plan §4.7): GPU first, CPU when the GPU is unavailable
/// or the user asked for it. The reason is always recorded so support and
/// diagnostics can see why a device ended up on a given path.
#[derive(Debug, Clone)]
pub struct RendererChoice {
    pub kind: RendererKind,
    pub reason: String,
}

impl RendererChoice {
    pub fn gpu(reason: impl Into<String>) -> Self {
        Self {
            kind: RendererKind::Gpu,
            reason: reason.into(),
        }
    }

    pub fn cpu(reason: impl Into<String>) -> Self {
        Self {
            kind: RendererKind::Cpu,
            reason: reason.into(),
        }
    }
}

/// 2D orthographic camera (plan §4.9): world centre, zoom, and optional
/// pixel-perfect snapping of the resulting screen offset.
#[derive(Debug, Clone, Copy)]
pub struct Camera2D {
    /// World-space point shown at the centre of the viewport.
    pub center: [f32; 2],
    /// Pixels per world unit.
    pub zoom: f32,
    /// Snap screen positions to whole pixels (pixel-art mode).
    pub pixel_perfect: bool,
}

impl Default for Camera2D {
    fn default() -> Self {
        Self {
            center: [0.0, 0.0],
            zoom: 1.0,
            pixel_perfect: true,
        }
    }
}

impl Camera2D {
    pub fn new(center: [f32; 2], zoom: f32) -> Self {
        Self {
            center,
            zoom,
            pixel_perfect: true,
        }
    }

    /// World to screen for a `view_w`x`view_h` viewport.
    /// `parallax` < 1 moves the layer slower than the world (0 = fixed HUD).
    pub fn screen_position(
        &self,
        world: [f32; 2],
        view_w: f32,
        view_h: f32,
        parallax: f32,
    ) -> [f32; 2] {
        let mut x = (world[0] - self.center[0] * parallax) * self.zoom + view_w * 0.5;
        let mut y = (world[1] - self.center[1] * parallax) * self.zoom + view_h * 0.5;
        if self.pixel_perfect {
            x = x.round();
            y = y.round();
        }
        [x, y]
    }

    /// World size -> screen size under this camera's zoom.
    pub fn screen_size(&self, world_size: [f32; 2]) -> [f32; 2] {
        [world_size[0] * self.zoom, world_size[1] * self.zoom]
    }
}

/// Caps the frame rate to a target (display refresh rate by default).
///
/// The GUI loop asks `should_render` before drawing; when it returns
/// false the caller sleeps until `next_deadline` (winit `WaitUntil`)
/// instead of busy-spinning. `None` interval means uncapped.
#[derive(Debug, Clone)]
pub struct FramePacer {
    interval: Option<Duration>,
    next_frame_at: Option<Instant>,
    force_next: bool,
}

impl FramePacer {
    pub fn new(interval: Option<Duration>) -> Self {
        Self {
            interval,
            next_frame_at: None,
            force_next: false,
        }
    }

    /// Interval for a refresh rate in millihertz (0 = unknown -> 60 Hz).
    pub fn from_refresh_millihertz(millihz: u32) -> Self {
        let hz = if millihz == 0 { 60_000 } else { millihz };
        Self::new(Some(Duration::from_micros(1_000_000_000u64 / hz as u64)))
    }

    pub fn interval(&self) -> Option<Duration> {
        self.interval
    }

    pub fn is_capped(&self) -> bool {
        self.interval.is_some()
    }

    /// Target frame rate label for titles/logs ("60 Hz", "uncapped").
    pub fn label(&self) -> String {
        match self.interval {
            Some(d) if !d.is_zero() => {
                let hz = 1_000_000_000f64 / d.as_nanos() as f64;
                format!("{hz:.0} Hz cap")
            }
            _ => "uncapped".to_string(),
        }
    }

    /// Next allowed render time, for `ControlFlow::WaitUntil`.
    pub fn next_deadline(&self) -> Option<Instant> {
        self.next_frame_at
    }

    /// Force the next frame regardless of the deadline (e.g. on resize).
    pub fn force_next(&mut self) {
        self.force_next = true;
    }

    pub fn should_render(&mut self, now: Instant) -> bool {
        if self.force_next {
            self.force_next = false;
            return true;
        }
        match (self.interval, self.next_frame_at) {
            (Some(_), Some(next)) => now >= next,
            _ => true,
        }
    }

    /// Call after a frame is presented; schedules the next allowed frame
    /// one interval after this frame *started* so the cadence stays even.
    pub fn frame_finished(&mut self, frame_started: Instant) {
        if let Some(interval) = self.interval {
            self.next_frame_at = Some(frame_started + interval);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_average_and_count() {
        let mut s = FrameStats::new();
        s.record(10.0);
        s.record(20.0);
        assert_eq!(s.frames(), 2);
        assert_eq!(s.last_frame_ms, 20.0);
        assert!((s.avg_frame_ms() - 11.0).abs() < 0.01, "avg={}", s.avg_frame_ms());
        assert!(s.title_suffix().contains("2 frames"));
    }

    #[test]
    fn choice_labels() {
        assert_eq!(RendererChoice::gpu("vulkan").kind.label(), "gpu");
        assert_eq!(RendererChoice::cpu("forced").kind.label(), "cpu");
    }

    #[test]
    fn camera_centres_and_parallax() {
        let cam = Camera2D::default();
        assert_eq!(cam.screen_position([0.0, 0.0], 800.0, 600.0, 1.0), [400.0, 300.0]);
        let moved = Camera2D::new([100.0, 0.0], 1.0);
        assert_eq!(moved.screen_position([100.0, 0.0], 800.0, 600.0, 1.0), [400.0, 300.0]);
        // Half-speed parallax layer moves half as far for the same camera move.
        assert_eq!(moved.screen_position([100.0, 0.0], 800.0, 600.0, 0.5), [450.0, 300.0]);
        // Zoom scales sizes.
        let zoomed = Camera2D::new([0.0, 0.0], 2.0);
        assert_eq!(zoomed.screen_size([10.0, 5.0]), [20.0, 10.0]);
    }

    #[test]
    fn camera_pixel_perfect_snaps() {
        let cam = Camera2D::new([0.4, 0.6], 1.0);
        let p = cam.screen_position([0.0, 0.0], 801.0, 601.0, 1.0);
        assert_eq!(p, [400.0, 300.0]); // 400.1 / 299.9 snapped
    }

    #[test]
    fn pacer_caps_at_refresh_rate() {
        let mut pacer = FramePacer::from_refresh_millihertz(60_000);
        assert!(pacer.is_capped());
        assert_eq!(pacer.label(), "60 Hz cap");
        let t0 = Instant::now();
        assert!(pacer.should_render(t0));
        pacer.frame_finished(t0);
        // Immediately after a frame: not yet, deadline is ~16.7ms out.
        assert!(!pacer.should_render(t0));
        assert!(pacer.should_render(t0 + Duration::from_millis(17)));
        assert_eq!(pacer.next_deadline(), Some(t0 + Duration::from_micros(16_666)));
    }

    #[test]
    fn pacer_unknown_refresh_defaults_to_60hz_and_force_wins() {
        let mut pacer = FramePacer::from_refresh_millihertz(0);
        let t0 = Instant::now();
        pacer.frame_finished(t0);
        assert!(!pacer.should_render(t0));
        pacer.force_next();
        assert!(pacer.should_render(t0));
    }

    #[test]
    fn pacer_uncapped_never_blocks() {
        let mut pacer = FramePacer::new(None);
        assert!(!pacer.is_capped());
        assert_eq!(pacer.label(), "uncapped");
        let t0 = Instant::now();
        pacer.frame_finished(t0);
        assert!(pacer.should_render(t0));
        assert_eq!(pacer.next_deadline(), None);
    }
}
