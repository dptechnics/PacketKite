# PacketKite M1a · Windows software rendering evaluation

19 December 2026 · experiment/software-renderer · base `127b82a06596cd49c2526ef1f8ec79f35c53774e`

**Recommendation — retain glow as the default.** Software merits a cross-platform trial. It cleared the 20 MiB stretch target with the full editor and comfortably met the Windows startup and idle targets. Five windows and a single 4K surface exceeded 30 MiB. The fork, platform integration, fractional-scale differences and unmeasured input latency remain adoption risks. No M1b features are included.

## What changed

Both release builds use one Desktop, one egui UI, the existing appearance loader, runtime, file workers, HTTP/TLS stack and response preview. The default uses eframe/glow. The software feature selects a winit ApplicationHandler. egui-winit translates native events, DPI, theme changes, cursor, clipboard shortcuts, IME and platform output. The host processes viewport commands including close vetoes. A Tokio completion wakes the event loop by proxy. WaitUntil schedules the earliest outstanding repaint, otherwise the loop sleeps. Native input can request a redraw immediately. Software animation wakes are paced at 16.67 ms since a Windows blit has no vsync. An initial unpaced trial consumed about 96% of a core scrolling the tree. Explicitly enabling egui default fonts also fixed missing monospace glyphs in the first software build. All tables below use corrected builds.

Software tessellates each frame once and rasterizes directly into softbuffer. The adapter modifies the disposable meshes in place. It keeps textures across frames, applies batched atlas changes, clears consumed deltas and disables primitive caching. No retained full-size intermediate canvas. The editor remains opaque. The renderer skips custom paint callbacks and transparent clear primitives, which limits future widgets. A zero-sized window skips painting. Above 8192 on either axis or 33,554,432 pixels the host requests a smaller surface. The protection and recovery on unusually large virtual desktops need further testing.

## Building and reproducing

Use the [Windows setup](../README.md#build-and-launch) and stable Rust. Cargo writes the same executable name for both variants. Preserve a separate copy after each build. Use the exact feature combinations below. Enabling both selects the software host while still compiling glow dependencies.

```text
cargo build --release --locked
cargo build --release --locked --no-default-features --features software
cargo build --release --locked --features review
cargo build --release --locked --no-default-features --features software,review
```

[Binary hashes](software/builds.csv) identify each measured build. Normal glow was 18.35 MiB and software 17.86 MiB. The Windows software-only normal/build dependency tree and PE import table showed no eframe, glutin, glow, wgpu, Vulkan, DX12 or OpenGL renderer. The lockfile retains the default backend. Windows still composites the desktop.

Windows x64 build 26300, Core Ultra 7 155H, Intel Arc Pro 32.0.101.8804 and NVIDIA RTX 500 Ada Laptop 32.0.15.9713, Rust 1.100.1 Windows GNU. Stripped release builds outside a debugger. The [earlier renderer study](RENDERER.md) identified NVIDIA for glow. Adapter identity was not queried again. Private Windows desktops isolated the test windows. Paired processes ran on the same live machine with temporary AppData. Some trials overlapped other probes. Occlusion, driver caches and scheduling were uncontrolled. Compare within this series. The earlier study used different windows and startup conditions.

## Production windows

| Physical client | One 32-bit plane, bytes | glow private / commit / total MiB | Software private / commit / total MiB |
|---|---:|---:|---:|
| 1280 × 800 | 4,096,000 | 57.34 / 150.92 / 124.28 | 9.17 / 12.25 / 25.55 |
| 1920 × 1080 | 8,294,400 | 57.84 / 189.35 / 128.91 | 13.36 / 16.27 / 29.70 |
| 2560 × 1440 | 14,745,600 | 62.89 / 250.66 / 174.73 | 19.56 / 22.44 / 35.90 |
| 3840 × 2160 | 33,177,600 | 63.07 / 373.62 / 245.22 | 37.20 / 40.05 / 53.52 |
| Shrunk to 1280 × 800 | 4,096,000 | 63.04 / 229.39 / 126.44 | 9.51 / 12.32 / 25.88 |
| After restore cycles | 4,096,000 | 71.40 / 248.23 / 134.94 | 9.79 / 12.66 / 26.14 |

Software reduced baseline private working set by 84%. Shrinking from 4K released 27.69 MiB resident and 27.73 MiB committed. The expected difference between the two DIB sizes is 27.73 MiB. All 12 cycles per backend reached a minimized 0 × 0, maximized 1920 × 1129 and restored 1280 × 800 state. The earlier isolated software scene used 8.27 MiB, compared with 9.17 MiB here for the complete empty GET editor.

[Raw production samples](software/production.csv) use GetProcessMemoryInfo with PROCESS_MEMORY_COUNTERS_EX2. Each cell gives the median of three independent processes in MiB. Dimensions are measured Win32 client pixels at 100% native scaling. Each trial followed the same process through successive SetWindowPos sizes. Sample after ten seconds of settling and the idle interval, then four seconds per size. Each window went through four minimize, restore, maximize, restore cycles per trial. OS state checks used IsIconic, IsZoomed and GetClientRect. A 4K client rectangle can extend beyond the monitor. These tests establish allocation size, without proving physical presentation at 4K.

The Windows softbuffer 0.4.8 backend maintains one 32-bit top-down DIB per surface and replaces it on resize. The table gives width × height × 4 bytes for that buffer. bytemuck borrows the pixel storage without copying. A full clear precedes each paint. GDI BitBlt transfers to the window on present. The old and new DIB may coexist transiently at resize. Only review screenshot requests allocate an extra RGBA image. Egui also keeps font data, atlas and layout state. Software holds a BGRA texture mirror and requests a 2048-pixel maximum texture side. Exact allocator, driver, compositor and VRAM costs are unknown. OpenGL uses the default double-buffered presentation path. One RGBA8 plane would cost the same as the DIB column. Actual driver surface counts, formats, staging copies and buffering were not instrumented.

## Startup and idle

| Metric | glow | Software |
|---|---:|---:|
| Warm URL focus median / p95, ms | 188.58 / 239.22 | 16.23 / 20.93 |
| Next UI callback median / p95, ms | 411.19 / 470.43 | 33.12 / 37.66 |
| 60-second idle CPU, % of one core | 0.1302 | 0.0000 |

[Startup samples](software/launch.csv) alternate renderers and exclude trial zero. Twenty warm launches per renderer, nearest-rank p95. Review mode `KITE_PROBE=once`, `KITE_TIMING=1` writes microseconds to `.local/m1a/launch.txt`. The timer runs from Rust main to egui reporting focus on the initial URL editor, then the next UI callback. Review windows skip activation and preference loading. Both met 300 ms median and 600 ms p95 on this proxy. Production startup through physical input, compositor presentation and reboot-cold latency remain unmeasured. The idle sample used production executables and kernel plus user process time. Zero means no measurable CPU ticks. Trials two and three used shorter five-second spot checks.

## Multiple native editors

Median private working set / private commit / total working set in MiB for three independent runs. The review-only multi probe creates additional empty M1 editors in one process. Samples at 4, 9, 14, 19 and 24 seconds use actual window counts. See [glow samples](software/multi-gl.csv) and [software samples](software/multi.csv).

| Native windows | glow | Software |
|---|---:|---:|
| 1 | 70.11 / 163.50 / 136.13 | 9.11 / 11.95 / 25.52 |
| 2 | 91.52 / 220.72 / 170.27 | 15.84 / 18.76 / 32.44 |
| 3 | 108.57 / 274.52 / 199.39 | 22.30 / 25.44 / 38.90 |
| 5 | 143.18 / 380.73 / 257.05 | 36.02 / 39.05 / 52.63 |
| Back to 1 | 87.61 / 219.09 / 155.38 | 10.09 / 14.09 / 26.79 |

Closing four software windows released 25.93 MiB of private working set. The residual was 0.98 MiB above the initial window. Glow released 55.57 MiB and retained 17.50 MiB above its baseline. These repeated snapshots show reclamation, without ruling out long-term leaks. Glow uses deferred viewports sharing an egui context. Software uses separate contexts, atlases and surfaces. Its closing probe retains one arbitrary editor. Share immutable Arc font bytes and icon data first. Sharing a mutable atlas across independent contexts would require coordinated texture IDs, changes, frees and scale-specific caches. Keep surfaces per window. No shared collection, routing or workspace behavior was introduced.

## Interaction and power

| Activity | Renderer | CPU % of one core | Peak sampled private MiB | Callback median / p95 ms | Gaps >25 ms / intervals |
|---|---|---:|---:|---:|---:|
| 1,000 requests | glow | 31.86 | 244.53 | 16.67 / 17.78 | 0 / 3,606 |
| 1,000 requests | Software | 21.66 | 16.12 | 16.92 / 18.13 | 1 / 3,540 |
| Typing | glow | 24.14 | 81.15 | 16.68 / 17.18 | 0 / 606 |
| Typing | Software | 10.94 | 10.78 | 16.92 / 17.32 | 0 / 590 |
| Response scrolling | glow | 20.41 | 83.08 | 16.67 / 17.20 | 1 / 598 |
| Response scrolling | Software | 16.71 | 11.70 | 16.92 / 17.34 | 0 / 590 |
| Theme changes | glow | 27.55 | 80.86 | 16.52 / 33.39 | 49 / 605 |
| Theme changes | Software | 10.14 | 9.59 | 16.96 / 19.07 | 0 / 590 |
| Resizing | glow | 97.83 | 79.77 | 16.68 / 18.35 | 2 / 605 |
| Resizing | Software | 27.02 | 9.40 | 4.87 / 17.19 | 1 / 1,076 |

[Workload data](software/activity.csv) and [raw intervals](software/intervals.csv) are paired synthetic review runs. After two seconds of startup, the probe supplies at most one synthetic step per 16 ms interval. Each sample records time after the actual editor UI callback. Intervals include scheduling and previous rendering work. Extra native resize events can generate more callbacks. The last column counts callback gaps above 25 ms. These are neither physical frame times nor counts of dropped display frames. There was no swap fence, input-to-photon sensor or energy meter. CPU is only an indicator of power cost. Battery life and whole-system GPU or compositor power are unknown.

Use `KITE_PROBE=tree` for 60 seconds of reversing wheel events on 1,000 generated requests. The ordinary M1 tree still visits each row. The unexpectedly high glow peak during this workload warrants profiling. Modes `typing`, `body`, `theme` and `resize` run ten seconds each. They type into the focused URL, scroll the current 8 KiB preview page, alternate themes every 200 ms, and vary client dimensions. The body probe also downloads 100 MiB. Input events are synthetic and exact end-to-end scroll position was not recorded. No production repaint timer runs these workloads.

The separate `receive` run sent 100 MiB from an in-process ephemeral loopback server and asserted 104,857,600 bytes counted and 524,288 retained. Completion took 132.98 ms glow and 132.95 ms software. Sampled private peaks were 72.91 and 11.12 MiB. CPU time was 281.25 and 125 ms respectively. The CPU window includes the sending thread, some setup and exit, making short transfer percentages misleading. Process time was sampled from approximately 1.92 s after launch to exit, memory about every 25 ms. Short peaks can be missed. These runs show similar callback cadence during typing and scrolling, with small software slowdowns. They cannot establish zero responsiveness regression.


## Visual comparison

These are captured release client framebuffers, including the actual request and response UI. Links open the full PNGs. The [pixel comparison](software/visual.csv) counts pixels with any RGB difference, pixels with a maximum channel difference over four levels, and the largest channel difference on a 0–255 scale. Dynamic ports and response times are included. Alpha is excluded from that comparison.

| Scene and egui scale | Pixels | glow | Software | Changed | Over 4 | Max |
|---|---|---|---|---:|---:|---:|
| Empty URL, 100% | 1280 × 800 | [glow](software/launch-1-gl.png) | [Software](software/launch-1-sw.png) | 7,367 | 43 | 122 |
| Selection, 100% | 1280 × 800 | [glow](software/selection-1-gl.png) | [Software](software/selection-1-sw.png) | 7,514 | 47 | 191 |
| Light response, 100% | 1280 × 800 | [glow](software/populated-1-gl.png) | [Software](software/populated-1-sw.png) | 15,259 | 146 | 223 |
| Dark conflict, 125% | 1600 × 1000 | [glow](software/conflict-1.25-gl.png) | [Software](software/conflict-1.25-sw.png) | 55,503 | 1,447 | 217 |
| Light response, 150% | 1920 × 1200 | [glow](software/populated-1.5-gl.png) | [Software](software/populated-1.5-sw.png) | 46,721 | 9,648 | 223 |
| Dark response, 200% | 2560 × 1600 | [glow](software/populated-2-gl.png) | [Software](software/populated-2-sw.png) | 98,629 | 572 | 208 |

Spot checks showed legible proportional and monospace text, rounded controls, folder icons, tree indentation, the active cursor, selection fill and a visible save conflict alongside HTTP 200. Greek and accented Latin rendered. Both renderers showed missing glyphs for 東京 with these fonts. The largest concentration of visible differences occurred at 150% (0.42% of pixels exceeded four levels). Divider contrast differed at that scale. Fractional clipping and antialiasing merit further inspection. An automated test exercises nested clips and translucent red blended into white at all four scales. No independent transparent native-window test was made. These scales were forced in egui on a 100% desktop. Physical monitor transitions remain unverified.

## Functional checks and limits

* Formatting, all-target Clippy with warnings denied for both backends with and without review, both locked release builds and locked tests passed. Glow ran 17 tests, software 18. The additional software test also exposed an egui debug assertion about dropping applied texture deltas. The host now clears them explicitly.
* Coverage includes cancellation before headers and during streaming, bounded preview, 200 and 404, serving-socket TLS evidence, duplicate keys, unchanged and single-token fixture comparisons, external edits, stalled writes, independent dispatch, retry without resend, keyboard navigation, shortcuts, blank and long fields, theme menu persistence and a synthetic IME preedit/commit.
* Both normal builds reopened temporary Dark, Light and System preferences. Startup diagnostics matched each choice with Windows reporting Light. Synthetic theme alternation ran without restart. Physical OS theme transitions and native title bar pixels remain unverified.
* Direct mouse messages on a private desktop failed to open the picker in either build. A review-only synthetic Ctrl+O then exercised the real asynchronous application path. Both native dialogs opened, received cancel on their own window and returned to the editor without opening a file or reporting an error. Accepting a path through that dialog is unverified. The earlier isolated rfd acceptance check is documented in [the baseline](RENDERER.md).
* No personal clipboard was read or written. Paste and copy passed at the egui boundary. Native clipboard transfer, physical keyboard and IME candidate positioning remain open. Neither build enables the native AccessKit bridge. No screen-reader pass is claimed. Manual unsaved-close prompts and read-only recovery via physical controls remain outstanding.
* To reproduce automated validation, run cargo fmt --all -- --check, cargo test --locked and cargo clippy --all-targets --locked -- -D warnings. Repeat tests and Clippy with --no-default-features --features software before the Clippy separator. For review builds also include review in the feature list. Create .local/m1a for review output only. KITE_PROBE selects once, picker, multi or a workload above. Per-process workload JSON stores callback timestamps in microseconds. The capture modes launch, selection, populated and conflict write .local/capture.png. KITE_SCALE sets egui scaling and KITE_DARK selects dark for the populated and conflict modes. Use disposable files and a private desktop. No test needs an external service.

## Dependencies and maintenance

The [notices](../THIRD_PARTY_NOTICES.md) record licenses checked against local Cargo manifests. egui and egui-winit 0.38.1 keep the existing UI and native input integration. winit 0.30.13 (Apache-2.0) owns the loop. [softbuffer 0.4.8](https://github.com/rust-windowing/softbuffer) provides native presentation and bytemuck 1.25.2 provides a checked storage cast. The rasterizer uses constify and strength_reduce. Both rasterizer licenses are retained. The Linux and macOS dependency trees still need a distribution audit. The locked registry checksums matched the local index.

The [upstream CPU backend](https://github.com/DGriffin91/egui_software_backend) packaged as 0.0.3 targets egui 0.34. [All fork changes](../vendor/egui_software_backend/README.md) are local. We own the egui 0.38 adaptation, roughly 2,800 nonblank Rust lines including upstream SIMD, plus platform event handling. The Windows build tested x86-64 on this one machine. Upstream unsafe SIMD has not received an independent safety audit. Future egui changes to meshes, texture lifetimes and color math need regression testing. The vendor crate is a dependency outside the root workspace's Clippy targets.

[Linebender Vello CPU](https://docs.rs/vello_cpu/latest/vello_cpu/) is an actively developed CPU 2D engine. It warrants a separate feasibility check if maintaining SIMD code is unacceptable. Its drawing API would require an adapter for egui's textured meshes, clipping and atlas updates. [tiny-skia](https://docs.rs/tiny-skia/latest/tiny_skia/) offers a Rust vector rasterizer, but the [egui upstream discussion](https://github.com/emilk/egui/issues/1129) identifies the mesh gap and describes the old egui_skia integration as unmaintained. Software OpenGL would retain the graphics API dependency. No ready, maintained, tested egui 0.38 replacement was established. No performance rankings for these alternatives are inferred.

Linux X11 and Wayland presentation, buffer reuse, desktop portals, IME, clipboard and fractional scaling need real systems. macOS needs Retina, Core Graphics presentation, native shortcuts, marked text and accessibility tests. Platform buffering can differ from Win32. Neither OS was built or measured. Before changing the default, repeat the full matrix on those platforms and another Windows GPU, verify actual presentation and battery draw, resolve font coverage and accessibility, and define ownership of the rasterizer fork. Keep the existing OpenGL path available throughout review.
