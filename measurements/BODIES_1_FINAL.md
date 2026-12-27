# PacketKite M2e.1 final review | Windows x64

This pass starts at `4bb5bb2` on `feature/m2e-body-editors-response-viewers`. See [the original M2e measurements](BODIES.md) and [the first M2e.1 investigation](BODIES_1.md). Master remains at M2d. The accepted memory architecture, renderer, CBOR notation subset, networking stack and dependency choices stand. The former 40% memory target has been retired.

## Review outcomes

| Review item | Finding | Status |
|---|---|---|
| Request source selection | Absolute UTF-8 endpoints, page-spanning replacement, keyboard navigation and delta history | Implemented, native interaction coverage partial |
| Raw, formatted and Hex selections | Logical ranges, viewport-driven drag and page transfer, bounded copy and streamed original-byte export | Implemented, drag and reversal coverage partial |
| Dense JSON | 27.309 to 2.406 ms median editor time in release review windows | Verified |
| Search | Unicode lowercase, original offsets, bounded counts, local highlights and decoded JSON navigation | Partial, see limits below |
| Persistence | Oversize warnings, explicit text export, retain drafts on failure, prioritize drafts over previews | Implemented, size and failure boundaries tested |
| Streaming | Historical download and file-upload medians close under the same method. New privacy scan adds work | Verified with remaining performance cost |
| Filesystem | Real sharing, write, cancellation and destination races plus injected failures | Partial environment coverage |
| Download crash cleanup | Exclusive Windows delete-on-close stage, no restart sweep | Verified on local Windows filesystem |
| Sensitive responses | Detect known context before spooling and release the spool on late markers | Verified subset, heuristic |
| Desktop workflows | Production and review builds tested separately | Partial |
| Footprint and startup | Multiple windows, warm launches and idle CPU sampled | Verified on Windows |
| Further allocator work, first-launch diagnosis, CBOR extensions, deterministic encoding, isolated Postman import, other OS and high DPI | Carry forward per review | Deferred |

## Editing and navigation

The [selection helper](../src/desktop/selection.rs) stores a fixed anchor and a moving caret. The request editor slices a UTF-8 aligned page, using byte positions for replacements and converting only local cursor positions to character indices. JSON, XML, text and the GraphQL query use this code. GraphQL variables remain a separate multiline widget. Shift extends a range. Command or Ctrl with Home and End jumps to document edges. Navigation, Select All and drawing a range do not duplicate the whole document. A length-changing edit can still move the suffix of a contiguous string.

Copy and cut operate on the full range. Over-budget cuts are refused before changing the source. Text copy has a 4 MiB selection budget. Export text writes the unresolved text to a new file without marking the request saved. Hex copies at most 256 KiB of input as pairs or escapes. Raw copy accepts 1 MiB of input. Save selected bytes streams original retained bytes. Save display writes the formatted representation. The formatted clipboard is limited to 1 MiB. A range that splits a scalar may require adjustment for text copy.

For a pointer held beyond the viewport, each active frame advances the scroll offset by up to 48 points per axis. At the edge the adjacent page takes over. The anchor stays absolute. Releasing the button stops the drag. No timer runs solely to check for dragging. Raw uses scalar boundaries mapped to original UTF-8 or UTF-16 bytes. Hex uses byte indices. All response views remain read-only. The page indicator and navigation buttons remain available. Line navigation is based on logical lines. Visual wrapped rows and very long lines can behave differently. Pointer capture during async page changes and native drag reversal have limited verification.

Editor tests cover a reversed selection spanning 54,000 bytes of emoji and CRLF, cut, paste, undo, redo, Shift navigation across a UTF-8 boundary and document-edge selection. Existing coverage includes UTF-16 surrogate boundaries, Hex commands, preserved source, snapshot isolation and stale jobs. [Request selection](bodies-1-final/body-request-range.png) shows a 48,988-byte range. [Response selection](bodies-1-final/body-selection.png) shows 50,000 bytes.

## Dense layout investigation

The original page highlighter alternated colors per token. On a long line of small numbers this created 16,383 layout sections. The expensive operation was shaping that fragmented line. The final scheme retains syntax colors until about 384 sections, then uses ordinary foreground for the rest of that page. Selection and search backgrounds still apply. The limit concerns syntax alone. It does not truncate text or impose a document size limit. Each draw rebuilds the active page, so changes to quotes and escapes invalidate its coloring. Lexical state from a previous page is not propagated. Very repetitive highlighted hits can still create many background sections.

[Profile samples](bodies-1-final/layout.csv) are optimized egui runs through the actual highlighter, first iteration excluded, 21 varied samples per pattern. The timer splits section generation from the font layout call. These are isolated microbenchmarks using repeated token patterns, including incomplete fragments. The earlier series overlapped other compilation. Use the independent desktop comparison for actual editor performance.

| Case ID and pattern | Median sections before → after | Section generation µs before → after | Font layout µs before → after |
|---|---:|---:|---:|
| 0 Long plain run | 1 → 1 | 170 → 93 | 3193 → 1792 |
| 1 Short array values | 16383 → 385 | 1450 → 143 | 32861 → 2234 |
| 2 Short properties | 5460 → 385 | 620 → 130 | 11006 → 2357 |
| 3 Nested delimiters | 2 → 2 | 98 → 93 | 1811 → 1833 |
| 4 Values on separate lines | 10921 → 385 | 1086 → 136 | 1566 → 941 |
| 5 Escapes | 3641 → 385 | 418 → 127 | 15652 → 2256 |
| 6 Variable templates | 5461 → 386 | 974 → 131 | 24471 → 2171 |
| 7 Unicode strings | 3276 → 385 | 742 → 213 | 15861 → 1963 |

[Desktop process samples](bodies-1-final/desktop.csv) and [editor timings](bodies-1-final/edits.csv) cover 1280 × 800 optimized software review windows. Median and nearest-rank p95 use steps 4–24. The editor timer includes page interaction, layout, buffer change and history. It excludes publication and scanout. Input, glyph generation, line indexing, selection painting, validation and publication were not separately isolated. Each scene is a synthetic temporary draft. The 50 MiB measurement does not establish save or restoration support.

| Desktop document | Prior median ms | New median / p95 ms | Peak / last private commit MiB |
|---|---:|---:|---:|
| [JSON 1 MiB](bodies-1-final/body-edit-json1.png) | 1.786 | 1.781 / 2.338 | 24.80 / 21.31 |
| [JSON 10 MiB](bodies-1-final/body-edit-json10.png) | 1.962 | 1.782 / 2.573 | 82.32 / 30.21 |
| [JSON 50 MiB](bodies-1-final/body-edit-json50.png) | 2.050 | 1.709 / 2.247 | 214.47 / 70.48 |
| [Dense array](bodies-1-final/body-edit-many.png) | 27.309 | 2.406 / 2.962 | 25.56 / 25.56 |

The 10 MiB peak in this capture exceeded the earlier 52.55 MiB. Settled commit remained close to the prior value. The later warning check skips unopened lazy source snapshots. No new allocator project or manual working-set trimming was undertaken.

## Search

[Literal scanner](../src/body/search.rs) reads 64 KiB windows with bounded overlap. The folded form and source-offset map live only for that window. Counts keep the first, last and desired non-overlapping hit. The response worker checks cancellation between windows. A new search discards the old receiver. A complete count precedes navigation. Request text counting is synchronous. The limit is 8,192 query bytes. Exact binary matches use original bytes.

The Unicode tests include accented Latin, Dutch, German, French, Greek, Cyrillic, emoji neighbors, combining marks, length-changing lowercase and a 64 KiB split. Whole-word mode includes letters, numbers, underscores and several combining ranges. Lowercase conversion does not implement full Unicode case folding, grapheme segmentation or canonical normalization. Raw search operates on retained entity bytes. UTF-16 rendering does not imply UTF-16-aware Find.

[Visible Unicode hits](bodies-1-final/body-unicode.png) show the selected result and other local hits. Request source considers overlap outside the active page. Raw and Hex response highlights are local to loaded bytes and can omit the inactive portion of a crossing hit. The logical selected match spans the full result. The request Hex finder retains its simpler forward search. Replace all remains explicitly case-sensitive.

[JSON structured search](bodies-1-final/body-structured.png) walks keys and decoded scalar values on a worker, opening traversed levels and revealing the match. The existing 4,096-child, 8,192-visible-node, key and path safeguards still apply. XML and CBOR search includes compact labels and leaf content, with hex input for byte strings. XML text uses lexical spelling. Split inspection keeps [CBOR and Hex](bodies-1-final/body-linked.png) synchronized. A decoded view can use a different offset space from the original encoded response.

## Persistence and closing

| Resource or operation | Effective limit | Behavior |
|---|---|---|
| Temporary text body | No general editing cap | Contiguous UTF-8 string limited by available memory. Export text is independent of collection save. |
| Embedded bytes | File load 4 MiB, interactive insert and paste check 16 MiB | Use approved file streaming above these limits. Embedded JSON representation can be larger than input. |
| Replace all exact | Conservative 16 MiB check | Rejects an over-budget projection before modifying the source. |
| Request within a collection | Remaining space in 32 MiB UTF-8 collection | Count includes metadata, escapes and other requests. There is no separate guaranteed 32 MiB body allowance. |
| Explicit Save, Save As, first save and save-on-send | Same 32 MiB collection source ceiling | Refuse an oversized result. Dispatch is independent of persistence. Save As materializes the same source patch before publication. |
| Normal session | 16 MiB for the combined JSON manifest | Includes escaped temporary requests, links, layout and metadata. Closed auxiliary windows can contribute drafts. Saved collections restore by reference. |
| Received data | 512 KiB per preview, 8 MiB live preview pool, 512 MiB session preview ceiling | Larger responses need explicit export. Protected responses restore status only. When metadata or preview totals overflow, drop replaceable previews before refusing the draft manifest. |
| History | Text 256 edits or 4 MiB, bytes 128 edits or 1 MiB | Oldest deltas evicted. An oversized delta can clear history. No persistence of undo. |

The editor warns on obviously oversized temporary bodies. A background size check counts serialized bytes after a 600 ms editing pause, without retaining a second serialization buffer. The estimate excludes optional response metadata and other processes. The authoritative check runs during normal window close. If it fails the window remains open and offers Cancel, Retry and an explicit quit without saving. Direct tab close retains Save Request, Discard and Cancel. A failed collection write keeps the dirty draft, last committed file and ability to send. No automatic crash recovery was added.

[Oversized draft](bodies-1-final/body-oversized.png) and [failed session write](bodies-1-final/body-save-failure.png) show the warning and recovery choices. The session test uses synthetic URL padding to exercise serialized lengths of 16 MiB minus one, exactly 16 MiB, plus one and 50 MiB. The smaller two restored and the larger two left the exact-limit manifest readable. The review scene uses an actual oversized text body. A collection copy padded to 32 MiB minus one and exactly 32 MiB opened successfully. 32 MiB plus one and 50 MiB were refused. Growing an exact-limit collection failed and preserved every original byte. The automatic, explicit and structural entry points share guards. Size combinations for every UI command were not individually exercised.

## Controlled transfer comparison

[Raw trials](bodies-1-final/transfers.csv) and [distribution, throughput, memory and CPU](bodies-1-final/distribution.csv). Isolated tracked source archives of `de201d2`, `4bb5bb2` and `45cb706` were compiled with the same locked release configuration, default software features and one common probe. The latter is the completion transport revision. Later changes were desktop code, documentation and tests. The archive builds suppress unrelated binary targets. The same combined client and loopback server use the system temporary volume. Every operation ran once for warm-up and ten measured times per version. Version order rotates each round. The Windows sampler requests 2 ms intervals. CPU and memory are process totals including the fixture and accumulate from each transfer start through its marker plus 5 ms. Search and export inherit the download peak. Settled samples follow response drop and 80 ms. Timing p95 is the maximum for ten samples using nearest rank.

| Operation | M2e median ms | Initial M2e.1 median ms | Completion median ms | Completion min–p95 ms | MiB/s | Maximum private WS / commit MiB |
|---|---:|---:|---:|---:|---:|---:|
| 100 MiB download | 88.403 | 86.654 | 107.712 | 96.870–182.946 | 928.4 | 3.51 / 6.85 |
| 100 MiB file upload | 140.302 | 137.532 | 136.654 | 117.369–209.622 | 731.8 | 1.77 / 4.94 |
| 100 MiB multipart | 150.245 | 164.060 | 185.222 | 141.849–312.390 | 539.9 | 1.90 / 4.92 |
| 1 GiB file upload | 975.891 | 967.884 | 1019.841 | 921.161–1296.107 | 1004.1 | 2.12 / 4.98 |
| 100 MiB direct | 86.425 | 91.119 | 87.930 | 81.126–145.761 | 1137.3 | 3.98 / 6.72 |
| 100 MiB absent-byte search | 39.427 | 49.198 | 42.835 | 29.572–61.296 | 2334.5 | 3.51 / 6.85 |
| 100 MiB export | 69.885 | 71.477 | 71.072 | 67.064–74.230 | 1407.0 | 3.51 / 6.85 |

The historical slowdown in retained downloads and plain file uploads did not reproduce between the two historical builds. Completion retained downloads took 21.058 ms longer than initial M2e.1. The privacy scan now covers the entire unprotected stream, including markers split between frames. The original cloned prefix was removed. [Separate scan timings](bodies-1-final/markers.csv) across 100 MiB of 64 KiB blocks measured 37.667 ms for zero-filled blocks and 34.083 ms for repeated ASCII after warm-up. These costs can overlap transport and disk work. Direct download skips the automatic spool and preserves its median. Multipart showed a 21.162 ms median increase versus initial M2e.1 with a wide range. The upload generator, chunking, framing, metadata checks, notifications and file authorization are unchanged. This test runs without UI traffic. There is no demonstrated single cause for the multipart variation. Throughput parity is not claimed. The search timing uses the common absent-byte probe, separate from Unicode counted search.

## Failure and privacy evidence

On Windows an exclusive create-new handle is opened in the selected directory with delete-on-close and no sharing. The temporary path wrapper has cleanup disabled. After the last byte and successful flush the worker creates a non-overwriting hard link while retaining the exclusive handle, with no detached final publication task. Closing the handle releases the staging name even on process termination. The completed link remains. Windows destinations without hard-link support can fail at publication after the transfer. No request is retried. Other platforms retain named temporary publication and can leave an orphan after a crash. No restart scan, ownership registry or sensitive path log exists. The destination directory and local filesystem remain trust boundaries.

| Scenario | Evidence |
|---|---|
| Windows termination near completion | Owned child killed after client progress reached at least 95% while server withheld the last byte. Temporary folder empty after process exit. |
| Cancellation, short response and retry | Real loopback cancellation and truncation left no final or staging file. A successful direct download matched the expected byte sequence. |
| Destination appeared during transfer | A real existing file survived publication failure unchanged. Removing the synthetic conflict allowed a fresh explicit attempt to succeed. |
| Spool failure | Real write to a read-only handle failed. A test-only byte threshold simulated capacity exhaustion. Partial export was refused. New reservations succeeded. |
| Direct failure | Test-only storage-full branch after partial writes, and interrupted network input. No partial publication. |
| Collection and session | Injected storage-full, permission and interruption failures. Collection staging received 64 bytes before failure. Original files survived. Existing read-only and retry coverage passed. |
| Quotas and integrity | Two complete 256 MiB retained responses consumed the shared 512 MiB. A third failed full retention. Dropping reservations allowed reuse. Direct 512 MiB and 1 GiB completed in 323.136 and 629.623 ms and passed complete readback. |

Actual physical exhaustion, disconnected drives, ACL revocation, every finalization instant, removal failures and malicious directory replacement were not reproduced. The design has no restart-time path deletion that can remove an unrelated replacement or another instance's file. Successful publication means flushed application writes. Power-loss durability is outside the measurement.

Known private request context disables automatic spooling. The review covered authorization, API keys, Digest, client identity, cookies, protected substitutions, ask-on-use values, sensitive query names and login paths across redirects. Sensitive headers and recognized response markers suppress previous-response contents. A late synthetic password marker after 768 KiB caused the live spool to be dropped. A canary was absent from debug output. The earlier substitution canary also checks serialization and wire-only resolution. Existing tests exercise authentication, TLS, redirects and private session restore. There was no separate filesystem canary run for every authentication combination. Earlier bytes can reach temporary storage before a later indicator appears. Unrecognized or encoded secrets may escape detection. Explicit downloads and exports can contain secrets. Protect literal drafts, destination folders and clipboard contents.

[Partial preview](bodies-1-final/body-partial.png) · [Direct transfer in progress](bodies-1-final/body-progress.png) · [Interrupted download](bodies-1-final/body-failure.png)

## Desktop and release verification

[Native driver](../tools/native_body_windows.py) created a private desktop and disposable session, then posted Windows mouse and keyboard messages to the normal software release window. It opened the request body, edited JSON, clicked Undo, Redo and Format, sent to loopback, closed, relaunched and sent again. Server assertions checked each POST against expected bytes. The separately seeded long request exercised a four-page drag. The window showed a 55,997-byte selection on the last page. Moving back before release shortened that range. Replacing it with a space produced 6,827 bytes at the server. The first attempt exposed loss of focus during page transfer. Restoring editor focus through release and removing blank rows fixed the test. The complete sequence passed again. The automated egui test now takes its press position from the actual rendered source field.

[Native drag](bodies-1-final/native-drag.png) · [Native edited body and response](bodies-1-final/native-typed.png) · [Native formatted POST](bodies-1-final/native-send.png)

These three images are client-area captures of the production application. The other fourteen images are real optimized review-build captures with synthetic scenes, including scripted drafts, range endpoints and modes. The progress scene pauses a direct download. The failure scene sends a short body. The session failure uses a normal quit attempt with a large temporary body. Review captures and timings preceded the final native focus fix and the preview fallback. See [viewer timings](bodies-1-final/panel.csv). No human manual run is claimed.

The README loopback check returned 200 with 79 bytes, 404 with 82 bytes and 200 with 104,857,600 bytes. The delayed endpoint timed out after two seconds as expected. The separate production workspace smoke ran synthetic collection and directory opens, command forwarding, multiple windows and closes. Automated integration tests cover edits to collections, wire payloads, upload approvals, binary/CBOR, cancel, storage and save/reopen. Native clipboard contents were left alone. End-to-end native pickers, clipboard, all shortcuts, interactive binary inspection, drag reversal across every viewer, context menus, focus order, every layout and both themes were not verified in this pass. The native script depends on 1280 × 800 coordinates and light-theme pixels. Intermediate reruns missed clicks on the hidden desktop. The driver now checks the selected tab, template byte count and local HTTP observations before advancing. It can repeat an unobserved synthetic click on this disposable server. The final rebuilt executable passed the sequence. It exercises Windows messages rather than a physical keyboard.

### Startup, residency and idle

[Startup](bodies-1-final/startup.csv) uses the first launch plus 20 warm launches per case. Empty first launch took 49.246 ms, warm median 42.379 ms and p95 53.313 ms. For four restored tabs the editor median / p95 was 58.927 / 63.258 ms and usable median / p95 was 72.325 / 75.445 ms. All 42 launches recorded zero credential lookups.

[Memory](bodies-1-final/memory.csv) shows median private working set from three trials with 1280 × 800 software windows and synthetic 2 MiB collections of 1,000 requests.

| Windows | Prior private WS MiB | Completion private WS MiB | Completion private commit MiB |
|---|---:|---:|---:|
| One empty | 9.848 | 9.781 | 12.941 |
| One collection | 15.367 | 15.266 | 18.523 |
| Three empty | 19.727 | 19.609 | 22.777 |
| Five empty | 29.258 | 29.297 | 32.594 |
| Five shared | 35.105 | 35.238 | 38.652 |
| Five distinct | 55.770 | 55.461 | 59.551 |

After unloading, private WS was 11.289 MiB for shared and 12.902 MiB for distinct. [Idle](bodies-1-final/idle.csv) recorded 0.03125 CPU seconds over 60 seconds, about 0.052% of one core. This was an empty window. The production process measurements preceded the final drag-focus correction. They do not measure an idle selection in every viewer. No new dependencies or lock changes. The final default software binary is `target/release/packetkite.exe` at 27,926,016 bytes, up 214,016 bytes (0.77%) from 27,712,000.

### Regression results

| Check | Result |
|---|---|
| Rustfmt, Clippy all targets with warnings denied | Passed on software and Glow, additional review lint passed |
| Locked debug suites | 130 software and 129 Glow passed |
| Optimized integration suite | 31 passed across bodies, payloads, retention and TLS |
| Standalone large payloads and shared quota | Passed |
| Locked release builds | Software and Glow passed. Default software restored. |
| Offline Postman v2.1 | 44 accepted, 3 malformed controls rejected. All 44 parsed with PowerShell. |

The full suites added 11 enabled cases each. Four library cases cover search, spool failure, collection limits and direct failure/races. Five desktop cases cover logical movement, drag, range events, structured navigation and session limits. Two retention cases cover Windows termination and late secrets/direct integrity, explaining the optimized increase from 29 to 31. Seven opt-in tests are skipped per normal suite, including two new profiling probes. The timing probes, large transfers and quota were run separately. The previous ownership investigation and live credential test were not repeated.

Coverage includes the wire authentication and collision matrix, cookie scope and jar isolation, protected redirect blocking, Digest replay restrictions, client identities and connection pools, synthetic vault failures, body substitution canaries, interrupted retention and private session restoration. At runtime a private reply still has a bounded in-memory preview. Its session metadata omits headers and handshake evidence and its persisted body length is zero. No real vault item was touched in this pass.

The checker read 38 newly exported body, persistence, authentication and TLS outputs, four unchanged reference fixtures and two retained M2a outputs. Controls omitted info or item or supplied a scalar request. Postman itself was deferred. No external runtime validator, download or production credential was needed.

### Reproduction

Use an isolated checkout with the cached toolchain. The evidence tools write CSVs and images, so use a separate checkout when preserving earlier results.

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --all-targets --no-default-features --features glow -- -D warnings
cargo test --locked
cargo test --locked --no-default-features --features glow
cargo test --release --locked --test retention --test bodies --test payloads --test tls -- --nocapture
cargo test --release --locked --test retention -- --ignored --nocapture
cargo test --release --locked --test payloads -- --ignored --nocapture
cargo test --release --locked --lib marker_cost -- --ignored --nocapture
$env:KITE_PROFILE='yes'
cargo test --release --locked --bin packetkite profile_layout -- --ignored --nocapture
Remove-Item Env:KITE_PROFILE
python -B tools/build_compare.py de201d2 4bb5bb2 45cb706
python -B tools/transfer_compare.py de201d2 4bb5bb2 45cb706
python -B tools/body_inputs.py
cargo build --release --locked --no-default-features --features glow
cargo build --release --locked --features review
New-Item -ItemType Directory -Force .local/m2e-final
Copy-Item target/release/packetkite.exe,target/release/kite.exe .local/m2e-final
cargo build --release --locked
python -B -X utf8 tools/session_windows.py --final --capture
python -B -X utf8 tools/session_windows.py --final
python -B -X utf8 tools/workspace_windows.py --measure
python -B -X utf8 tools/workspace_windows.py --idle
python -B -X utf8 tools/native_body_windows.py
```

For the common probe use the three exact short hashes above. The first optimized comparison attempt shared Cargo artifacts with the root build and failed to replace a running executable. The working version isolates the comparison target directory and omits unrelated executables. The earlier running application was left alone. All test scripts use synthetic requests.

The native script saves temporary BMPs in .local. The displayed captures were losslessly converted to PNG. Workspace CSVs come from .local/workspace. For offline validation use fresh export destinations per the [M2e instructions](BODIES.md). The distribution excludes trial zero. The profiling comparison used the same test before and after the syntax fallback.

### Remaining limitations by impact

1. **High for affected destinations.** Direct download requires hard-link support on Windows. Unsupported publication can fail at the end of the transfer. No automatic replay. On other platforms an interrupted named stage may remain. Sensitive-marker detection is heuristic.
2. **Medium.** Exact raw/Hex visible highlighting across page boundaries, full Unicode normalization, synchronous request search, wrapped navigation and native interaction coverage remain partial. The streaming comparison shows increased retained-download and multipart medians.
3. **Lower or deferred.** Dense-page fallback simplifies syntax. Cold-start cause, additional CBOR encodings, Postman desktop, other OS, high DPI and further allocator work are deferred. No M2f work was started.
