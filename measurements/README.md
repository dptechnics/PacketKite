[M2f window Logbook, HAR, privacy, native workflows and resource measurements](LOGBOOK.md)

[M2e.1 completion, native input, persistence and controlled transfer comparison](BODIES_1_FINAL.md)

[M2e.1 editing memory, byte selection, structured inspection and retention](BODIES_1.md)

[M2e request bodies, response viewers and large transfers](BODIES.md)

[M2d TLS, client identities, post-quantum diagnostics and long-run memory](TLS.md)

[M2c authentication, variables, cookies, privacy and Windows results](ACCESS.md)

[M2b session, editor, startup and memory results](SESSION.md)

[M2a organization, transfer and memory results](EDITING.md)

[M1b Windows workspace measurements and images](WORKSPACE.md)

# M0 and M1 Windows review · 18 December 2026

[Launch](screenshots/launch-1280-light-1.png) · [Collection and response](screenshots/populated-1280-light-1.png) · [Conflict alongside HTTP 200](screenshots/conflict-1024-dark-1.25.png)

## Release results

| Measurement | Before styling | After styling |
|---|---:|---:|
| First run, focus / second frame (ms) | 267.6 / 522.3 | 274.2 / 533.4 |
| 20 warm starts, focus median / p95 (ms) | 262.8 / 297.6 | 249.1 / 285.6 |
| 20 warm starts, second frame median / p95 (ms) | 511.3 / 565.6 | 504.0 / 542.9 |
| Private working set, MiB | 53.07 | 58.46 |
| Total working set, MiB | 119.09 | 124.60 |
| Private committed memory, MiB | 146.54 | 151.48 |
| Idle CPU over 60 s, % of one core | 0.078 | 0.130 |
| Empty eframe window, private working set, MiB | 66.23 | 57.50 |
| Single label, private working set, MiB | 53.52 | 57.73 |

Normal executable 19,130,880 bytes (18.24 MiB), SHA-256 `8DE9BA544158616EA91AFB320DCFBB056D714E912A8837AED9F1F5230F4E58AF`. Historical interrupted-session observations were 18.2 MiB, 528 ms to second frame, 54.6 MiB private working set and 0.16% of one core.

## Method and limits

Windows x64 build 26300, Core Ultra 7 155H, Intel Arc Pro Graphics 32.0.101.8804, NVIDIA RTX 500 Ada Generation Laptop GPU 32.0.15.9713, Sharing Monitor 11.28.49.440. Eframe 0.38.1 glow/OpenGL, 1280 × 800 client area, 100% scale, empty GET, no document. Rust 1.100.1 Windows GNU. No Git commit exists. The local release builds have [before hashes](before/build.txt) and [after hashes](after/build.txt). Review instrumentation was moved behind a feature before the baseline. The later scrolling test is test-only.

Time starts at entry to Rust main. The focus marker comes after the UI requests URL focus and egui reports a focused widget. A separate input test verifies immediate paste. Second frame is the next UI callback after the first frame. Neither marker includes OS launch overhead or measures physical display presentation. The first run of each series is excluded from warm statistics. A true cold start after reboot was not measured. Median uses the middle pair and p95 uses nearest rank. See [before launches](before/launch.csv) and [after launches](after/launch.csv).

One process per memory scenario per build. Windows PerfProc working sets sampled ten seconds after the second-frame marker. CPU is the change in process CPU seconds divided by elapsed time. The empty and label probes share runtime and window initialization. The pre-style empty probe did not exit on its timer and was ended after sampling. The remaining probes resumed from the label run. See [before counters](before/memory.txt) and [after counters](after/memory.txt).

**Memory remains above target.** The empty window already exceeded 50 MiB in both runs. The styled editor used 0.73 MiB more private working set than the styled single-label probe in these samples. Graphics modules from both Intel and NVIDIA were loaded in the earlier process. Module sizes are not private allocation measurements. The 5.39 MiB before/after increase cannot be attributed to fonts alone. Empty-window variation was larger than that increase. The controls include default font setup, and the styled controls also load two Segoe faces. They do not isolate atlas costs exactly. Keep glow provisional. Next compare repeated samples on an integrated-only machine and use a graphics memory profiler before changing backends. No helper application is required. System compositor and driver processes were not profiled.

## Verification

The optional review build captures only PacketKite's client framebuffer. The launch probe simulates focus internally. The populated probe opens a disposable 2,687-byte fixture template, substitutes the loopback port, selects List devices and sends the edited header. The conflict probe changes the copy externally. No system input or external test endpoint is involved.

Captured both themes at logical 1280 × 832 and 1024 × 700 with egui scale factors 1, 1.25 and 1.5. [Dimensions and Send position](after/layout.txt) were checked for all twelve populated frames. Visual spot checks included light launch and populated, dark narrow at 150%, and dark narrow conflict at 125%. This does not test native monitor transitions, OS theme switching, physical keyboard input or system clipboard integration. No physical cold start, 100 MiB peak process memory, cancellation p95, macOS or Linux measurement was made.

To repeat on Windows, build with `cargo build --release --locked --features review`. Run `./tools/measure.ps1 rerun` with a fresh label and `./tools/capture.ps1`. Rebuild with `cargo build --release --locked` to restore the normal binary. Keep local measurements separate from release packaging.
