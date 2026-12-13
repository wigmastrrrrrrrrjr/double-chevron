# Double Chevron

A mobile-first game engine in Rust. **Version 0.0.2 — Sprite Core** (in
development; `0.0.1` First Light is released):

- **GPU path:** `wgpu` (Vulkan on Android) + `winit`, instanced sprite
  batching — 1,000+ sprites in **one draw call**.
- **CPU fallback:** `dc-render-cpu` software rasterizer drawing the same
  instance list. Selected automatically when GPU init fails, or forced
  with `--cpu`. The selection reason is logged and shown in the window
  title together with live frame stats and instance counts.
- **0.0.2 additions:** shelf-packed atlas, `Camera2D` (zoom, parallax,
  pixel-perfect snapping), **9-slice** with seam-free integer tiling,
  tiled background field.
- **Main menu UI:** logo panel + title, **Play / Settings / Quit**
  buttons (mouse hover/press, touch), a demo-scene screen with Back,
  and a Settings screen (display fullscreen/windowed, FPS cap
  cycling, current renderer). Esc goes back / exits at the menu.
  Text is a built-in 5×7 bitmap font in the atlas for now; MSDF text
  arrives with `0.0.3`.
- **Lifecycle:** create / resize / rotate / suspend-resume via winit,
  surface loss handled by skipping frames and reconfiguring on resize.
- **Display:** fullscreen borderless at the monitor's native resolution
  by default (surface/framebuffer sized in physical pixels); frame rate
  capped to the display refresh rate — FIFO vsync on GPU, a pacer with
  `WaitUntil` deadlines on CPU. `--windowed` for a 960×640 window,
  `--fps <hz>` to override the cap (`0` = uncapped), **F11** toggles
  fullscreen, **Esc** exits.

## Run (desktop)

```sh
cargo run -p double-chevron                 # GPU window, CPU fallback
cargo run -p double-chevron -- --cpu        # CPU renderer window
cargo run -p double-chevron -- --gpu        # require GPU
cargo run -p double-chevron -- --cpu-shot shot.ppm   # headless CPU frame
cargo run -p double-chevron -- --screen settings --cpu-shot shot.ppm
cargo run -p double-chevron -- --gpu-shot shot.ppm   # headless GPU frame
cargo test --workspace
```

PPM output is dependency-free on purpose; it is the golden-image format
for CI (`0.0.1` exit criteria: both paths render the same sprite).

## Android

```sh
cargo install cargo-apk2 --version 1.6.0
cargo apk2 build --release --target aarch64-linux-android --lib
# -> apps/double-chevron/target/release/apk/double-chevron.apk
```

`release.keystore` in `apps/double-chevron/` is a **public demo key**
(password `android`, alias `rusthello`) so CI can produce a signed,
installable APK. Replace it before any real release.

GitHub Actions (`.github/workflows/ci.yml`) runs the workspace tests,
the headless CPU shot, builds the signed APK, verifies it with
`apksigner`, and uploads it as a workflow artifact.

## Layout

| Crate | Contents |
|---|---|
| `crates/dc-core` | Frame stats, renderer-selection types |
| `crates/dc-render-cpu` | Software framebuffer, sprite blitter, PPM writer |
| `apps/double-chevron` | winit app, wgpu renderer, Android entry (`android_main`) |

## Roadmap

`0.0.1` First Light is released. `0.0.2` Sprite Core (above) is in
development. Next after that: `0.0.3` — text & touch.

## License

MIT OR Apache-2.0 for code. The demo keystore is not for production use.
