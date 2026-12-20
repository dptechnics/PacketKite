# M2a collection editing review · Windows x64 · 20 December 2026

## Release captures

These are PacketKite client surfaces rendered by the software release build
with the review feature. The probes use disposable files. Native system
dialog contents are outside the client framebuffer.

| Operation | Capture |
| --- | --- |
| New collection with filename-derived name selected | [Creation](editing/create.png) |
| Save an unassigned draft | [Save Request](editing/save.png) |
| Save under Lab / Devices | [Nested destination](editing/folder.png) |
| Collection commands | [Context menu](editing/menu.png) |
| Moving Devices inside Telemetry | [Drag target](editing/drag.png) |
| Two collections named REST API | [Directory suffixes](editing/hints.png) |
| Delete a subtree with open tabs and a dirty request | [Confirmation](editing/delete.png) |
| A valid external replacement during editing | [Protected local edit](editing/external.png) |
| Save As alongside Reload and Overwrite | [Recovery actions](editing/recover.png) |
| Expanded collections in dark mode | [Dark workspace](editing/dark.png) |

Windows New Collection and Save As each opened a 944 × 561 native chooser
on an isolated desktop. Closing each dialog left the disposable directory
and Global index empty. The creation capture shows the state after the
worker created a file. The recovery capture shows the action before the
native chooser. Neither capture includes personal system locations.

## Private working set

The Windows software build ran on a private desktop with isolated profiles
and 1280 × 800 client surfaces using the M1b harness. Each generated file
is 2 MiB with 1,000 GET requests in 50 folders. Values are median MiB over
three trials after 800 ms settling. The [raw series](editing/memory.csv)
includes committed private bytes and total working set. The measurements
include the shared watcher. Final UI, cancellation, retry and validation refinements
followed this series.

| Scenario | M1b | M2a | Difference |
| --- | ---: | ---: | ---: |
| One empty window | 9.42 | 9.55 | +0.13 |
| One large collection | 14.65 | 15.07 | +0.42 |
| Five empty windows | 28.86 | 28.77 | −0.09 |
| Five windows sharing the file | 34.18 | 34.43 | +0.25 |

| Series | One | Three | Five | Back to one | Unload last collection |
| --- | ---: | ---: | ---: | ---: | ---: |
| Empty | 9.55 | 19.38 | 28.77 | 10.45 | — |
| Shared | 15.07 | 24.80 | 34.43 | 15.49 | 11.01 |
| Distinct | 14.83 | 34.36 | 54.34 | 17.59 | 12.52 |

One large collection adds about 5.53 MiB, inside the original 15 MiB
incremental target. Five shared views save 19.91 MiB compared with five
separate collections. The final software GUI executable is 20,214,272 bytes.

### Repeated open and unload

Each cycle kept an empty window alive, opened a new native window, expanded
the same large file, sampled after 250 ms, closed that window and sampled
again after 180 ms. The [100-cycle series](editing/cycles.csv) and
[follow-up with handle counts](editing/settled.csv) show a higher memory
floor and intermittent increases late in the runs.

For the follow-up, first-ten and last-ten medians were 20.66 and 23.69 MiB
loaded, and 11.13 and 15.53 MiB immediately after closing. The additional
two-second samples were 10.80 MiB on cycle 1, 11.78 on cycle 60, 15.50 on
70, 11.67 on 80, 15.73 on 90 and 11.78 on 100. Handles ranged from 214
to 216. Reusing the monitor and watching only relevant filenames did not
eliminate the variation. The final sample is 0.97 MiB above the first.
This does not prove a leak or exclude one. Profile retained heap allocations
and surface lifetimes in a longer run before closing this investigation.

## Release operation timings

[Raw microseconds](editing/operations.csv) come from the release organization
example. The fixture uses the same dimensions, method and description size
as the native harness. The example uses compact JSON padding. It measures
worker operations without GUI scheduling or repaint. Nearest-rank p95.

| Operation | Samples | Median ms | P95 ms |
| --- | ---: | ---: | ---: |
| Open and parse file | 100 | 7.097 | 8.324 |
| Search decoded names for Request 999 | 100 | 0.033 | 0.062 |
| Rename a folder and save | 20 | 23.934 | 32.668 |
| Move a folder between two large files | 20 | 59.361 | 75.105 |

Transfers alternate directions, restoring both 1,000-request counts after
every pair. Rename and transfer columns after cycle 20 have zero or blank
sentinels and are excluded. Search timing covers case-insensitive request
name matching. End-to-end time to the first interactive search result was
not measured. Sustained memory and the full 500 ms UI target remain open.

## Failure injection and regression results

| Condition | Observed outcome |
| --- | --- |
| Preparation, destination staging, source staging or destination replacement failure | Original files remained byte-identical. Both overlays survived. |
| Source replacement failure | Destination restored and both originals verified byte-for-byte. |
| Rollback failure | Source retained. Updated destination retained. Move incomplete reported. |
| Source changed before replacement | External source preserved. Destination kept the transferred copy. |
| Destination changed before source replacement or during rollback | External bytes preserved. Original source retained. Move incomplete reported. |
| Read-only deletion | Tree, shared draft and active job survived. Later save retained the subtree. |
| Repeated overwrite conflict | Newer external revision survived. Save As and explicit recreation were checked separately. |
| Concurrency | Existing scalar writes drained, newer draft edits survived and both windows followed the moved request. |

Other tests cover deep folder transfer, cycle prevention, repeated names,
Unicode paths, duplicate display hints, scalar rename fidelity, root and
nested inline creation, cancelled and failed first saves, clean reload,
deletion counts, removal and Local membership. The temporary-send test
observed two temporary calls, first save and one edited call. No extra
loopback request arrived. The README server independently returned 200,
404 and a large response, and its delayed client was cancelled.

Formatting, Clippy with warnings denied for both renderers with and without
review, and locked release builds succeeded. Software passed 43 tests.
Glow passed 42 and received a native launch and exit check. The independent
Python reader accepted the newly created and structurally edited documents.
It checks the emitted v2.1 subset. The official schema and external SDK were
unavailable offline. Full schema compliance is unverified.

## Reproduction

Run from the repository root with the documented toolchain.

```powershell
cargo build --release --locked
python -X utf8 tools/workspace_windows.py --measure
python -X utf8 tools/workspace_windows.py --cycles
cargo run --release --locked --features review --example organization
python tools/read_postman.py
```

The Windows harness writes under `.local/workspace`. The example writes
under `.local/m2a`. For screenshots build the release GUI with
`--features review` and set `KITE_PROBE` to `edit-` followed by the capture
basename. Start from the repository root with `.local` present.
Collect `.local/capture.png` before the next run. For chooser cancellation
use `native-create` or `native-save-as`. Restore the normal release build
after review.

Linux, macOS, interactive native file selection and overwrite on all
platforms, extended glow multi-window behavior, mixed-DPI dragging, real
removable-drive interruptions and power loss remain unverified. Automatic approval
review blocked external schema and reader downloads under the loopback-only rule. The
runtime has no dependency on those downloads or Node.
