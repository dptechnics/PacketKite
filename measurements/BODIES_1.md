# PacketKite M2e.1 | Windows x64 review

## Scope and assessment

Refinement of [M2e](BODIES.md) at `de201d2a9e08cd3ace228714c23ac04c03b498e6`, on the same feature branch. Local master remains M2d. The main wins are less memory retained during active editing, bounded text history, original-byte navigation and more precise ownership of session files. **The 40% peak reduction target was missed.** A repeat of the original combined synthetic benchmark still showed a high peak. Use the independent file and desktop data below to distinguish these costs.

No production dependency, Cargo.lock, license, reference fixture or design changes. The implementation uses the existing Rust, egui, Hyper, serde_json, minicbor, xml-rs and tempfile stack. See the [architecture](../ARCHITECTURE.md) for invariants and limits.

## Editing ownership investigation

The original test created a long JSON string, built a serialized body around it, retained a separate lazy source and opened another representation. Escaped text can involve a serde scratch allocation during parsing. The raw body path copied a string out of a JSON value, the desktop cache cloned an entire edited body on publication, and serialization cloned raw text into an intermediate value. The original model probe only replaced one equal-length byte in an existing String. It did not exercise the desktop publication path.

Raw body parsing now moves the owned string. Serialization borrows raw text in the serde map. The editor drops its identity reference, takes uniquely owned working storage and moves it back into the published snapshot. A shared version held by a send, sibling or save remains immutable. Tests check the allocation address and isolation. A shared copy can still be required. No rope or piece table was introduced. A String insertion can shift the suffix or grow capacity. A format or variable-resolution job may need both input and output, as can collection patch publication and session persistence.

The active text page retains a bounded layout, with egui undo cleared and application undo using UTF-8 deltas. History is capped at 256 changes or 4 MiB, Hex at 128 changes or 1 MiB. Oversized replacements can clear history. A 400-cycle Unicode undo/redo test, 1 MiB paste and multi-page byte deletion check reversibility. Whole-body replacement, formatting and incompatible mode changes still reset history. Compatible switches keep the source. There is no general conversion undo stack.

### Prebuilt file comparison

[Before](bodies-1/before.csv) and [after](bodies-1/after.csv) use the same prebuilt inputs with the old clone and new move publication models respectively. The optimized [probe](../tests/ownership.rs) reads the file, creates a lazy source, opens it, publishes 20 times, opens a second copy, optionally validates and formats JSON, serializes and closes. Each phase has a 45 ms dwell. The file generator runs in a separate process. Stable-size text replacements measure publication overhead. The Hex row republishes the buffer without mutating bytes. These are isolated costs. The 50 MiB rows bypass the 32 MiB collection source cap.

| Input | After 20 publications, commit before → after MiB | Full phase peak commit before → after MiB | 20 publications before → after µs |
|---|---:|---:|---:|
| 1 MiB JSON | 5.93 → 4.88 | 9.96 → 7.90 | 5784 → 52 |
| 10 MiB JSON | 34.00 → 22.92 | 84.12 → 63.01 | 36469 → 17 |
| 50 MiB JSON | 154.25 → 103.08 | 404.75 → 303.48 | 195675 → 9 |
| 10 MiB text | 34.00 → 22.92 | 84.12 → 63.02 | 36747 → 12 |
| 50 MiB text | 154.24 → 103.08 | 404.75 → 303.48 | 198266 → 14 |
| 10 MiB XML | 34.00 → 22.93 | 84.12 → 63.02 | 34074 → 14 |
| 500,001 JSON numbers | 6.75 → 4.80 | 13.29 → 9.60 | 7178 → 13 |
| 10 MiB Hex | 36.38 → 28.20 | 99.85 → 91.67 | 35336 → 14 |

The 10 MiB JSON peak fell by 25.1%. Active commit fell by 32.6%, including a baseline difference of about 1 MiB. The new JSON peak through opening alone was 42.96 MiB. Opening a second version and serializing while retaining the others drove the full peak higher. Peak and active costs differ significantly. No working set trimming was used.

### Independent operation phases

[Workflow samples](bodies-1/phases.csv) use a 10 MiB document unless specified. The size column identifies the overall workload. Times include any setup between markers. Peak is cumulative from BEGIN. The 10 MiB XML input exercised the limit and the 1 MiB input exercised parsing.

| Phase | ms | End private WS / commit MiB | Peak commit so far MiB |
|---|---:|---:|---:|
| Baseline | — | 0.832 / 3.168 | 3.168 |
| Generate XML | 8.817 | 10.836 / 13.191 | 13.191 |
| XML validation, 1 MiB | 12.884 | 2.848 / 6.199 | 13.191 |
| XML formatting, 1 MiB | 12.815 | 3.398 / 7.699 | 13.191 |
| Read and parse JSON body | 11.629 | 11.348 / 13.707 | 43.770 |
| Plan HTTP and bind loopback | 3.256 | 11.363 / 13.723 | 43.770 |
| Send and verify bytes | 13.293 | 10.965 / 13.789 | 43.770 |
| Open fixture copy and save body | 119.827 | 31.082 / 43.863 | 63.906 |
| Drop collection documents | 0.734 | 11.031 / 13.402 | 63.906 |
| Five reopen, format and drop cycles | 376.049 | 11.145 / 13.805 | 70.438 |
| Discover 2,048 references | 0.459 | 1.289 / 4.285 | 70.438 |
| Resolve into plan | 0.295 | 1.297 / 4.285 | 70.438 |
| Drop remaining drafts and plans | 0.023 | 1.297 / 4.285 | 70.438 |

An initial 16,384-reference probe correctly exceeded the 4,096 reference guard. The smaller successful case retained the guard. Process commit after close was 1.117 MiB above initial. These counters do not establish which pages are allocator retention or a leak. No allocator hooks were added. Renderer, individual allocator sites, session writes, undo and highlighting were not separately profiled.

### Desktop behavior

[Windows process measurements](bodies-1/desktop.csv) and [per-frame times](bodies-1/edits.csv) are from real 1280 × 800 release review windows. Each opens a prebuilt body as a temporary draft alongside the same small synthetic loopback response. A parent sampler requests measurements every 3 ms through the screenshot. Peak includes application, renderer, file opening, reply and review setup. Last is the final sample before capture, roughly one second into the scene. The review feature injects changes into the editor page before layout, with actual diff, undo storage and string replacement. It cannot measure physical key-to-screen latency. First editor time is process launch to observation of the editor timing marker, excluding scanout. Hex has no text timing marker.

| Case | First editor ms | Peak private WS / commit MiB | Last WS / commit MiB | First / middle / end page edit ms | Repeated median ms |
|---|---:|---:|---:|---:|---:|
| [JSON 1 MiB](bodies-1/body-edit-json1.png) | 76.23 | 21.34 / 24.65 | 17.55 / 21.45 | 1.694 / 1.974 / 1.577 | 1.786 |
| JSON 10 MiB | 70.76 | 37.92 / 52.55 | 25.10 / 29.96 | 2.187 / 1.804 / 2.485 | 1.962 |
| [JSON 50 MiB](bodies-1/body-edit-json50.png) | 132.50 | 155.31 / 214.25 | 66.48 / 70.57 | 2.018 / 4.223 / 5.717 | 2.050 |
| Text 10 MiB | 72.06 | 36.65 / 40.18 | 26.59 / 30.19 | 2.749 / 0.609 / 3.794 | 1.769 |
| Text 50 MiB | 111.44 | 116.81 / 120.07 | 66.50 / 69.87 | 1.772 / 1.633 / 4.380 | 1.770 |
| XML 10 MiB | 66.38 | 34.57 / 38.87 | 26.67 / 30.82 | 2.915 / 2.577 / 2.074 | 1.715 |
| Hex 10 MiB | — | 43.26 / 49.62 | 37.55 / 42.75 | — | — |
| Many JSON values | 100.28 | 24.94 / 28.67 | 22.87 / 27.45 | 35.051 / 35.415 / 1.114 | 27.309 |

Each text scene records an initial frame, three positional edits and 21 repeated first-page changes. Timings cover editor layout and history update, excluding publication and presentation. The many-value case has exceptionally dense syntax spans and remains visibly more expensive. A page is re-highlighted when drawn. Page line numbering counts the preceding source. There is no incremental lexical state cache. Temporary 50 MiB sources exceed the normal session manifest cap of 16 MiB and cannot be treated as persistable collections. A 100 MiB editable desktop draft was not exercised. Use file-backed transfer for that size.

[Viewer timings](bodies-1/panel.csv) include worker handoff from the first draw to the prepared response. Linked CBOR took 17.320 ms, XML tree 15.754 ms and a 5 MiB JSON tree 16.808 ms. Single samples exclude network and scanout.

## Capability and evidence matrix

| Request mode | Behavior | Limit or evidence |
|---|---|---|
| None / explicit empty | Dispatch semantics maintained | Existing wire tests |
| JSON | Validate, format, minify, UTF-8 changes, find and exact replace | [10 MiB source](bodies-1/body-edit-json10.png), [many values](bodies-1/body-edit-many.png) |
| Plain text | Paged editing and undo | [10 MiB](bodies-1/body-edit-text10.png), [50 MiB](bodies-1/body-edit-text50.png) |
| XML | Conservative whitespace handling and separate validation | [10 MiB edit](bodies-1/body-edit-xml10.png), 4 MiB parser cap |
| Form and multipart | Ordered and disabled fields, duplicate names, approved files | Existing wire and persistence tests |
| Binary file | Stream from authorized path, no silent replay | [File integrity tests](../tests/bodies.rs) |
| Hex | Absolute indices, input pairs, selection, overwrite, paste, delete, undo/redo | [10 MiB grid](bodies-1/body-edit-hex10.png) |
| GraphQL | Query, operation and JSON variables | Existing envelope behavior |
| CBOR | Diagnostic input, encode, token and linked tree inspection | [Composer](bodies-1/body-cbor.png) |

| Response mode | Behavior | Limit or evidence |
|---|---|---|
| Auto | Bounded view selection | 256 KiB automatic structured threshold |
| Raw | UTF-8 and UTF-16 scalar boundary mapping, byte range copy and export | [Word search with count](bodies-1/body-search.png) |
| Hex | Absolute byte selection, offset, Shift navigation and range export | [Large selection](bodies-1/body-selection.png), [cross-page](bodies-1/body-cross.png) |
| JSON | Pretty and lazy per-level tree | [5 MiB JSON tree](bodies-1/body-structured-large.png), explicit uncompressed Tree through 16 MiB |
| XML | Lexical fragments, attributes, namespace declarations, text, comments, CDATA and processing instructions | [Expanded XML](bodies-1/body-xml-tree.png) |
| CBOR | Tree and Tokens, split Hex and encoded spans | [Expanded](bodies-1/body-expanded.png), [linked](bodies-1/body-linked.png), [float](bodies-1/body-float.png), [byte string](bodies-1/body-byte-string.png), [nested](bodies-1/body-nested.png) |
| Image and decoded | Existing static raster and bounded gzip, zlib deflate and Brotli support | 4 MiB decoded cap |
| Retention | RAM, temporary, interrupted, direct or partial status and explicit range export | [Partial private response](bodies-1/body-partial.png), [Send and save original action](bodies-1/body-direct.png) |

Additional release captures show [side by side](bodies-1/body-side.png), [dark](bodies-1/body-dark.png), [1024 × 700](bodies-1/body-small.png) and [1600 × 950](bodies-1/body-wide.png). All 25 scenes use the optimized software review feature with synthetic drafts and separate controlled loopback replies. The harness selects modes, expands nodes, sets example ranges, supplies the search term and drives editor changes. The direct scene shows the action, not an OS dialog. Images are evidence of rendering. They do not establish an end-to-end manual interaction.

### Structured fidelity

The [index](../src/body/index.rs) stores original byte ranges, parent and subtree end. The CBOR walker consumes minicbor tokens, checks container lengths and map parity and accounts for break markers. Tag, key, value and chunk nodes are distinct. Ordering, repeated keys, indefinite strings, half/single/double representations and noncanonical widths survive viewing. Selecting a row marks its original encoded extent. A grid change finds the innermost containing node and reveals its ancestors. Cross-item selections can resolve to a common container or no single node. Tests cover a noncanonical integer, indefinite byte chunks, duplicate keys, tags, a half float, break bytes, invalid structure, truncated data, multiple roots and repeated reveal. The row list is virtualized. Indexing is eager within caps, with compact previews instead of complete string copies.

[Diagnostic input](../src/body/compose.rs) was reviewed against [RFC 8949 §8](https://www.rfc-editor.org/rfc/rfc8949.html#section-8), [RFC 8610 Appendix G](https://www.rfc-editor.org/rfc/rfc8610.html#appendix-G) and the [IETF diagnostic notation draft](https://datatracker.ietf.org/doc/draft-ietf-cbor-edn-literals/). It accepts decimal CBOR integers, JSON text escapes, hex byte strings, arrays, maps with arbitrary keys, duplicate keys, tags, booleans, null, undefined, simple values, floating point, infinities and NaN. Use `[_ 1, 2]`, `{_ 1: true}`, `(_ h'00', h'ff')` or `(_ "a", "b")` for indefinite forms. Comma-separated roots form a sequence. Unsupported features include explicit encoding-width suffixes, comments, registry extensions, base64 literals and deterministic encoding. Errors have byte positions. Newly composed floats use f64 and re-encoding can change widths, NaN payloads and ordering conventions. Original bytes remain authoritative until explicit replacement.

XML is validated with xml-rs before indexing. Namespace spellings and attributes use lexical source ranges. DTDs and entity declarations are rejected. The original fragment copy preserves spelling. The text action collects lexical text and CDATA, without general entity normalization. The tree requires UTF-8 XML. Raw remains available for other supported encodings. Tree and Hex in a compressed structured view refer to decoded bytes. Use the standalone Hex or Save original for the encoded entity.

### Navigation and search limits

Response Find scans retained bytes on a worker with 64 KiB windows and bounded overlap, up to 8,192 search bytes. It calculates non-overlapping counts and wraparound navigation without storing a hit list. Case folding is ASCII. Word mode treats non-ASCII bytes as word constituents. A term change discards the old receiver and requests cancellation. F3 and Shift+F3 navigate. Enter and Shift+Enter work in the field. Results wait for a complete count. Structured search finds compact CBOR and XML labels, expands ancestors and can miss text beyond the label preview. JSON uses original byte search, without property-only filtering or automatic JSON path expansion. There is no exhaustive visible-hit highlighting.

Raw and Hex use logical byte ranges. Page navigation, Shift-click and keyboard ranges avoid allocating a whole document. Clipboard caps are 1 MiB of Raw input and 256 KiB of Hex input. Saving a selected range streams it. Text ranges cutting through a scalar can produce a decoding error. Paging remains visible, including during dragging. Raw vertical arrow movement uses scalar steps. Continuous drag scrolling, Unicode word segmentation, per-line navigation and focus restoration across every boundary remain incomplete. The request text widget still uses page-local selection and clipboard behavior. Text Find counts synchronously in bounded windows. Replace all is explicitly exact. Hex request Find supports forward wrapped search with fewer options than response Find.


## Repeating the M2e workload

The [unchanged optimized payload test](../tests/payloads.rs) runs both endpoints in one process. Its [samples](bodies-1/payloads.csv) include synthetic generation and exclude the desktop. The Windows sampler requests 2 ms intervals. Peaks run from BEGIN through each marker plus 20 ms, so adjacent operations may overlap in the reported figures. Private working set measures resident private pages and private commit includes nonresident committed memory. Neither gives live heap by allocation site. Sampling can miss transient peaks.

| Editable JSON | M2e peak commit MiB | M2e.1 peak commit MiB |
|---|---:|---:|
| 1 KiB | 3.742 | 3.742 |
| 100 KiB | 5.156 | 5.211 |
| 1 MiB | 14.203 | 14.258 |
| 10 MiB | 95.359 | 95.414 |

The 10 MiB case reached 85.395 MiB through open and 95.414 through pretty printing. Repeats reached 95.613 and 95.406 MiB. The generator, serialized source, editable text and transformation buffers still dominate this workload. Removing the desktop publication copy cannot reduce this particular measurement. The measured result does not support a claim of a general 40% improvement. Further work should isolate generation and formatting allocations before changing the underlying text representation.

### Loopback streaming

Times are milliseconds. Memory is MiB from the first M2e.1 run. See [repeat one](bodies-1/repeat1.csv) and [repeat two](bodies-1/repeat2.csv).

| Transfer | M2e | M2e.1 | Repeat 1 | Repeat 2 | Peak private WS | Peak commit M2e → M2e.1 |
|---|---:|---:|---:|---:|---:|---:|
| Download 100 MiB | 90.50 | 145.487 | 122.216 | 113.684 | 3.145 | 5.863 → 6.363 |
| File upload 100 MiB | 121.98 | 144.553 | 187.663 | 143.980 | 1.648 | 4.184 → 4.223 |
| Multipart 100 MiB | 185.01 | 160.745 | 187.826 | 175.892 | 1.773 | 5.113 → 5.207 |
| File upload 1 GiB | 1039.16 | 976.516 | 1043.421 | 932.984 | 1.777 | 5.156 → 5.211 |

Streaming memory stayed bounded. All three 100 MiB downloads and single-file uploads were slower than the historical sample. The new spill check copies a bounded prefix. The data cannot attribute the timing difference to that check or establish throughput parity. A controlled comparison with interleaved old and new binaries is still needed.

First preview was available at 5.753 ms. Download ended at 3.984 MiB commit and the close sample was 4.148 MiB. The older absent-term scan took 61.561 ms, distinct from counted Find. Export took 85.105 ms. Replacing a 1 MiB response 100 times took 510.572 ms, from 6.000 to 7.238 MiB commit with an 8.941 MiB peak. Parse cancellation took 727 µs. The final optimized test run observed 273 µs download and 242 µs upload cancellation.

## Retention and security checks

[Integration tests](../tests/retention.rs) compare bytes against a deterministic repeating sequence. Full export and range 16,383 through 65,538 inclusive passed at 512 KiB, chunked 512 KiB + 1, unknown-length 4 MiB and 4 MiB + 1. Range export honored cancellation. A short transfer and cancellation after at least 95% of an 8 MiB + 1 transfer left no published or staging file. The server withheld the last byte for the cancellation test. Requiring every preceding byte to be visible before cancellation proved unreliable due to buffering.

Two retained 256 MiB responses passed full verification and occupied the 512 MiB shared budget together. A third 1 MiB response was partial and full export failed. After release, 256 MiB + 1 retained only the 512 KiB preview and a subsequent 1 MiB response succeeded. Direct downloads of 512 MiB and 1 GiB took 270.108 and 547.724 ms. Both passed full readback after timing. These measurements include local filesystem caching.

On Windows the locked tempfile implementation uses exclusive creation, zero sharing and delete-on-close for anonymous files. The [termination probe](../tools/spool_windows.py) found one spool in a dedicated temporary directory, observed denial of a second read and verified disappearance after terminating the owned child. The separate synthetic named input survived until directory cleanup. Named direct-download staging inherits folder permissions and may survive a crash. No broad startup deletion is attempted. Session preview cleanup verifies previous manifest ownership, file type and expected length. A similarly named unrelated file survived publication and Clear. A synthetic session storage-full failure was exercised. Real disk exhaustion, ACL failures and every crash point were not tested.

Existing sensitive authentication, cookie, client identity, variable and header handling is complemented by checks for login paths, sensitive query names across redirects and markers spanning the initial spill boundary. This heuristic cannot detect every secret, particularly late in a stream. Explicit exports can contain secrets. Use a protected destination. Buffered Digest replay remains supported. A changed file was not retransmitted on a Digest challenge or a cross-origin 307. File replay is refused because the path may no longer represent the original bytes.

## Startup and idle behavior

Each software batch used a first run and 20 warm runs each for empty and protected four-tab sessions, 126 launches total. Times below are milliseconds, with warm median and nearest-rank p95.

| Batch | Empty first | Empty warm | Empty max warm | Restored editor warm | Restored usable warm |
|---|---:|---:|---:|---:|---:|
| [Post-build](bodies-1/startup1.csv) | 567.71 | 44.82 / 64.60 | 80.93 | 59.31 / 71.97 | 72.64 / 83.58 |
| [Second](bodies-1/startup2.csv) | 47.00 | 40.28 / 45.74 | 57.72 | 58.58 / 68.92 | 71.98 / 80.00 |
| [Third](bodies-1/startup.csv) | 50.29 | 43.89 / 60.52 | 64.59 | 58.28 / 67.19 | 71.11 / 79.21 |

M2e recorded 606.03 ms first and 114.16 / 134.01 warm, then 38.69 / 42.65 and 45.35 / 57.46. The slow first launch recurred. Warm results no longer show the same sustained delay. The first batch overlapped the tail of testing. These were not cold boots. OS caching, security scanning, renderer and font initialization were not isolated. No protections were disabled. There were zero credential lookups, no collection reads for empty sessions and a single document plus preview for restoration. Code review found no eager inactive-body interpretation during startup.

[Window measurements](bodies-1/memory.csv) are medians of three trials at 1280 × 800 with 2 MiB, 50-folder, 1,000-request collections. All sizes in MiB.

| Windows | Private WS M2e → M2e.1 | M2e.1 commit | M2e.1 total WS |
|---|---:|---:|---:|
| One empty | 9.781 → 9.848 | 12.938 | 27.461 |
| One collection | 15.656 → 15.367 | 18.598 | 33.754 |
| Three empty | 19.750 → 19.727 | 22.879 | 37.547 |
| Five empty | 29.055 → 29.258 | 32.617 | 47.113 |
| Five shared | 34.980 → 35.105 | 38.535 | 53.598 |
| Five distinct | 56.086 → 55.770 | 60.098 | 74.195 |

After unloading, private WS was 11.266 MiB for shared and 13.051 MiB for distinct. [Idle](bodies-1/idle.csv) recorded 0.0 CPU seconds over 60 seconds after a 10-second warmup. The software executable grew from 27,598,848 to 27,712,000 bytes (+113,152 bytes, 26.32 to 26.43 MiB).

## Validation and interoperability

Windows x64 passed formatting, locked Clippy with warnings denied for all targets on software and Glow, review-feature lint checks, both locked release builds, 119 software tests, 118 Glow tests and 29 selected optimized tests. Each full suite skipped five opt-in cases. The four release probes ran separately. The live Credential Manager test was not repeated. Regression coverage includes collection source preservation, shared windows, session recovery, variables, authentication, cookies, TLS and mTLS, body wire bytes, export, malformed input, search and cancellation. The README loopback smoke server returned 200 with 79 bytes, 404 with 82 bytes and 200 with 104,857,600 bytes. The delayed route timed out at two seconds. This was an HTTP route check using curl.

The supplied offline Postman v2.1 checker accepted all 44 files and rejected missing info, missing item and a scalar request. Windows PowerShell ConvertFrom-Json also parsed all 44 positives. Inputs included nine body modes, two extracted Hex and CBOR exports, 20 persistence cases, six authentication cases, one TLS case, four reference fixtures and two M2a outputs. Existing-output protection required new export directories on a rerun. No runtime validator was added. These checks cover structure and PacketKite round trips. The installed Postman application had no verified isolated workspace and Newman was unavailable. No real Postman import, send or re-export was attempted. Embedded data needs extraction and file access may require reselection.

Visual inspection of the release captures exposed a search input lock issue, corrected before the final set. Review covered the 25 images together. Live typing, pointer drag across boundaries, clipboard and file dialogs, full keyboard order, accessibility, high DPI, interactive Glow, Linux and macOS remain unverified. Keep the milestone open for review, particularly request text paging, search parity, dense highlighting and transfer timing.

## Reproduction on Windows

Use a disposable checkout for new measurements because the scripts write reports. Run from the repository root with the locked Rust toolchain dependencies available and the local loopback ports free.

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --no-default-features --features glow --all-targets -- -D warnings
cargo test --locked
cargo test --locked --no-default-features --features glow
cargo test --release --locked --test retention --test bodies --test payloads --test tls -- --nocapture
cargo test --release --locked --test retention -- --ignored --nocapture
python -B tools/body_inputs.py
cargo test --release --locked --test ownership --test payloads --no-run
```

Set $ownership and $payloads to the corresponding executable paths printed by Cargo. The old before.csv was collected with the preparatory probe using the old clone publication path before moving ownership.

```powershell
python -B tools/payload_windows.py $ownership after.csv
python -B tools/payload_windows.py $ownership phases.csv
python -B tools/payload_windows.py $payloads payloads.csv
python -B tools/spool_windows.py $payloads
cargo build --release --locked --no-default-features --features glow
cargo build --release --locked --features review
New-Item -ItemType Directory -Force .local/m2e1
Copy-Item target/release/packetkite.exe,target/release/kite.exe .local/m2e1
cargo build --release --locked
python -B -X utf8 tools/session_windows.py --refine
python -B -X utf8 tools/session_windows.py --refine --capture
python -B -X utf8 tools/workspace_windows.py --measure
python -B -X utf8 tools/workspace_windows.py --idle
```

Run the startup command three times, keeping startup.csv under a separate name after each batch. Copy memory.csv and idle.csv from .local/workspace. For structural checks follow the [M2e export instructions](BODIES.md) with fresh KITE_EXPORT_CASES, KITE_EXPORT_ACCESS, KITE_EXPORT_BODIES and KITE_EXPORT_TLS directories. Clear the export variables before repeating the standard tests. The final default software binary is `target/release/packetkite.exe`.
