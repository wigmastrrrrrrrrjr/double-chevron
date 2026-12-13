# Double Chevron

A mobile-first game engine in Rust. **Version 0.0.1 — First Light**: one
sprite on screen on Android and desktop, through two renderers.

- **GPU path:** `wgpu` (Vulkan on Android) + `winit`, one textured quad.
- **CPU fallback:** `dc-render-cpu`, a software rasterizer presenting via
  `softbuffer` on desktop. Selected automatically when GPU init fails,
  or forced with `--cpu`. The selection reason is logged and shown in
  the window title together with live frame stats.
- **Lifecycle:** create / resize / rotate / suspend-resume via winit,
  surface loss handled by skipping frames and reconfiguring on resize.

## Run (desktop)

```sh
cargo run -p double-chevron                 # GPU window, CPU fallback
cargo run -p double-chevron -- --cpu        # CPU renderer window
cargo run -p double-chevron -- --gpu        # require GPU
cargo run -p double-chevron -- --cpu-shot shot.ppm   # headless CPU frame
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

`0.0.1` is the first step of the version plan in `/root/featureplans.md`
§14.3. Next: `0.0.2` — batching, atlas, camera, **9-slice**.

## License

MIT OR Apache-2.0 for code. The demo keystore is not for production use.
