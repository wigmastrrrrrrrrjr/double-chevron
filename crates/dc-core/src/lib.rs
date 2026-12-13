//! Double Chevron core types shared by every renderer backend.
//!
//! Kept deliberately tiny for 0.0.1: a wall-clock frame timer and rolling
//! frame statistics. No platform or GPU code lives here.

use std::time::Instant;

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
}
