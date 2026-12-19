# PacketKite renderer investigation · Windows · 19 December 2026

**Keep the current eframe/glow build for M1 review. The 30 MiB goal is still open.** PacketKite used 57.03 MiB median private working set. A native window with a bare OpenGL context already used 59.87 MiB. The best candidate for a separate follow-up is software rendering with the existing egui UI. It used 8.27 MiB for one window and matched the sampled OpenGL image closely. That result covers a small scene and a custom integration. It does not establish a production budget or feature parity.

## Single-window comparison

All memory and size columns are MiB. The working set column gives the median and full range of three runs. Commit and one-core CPU are medians. Startup is milliseconds from Rust main to the next UI or redraw callback after the initial draw, median / p95 over 20 warm launches. Smaller is better.

| Release build | Private working set (range) | Private commit | Idle CPU % | Startup ms | EXE |
|---|---:|---:|---:|---:|---:|
| Native winit, no renderer | 1.58 (1.58–1.59) | 4.09 | 0.000 | 56 / 78 | 1.29 |
| Native winit, WGL clear and swap | 59.87 (59.86–59.95) | 157.05 | 0.130 | 660 / 727 | 1.29 |
| eframe/glow, common scene | 56.31 (55.87–56.49) | 150.76 | 0.130 | 738 / 828 | 12.33 |
| PacketKite M1, empty GET | 57.03 (52.80–102.30) | 149.51 | 0.156 | 852 / 888 | 18.41 |
| eframe/wgpu DX12 | 249.21 (249.17–250.17) | 515.05 | 0.104 | 980 / 1,052 | 19.43 |
| eframe/wgpu Vulkan | 110.07 (110.00–110.42) | 400.66 | 0.443 | 954 / 1,020 | 19.43 |
| egui software + softbuffer | 8.27 (8.26–8.30) | 10.86 | 0.000 | 72 / 100 | 8.71 |

PacketKite used the release review build with the existing timing hooks. The restored normal binary is 18.36 MiB. Review skips saved appearance loading and starts without activation. The GPU prototypes exclude the request engine. DX12 and Vulkan use the same wgpu binary. Zero CPU means no measurable process CPU ticks. Vulkan reached 0.547% in one run, exceeding the 0.5% target.

**Launch needs attention too.** PacketKite's earlier URL focus marker was 249 ms median. This run measured 486 / 513 ms to focus, then 471 / 512 ms in a separate series of 20 warm launches (815 / 886 ms to the second callback). Both series miss the 300 ms median focus goal and pass the 600 ms p95 goal. The change in timing cannot be assigned to the appearance work from these data. No reboot, physical presentation timing or cold-start result is claimed.

## Cost of additional windows

Each row follows one process from 1 to 2 to 3 to 5 native windows. Values are median private working set / private commit in MiB across three processes. Increment columns give changes in median working set. The last increment includes **both** windows four and five.

| Process | 1 | 2 | 3 | 5 | Δ 1→2 | Δ 2→3 | Δ 3→5 |
|---|---:|---:|---:|---:|---:|---:|---:|
| Native only | 1.58 / 4.09 | 1.57 / 4.06 | 1.61 / 4.12 | 1.63 / 4.15 | −0.01 | +0.04 | +0.02 |
| Bare WGL | 59.87 / 157.05 | 76.63 / 216.70 | 94.57 / 277.83 | 129.21 / 399.46 | +16.76 | +17.94 | +34.64 |
| glow | 56.31 / 150.76 | 75.26 / 205.45 | 99.18 / 266.94 | 129.95 / 369.07 | +18.95 | +23.92 | +30.77 |
| DX12 | 249.21 / 515.05 | 278.89 / 556.29 | 310.83 / 599.00 | 374.90 / 685.57 | +29.68 | +31.94 | +64.07 |
| Vulkan | 110.07 / 400.66 | 148.00 / 454.50 | 188.00 / 510.77 | 264.20 / 618.69 | +37.93 | +40.00 | +76.20 |
| Software | 8.27 / 10.86 | 15.35 / 18.01 | 22.09 / 24.75 | 35.36 / 38.01 | +7.08 | +6.74 | +13.27 |

Eframe used deferred native viewports sharing one egui context. Software used independent contexts, fonts and surfaces. Bare WGL created a context per window. No document, request state or production multi-window work was involved. The tiny negative native delta is sampling noise. Even the software process exceeded 30 MiB at five windows.

## Where the memory goes

The strongest control is adding a double-buffered WGL context to winit, clearing and swapping without fonts, egui or application logic. That added about **58 MiB resident and 153 MiB committed** on this machine. WGL and glow identified the NVIDIA RTX 500 Ada. Context format, driver paths and allocation lifetimes can differ between bare WGL and eframe. Subtracting these rows would give an unreliable estimate of egui's own cost. These process counters cannot split driver heaps, graphics resources, VRAM and compositor allocations.

Forcing wgpu's low-power preference selected Intel Arc Pro Graphics. Three 10-second samples per backend gave DX12 **385.89 / 478.36 MiB** and Vulkan **289.75 / 344.26 MiB** resident / committed. Both increased resident memory relative to NVIDIA. These are adapter sensitivity checks only. No global GPU settings changed.

### Fonts and atlas

Three matched OpenGL runs per condition, with the same renderer and client size. The first repetition of every condition ran about 49 MiB higher than the other two. The first app sample was also unusually high. The reason is unresolved. Retaining those samples and comparing conditions within each repetition avoids attributing the whole swing to text.

| Condition | Private WS by trial, MiB | Median commit | Atlas dimensions |
|---|---|---:|---|
| Empty callback, default setup | 102.82, 53.33, 53.12 | 146.63 | Unqueried |
| Common scene with stock fonts and style | 103.91, 54.77, 54.42 | 149.21 | 16384 × 32 |
| Same content with PacketKite style and Segoe faces | 105.77, 56.25, 56.49 | 149.98 | 16384 × 32 |
| Styled plus glyph stress | 137.82, 88.29, 88.21 | 198.27 | 16384 × 256 |

The styled scene cost roughly 3 MiB over empty. The stock comparison includes style and font changes. The stress case requested code points 32–1399 at 16, 24, 32 and 40 points. The epaint ColorImage stores four bytes per texel, so one OpenGL atlas image grew from 2 to 16 MiB. Total resident growth of about 32 MiB also includes parsing, glyph caches, texture copies and rendering work. The ordinary wgpu atlas was 8192 × 32 (1 MiB) and software 2048 × 32 (0.25 MiB). **Shrinking the ordinary atlas alone cannot close a 27 MiB gap.**

## Interaction and visual checks

The common scene had a heading, GET selector label, editable URL, Send button and a virtualized 1,000-row list. A worker changed the URL 30 times, then advanced the scroll offset by 28 points 60 times. Three fresh processes per backend yielded 90 edit and 180 scroll samples. Each measurement covers wake-up through a redraw and the following callback that acknowledges the state change. Values are pooled median / p95 in ms.

| Backend | URL change | Scroll step |
|---|---:|---:|
| glow | 31.68 / 34.25 | 32.30 / 33.71 |
| DX12 | 32.22 / 35.64 | 32.41 / 34.04 |
| Vulkan | 31.96 / 36.75 | 32.41 / 33.82 |
| Software | 3.83 / 7.01 | 3.80 / 6.72 |

Native dispatch alone took 0.56 / 2.32 and 0.78 / 1.02 ms in the same two phases. Bare WGL has no interactive UI. GPU presentation pacing and the software blit have different synchronization semantics. These timings include the worker's polling interval and multiple callbacks. They do not measure key-to-photon latency, frame rate or real wheel input. The [existing application tests](README.md#verification) cover editor input separately.

Separate release captures compared the client RGB buffers pixel by pixel at the initial light scene. Relative to OpenGL, software differed at 24,514 of 1,024,000 pixels, with a maximum channel difference of **3/255**. DX12 differed at 22,824 pixels and Vulkan at 22,823, both by at most 2/255. The software header, text, controls and rows were also visually checked against OpenGL. This sample supports fidelity for ordinary text and simple shapes. Dark and high-DPI scenes, animation, complex clipping, custom callbacks and sustained scrolling power use remain open.

## Method and evidence

- Windows x64 build 26300, Core Ultra 7 155H, Intel Arc Pro Graphics 32.0.101.8804, NVIDIA RTX 500 Ada Generation Laptop GPU 32.0.15.9713. Rust 1.100.1 Windows GNU, stripped release binaries outside a debugger. All client areas were 1280 × 800 at 100% scale. Windows were non-activating and staggered. No system input was injected.
- Winit 0.30.13 provided the native control. [Eframe 0.38.1](https://docs.rs/eframe/0.38.1/eframe/enum.Renderer.html) used the application's glow, default fonts, clipboard, Wayland and X11 feature configuration, or wgpu in place of glow with DX12 or Vulkan selected per process. The scene used the application's style with synchronous loading of the same two Windows font faces. The real app loads them asynchronously.
- The software prototype paired egui 0.38.1 with [softbuffer 0.4.8](https://docs.rs/softbuffer/0.4.8/softbuffer/) and a temporary adaptation of egui_software_backend 0.0.3. Changes included egui versions, texture batches, pixel access, hash maps and explicit white buffer clearing in place of handling arbitrary clear primitives. BGRA output, primitive caching off. This custom winit loop lacks eframe's full input, platform and repaint integration. It is not a drop-in backend.
- Sampled ten seconds after startup acknowledgement and again ten seconds after each new group had drawn. Prototypes used Windows [PROCESS_MEMORY_COUNTERS_EX2](https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-process_memory_counters_ex2) private working set and PrivateUsage. PacketKite used PerfProc WorkingSetPrivate and PrivateBytes after its second callback. CPU is kernel plus user process time divided by 60 seconds of elapsed idle time, before adding windows. Repetitions used independent processes. Acknowledgement is the next callback after drawing, without a display fence.
- Timed launches ran sequentially, with trial zero excluded from each series. Idle windows from other tests and some build activity overlapped during the investigation. Memory probes were staggered and their waiting intervals overlapped. This was a live desktop with uncontrolled driver caches and occlusion. Small differences should be treated cautiously. One review process failed to exit on its timer after measurement and was stopped by verified process ID. The third was stopped after sampling. No probe processes were left running.
- [Executable sizes and hashes](renderer-data/builds.csv), [launch samples](renderer-data/launch.csv), [memory, CPU, atlas and adapter samples](renderer-data/memory.csv), [interaction samples](renderer-data/interaction.csv). Memory is recorded in bytes. In the memory file, scene2 is the additional styled control in the font series and low is the Intel adapter check. The app row uses the M1 empty editor. The first 30 ticks in each interaction series are URL changes. Percentiles use nearest rank.
- Local prototypes remain isolated under ignored `.local/renderer`. To repeat locally, build the standalone manifest in release mode separately with each of `plain`, `wgl`, `gl`, `gpu` and `soft`. Use `WGPU_BACKEND=dx12` or `vulkan` for gpu. Run the resulting executable with `idlemulti scene`, `start scene` or `speed scene`. The font series uses `mem` with `empty`, `stock`, `scene` and `atlas`. The software adapter and probe sources are local experiments outside the tracked project. The project manifest, lockfile, production code and DESIGN.md were unchanged.

## Windows integration checks

**Picker passed at the native library boundary.** A release harness on a separate Windows desktop used rfd 0.18's synchronous file picker, the same backend used by its asynchronous wrapper. The harness supplied a test title, directory, prefilled name and the application's Postman JSON filter. A private rfd copy added the Windows flag to suppress recent-file history. The harness posted Cancel and OK only to its own modal dialog. Cancel returned no path. OK returned the exact disposable copy of the roundtrip fixture and PacketKite's Document::open accepted it. This did not exercise the toolbar or the application's async completion path.

**Clipboard verification is partial.** The egui input tests passed for long paste and copy. A [Windows window station](https://learn.microsoft.com/en-us/windows/win32/winstation/window-stations) owns its clipboard. Windows denied both attempts to create a private station (error 5), including a retry with narrower rights. The probe stopped before clipboard access. A separate desktop alone shares the interactive clipboard, so the OS round trip remains unverified. No user clipboard contents were read or replaced.

## Recommendation for review

Keep glow provisional. Neither wgpu backend improved memory or startup here. Avoid reducing font quality to chase a small part of the baseline. If further renderer work is approved, first run a disposable build of the full M1 editor on software with the existing palettes, font fallback and native integration. Test high DPI, dark mode, IME, accessibility, clipboard, dialogs, sustained CPU use and large-response scrolling on Windows, Linux and macOS. Check the dependency's maintenance and licensing before adoption. Require a repeated full-app result below 30 MiB and acceptable launch and interaction behavior before choosing a replacement. No production renderer change or M1b work was made.
