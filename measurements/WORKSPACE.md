# M1b workspace review · Windows x64 · 19 December 2026

## Release captures

These are software-rendered client surfaces from the opt-in release review build.
Native title bars are outside the framebuffer. All files and responses are synthetic.

| Scenario | Evidence |
| --- | --- |
| Global list and nested folders | [Global](workspace/global.png) |
| Directory scan including an OpenAPI definition | [Local Directory](workspace/local.png) |
| Multiple requests and a temporary tab | [Tabs](workspace/tabs.png) |
| Two simultaneous native windows sharing the edited X-Device value | [First window](workspace/pair.png) and [second window](workspace/pair-second.png) |
| Missing file with retained path and recovery actions | [Missing](workspace/missing.png) |
| Request-specific confirmation with one other edit | [Close](workspace/close.png) |
| Dark theme and an actual loopback HTTP 200 | [Response](workspace/populated.png) |

## Working set

Windows x64, 1280 × 800 client pixels per native window. Medians of three
trials per row, in MiB of **private working set**. Each series starts a
new uninstrumented release process with an isolated profile. Commands open
additional native windows in that process. The launcher exits before sampling.
Wait 800 ms after each selected command. Each file has 50 folders with
20 GET requests each, padded with descriptions to exactly 2 MiB.
The collection cases show expanded trees with no HTTP exchanges.

| Case | One | Three | Five | Five minus one | Back to one | Last collection closed |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Empty | 9.42 | 19.22 | 28.86 | 19.44 | 10.14 | — |
| Same file | 14.65 | 24.48 | 34.18 | 19.53 | 15.26 | 10.91 |
| Different files | 14.65 | 33.86 | 53.01 | 38.36 | 16.09 | 11.42 |

The first large file adds 5.23 MiB against the empty median, within the
15 MiB incremental target. Four additional empty windows average 4.86 MiB
each. At five windows shared documents save 18.83 MiB relative to distinct
files. Closing four windows releases 18.72, 18.92 and 36.92 MiB respectively.
To unload the last document, open a fresh Global window and close its loaded
predecessor. Global retains its references. The resulting working sets
remain 1.49 and 2.00 MiB above fresh empty. The tests also check removal
from the document store. Working set alone cannot distinguish allocator
retention from other live state.

[Memory samples](workspace/memory.csv) include private committed bytes and
total working set. [Separate idle sample](workspace/idle.csv) measured
9.43 MiB private working set and 12.62 MiB private bytes ten seconds after
window discovery. GetProcessTimes registered 0.00 process CPU seconds over
the next minute, below the 0.5% single-core target at this timer resolution.
The idle process was separate from the window benchmark on the same host.

## M1a comparison

| Measurement | Approved M1a | M1b | Change |
| --- | ---: | ---: | ---: |
| One empty window | 9.17 MiB | 9.42 MiB | +0.25 MiB |
| Five empty windows | 36.02 MiB | 28.86 MiB | −7.16 MiB |
| URL focus, instrumented median | 16.23 ms | 16.29 ms | +0.06 ms |
| GUI release executable | 17.86 MiB | 18.79 MiB | +0.93 MiB |

The separate console launcher occupies 0.84 MiB. The M1a windows were
review probes. M1b windows above are opened by real commands. Treat the
differences as comparisons across builds and procedures.

[Instrumented timing](workspace/launch.csv) uses the release review probe
from Rust startup to egui URL focus. The first launch was 17.19 ms.
The next 20 had p95 19.74 ms by nearest rank and median second-frame time
32.74 ms. This probe bypasses election, settings and index restoration.
It excludes shell launch and display latency. The first sample has no
controlled cold OS cache. Full production cold launch, searchable latency,
loaded interaction p95 and peak download memory were not measured here.
The memory and timing run preceded the final aggregate preview limit,
which is inactive in these no-response scenarios.

## Reproduction and acceptance

From the repository root build with `cargo build --release --locked`.
Run `python -X utf8 tools/workspace_windows.py --measure` and independently
`python -X utf8 tools/workspace_windows.py --idle` with 64-bit Windows
Python. Output goes to `.local/workspace`. The test uses a private desktop,
disposable profiles and loopback URLs. It exercises five simultaneous
cold launches, equivalent Unicode paths with spaces, restore from minimized,
an invalid path, a relative file, normal activation, the current directory,
new windows, window closure and the persisted index. The test verifies
restoration and window counts. Foreground focus on an interactive desktop
still depends on the OS.

For captures build with `--features review` in release mode. Set
`KITE_PROBE` to global, local, tabs, pair, missing, close or populated,
and set `KITE_DARK=1` for populated. Run the GUI executable from the
repository root with an existing `.local` folder. Collect `.local/capture.png`
and, for pair, `.local/pair-second.png` before the next run. For timing use
`KITE_PROBE=once`, `KITE_TIMING=1` and an existing `.local/m1a` folder.
Read `.local/m1a/launch.txt` after each run. Rebuild without review for use.

Automated tests cover shared dirty state, immutable dispatch, independent
responses, delayed and failed writes, retry without retransmission, stale
revisions, Escape, clean and dirty close, native close veto, request discard,
whole-file save, Global ordering and identity, missing and relocated files,
Local lifetime, discovery, simultaneous launch and synchronized theme changes.
The README loopback server returned 200 and 404, streamed beyond 512 KiB
and accepted cancellation of the delayed client. Rust tests and a release
response capture exercise the client. A full hand-operated smoke pass,
real file-picker interaction, physical display changes, native clipboard
and IME, Linux, macOS and extended glow multi-window behavior remain unverified.

Body editing, folder rename, temporary first-save, WebSocket continuity
and full OpenAPI execution require later milestones. Current equivalents
use header and URL edits, a blocked write, HTTP on loopback and disposable
Postman files. Save As is a proposed recovery action and is absent. A
conflict retains the original external edit and the in-memory draft.
