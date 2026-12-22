# PacketKite M2e review | Windows x64

## Decision and scope

Local master advanced by fast-forward to M2d `95b9129c54cc5e61aa1338b632a166d5f792beb4`. The final review and 84 passing software tests found no blocking defect. Imported settings cannot grant trust exceptions or authorize private keys. Bindings are local and role and collection scoped. Approval covers the specific destination. The pool checks transport policy and identity changes. The session and diagnostics checks covered credential canaries. Required hybrid negotiation fails closed. Experimental MTC identifies marker syntax only. See [TLS evidence](TLS.md) and [backlog](../PROGRESS.md).

M2e stays on `feature/m2e-body-editors-response-viewers` for review. The [architecture](../ARCHITECTURE.md) details ownership and limits. [Usage](../README.md#bodies-and-responses) covers the UI. The major tradeoff is that streaming scales to large files, while source editing still has significant copy costs.

## Request capabilities and release captures

| Mode | Editing and transmission | Postman v2.1 representation |
|---|---|---|
| None | Absent body differs from an explicitly empty entity | Absent or retained original |
| [JSON](bodies/body-json.png) | Advisory [diagnostics](bodies/body-error.png), format, minify, lexical preservation including repeated keys, escapes and numbers | raw with language hint |
| [XML](bodies/body-xml.png) | Validate and conservatively indent. Preserve mixed content. No DTD or external entities | raw with language hint |
| [Text](bodies/body-text.png) | UTF-8 source, wrapping, find and replace all, template substitution at dispatch | raw |
| [Form](bodies/body-form.png) | Ordered, duplicate, disabled and empty fields, percent encoding | urlencoded |
| [Multipart](bodies/body-multipart.png) | Ordered text and file rows, generated boundary, streaming. Disable conflicting manual Content-Type | formdata |
| [File](bodies/body-file.png) | Local selection, per-send approval, byte length, progress and cancellation | file with local binding reference |
| [Hex](bodies/body-hex.png) | Load, save, select, insert, overwrite, delete, undo, redo and [endian inspector](bodies/body-inspector.png) | Embedded extension, export to file |
| [GraphQL](bodies/body-graphql.png) | Query, optional operation name, JSON variables object and JSON envelope | graphql |
| [CBOR](bodies/body-cbor.png) | Compose primitives or diagnostic subset, explicitly encode, inspect offsets, edit original bytes | Embedded extension, export to file |

Templates stay unresolved in the collection. Disabled fields are omitted on the wire. Explicit Content-Type normally wins. Incompatible replacement needs confirmation. File paths and binary data bypass substitution. Raw JSON may intentionally be invalid. Template checks use substitutions for placeholders and a resolved warning for small bodies can arrive after dispatch. GraphQL has no schema management or dedicated language service. Text uses an active page, simple highlighting and per-editor undo. Long lines, page boundaries, gutter alignment with wrapping and selection across pages have limits. Hex edits use a pair input and a byte cursor. There is no spreadsheet-style bulk form editor.

CBOR inspection follows [RFC 8949](https://www.rfc-editor.org/rfc/rfc8949.html) data types and supports [sequences](https://www.rfc-editor.org/rfc/rfc8742.html). Original bytes are authoritative. Re-encoding diagnostic input can change widths, including floating point. The composer accepts a subset of diagnostic notation. A linked collapsible CBOR tree and a lossless diagnostic round trip are outstanding.

## Response capabilities and release captures

| View | Available | Boundary |
|---|---|---|
| Auto | Chooses by content and available bytes | Automatic structured input through 256 KiB |
| [Raw](bodies/body-raw.png) | Read-only text, wrapping, lines, page navigation, UTF-8 and UTF-16 | 16 KiB pages. Byte view preserves invalid data |
| [Pretty](bodies/body-pretty.png) | JSON with lexical preservation and errors | Explicit structured input through 4 MiB |
| [Tree](bodies/body-tree.png) | Lazy JSON expansion, virtual rows, copy value or JSON Pointer | 4,096 children per level, 8,192 visible nodes |
| [XML](bodies/body-xml-view.png) | Validation and conservative formatting | Depth 64. No collapsible XML tree |
| [Hex](bodies/body-binary.png) | Offsets, selection, byte inspection, selected export | Windowed, read only |
| [CBOR](bodies/body-cbor-view.png) | Typed tokens, tags, non-text keys, offsets and decode errors | Bounded text inspection |
| [Image](bodies/body-image.png) | PNG, JPEG, GIF and WebP preview and copy | Static, 4 megapixels, 4,096 per side, 32 MiB decoder budget |
| [Find](bodies/body-search.png) | Next and previous original text bytes or hex, optional ASCII folding | One hit, 8 KiB needle, no regex, word mode, counts or decoded search |
| [Large](bodies/body-large.png) | Preview, temporary backing, original export and explicit direct download | Partial or restored previews cannot recreate missing data |

Raw and Hex retain the original encoded entity. Decoded text handles gzip, zlib deflate and Brotli with a 4 MiB output cap. No Zstandard. Formatted text copy is limited to 1 MiB and Raw copy uses the active page. Save original for byte fidelity. Suggested names use a fixed MIME allowlist. URL and Content-Disposition names are ignored. HTML and SVG stay inert. GraphQL error hints do not change HTTP status.

Additional captures show [side by side](bodies/body-side.png), [dark](bodies/body-dark.png), [1024 × 700](bodies/body-small.png) and [wide](bodies/body-wide.png). These are optimized software review builds. The harness seeds synthetic editor state, including the example file label and search selection. The viewer receives controlled loopback responses independently of the unsent draft in the editor. The captures demonstrate rendering, not the result of sending the displayed draft. The review server can allocate an entire sample for capture and was excluded from the streaming benchmark.

## Memory and privacy

The collection index retains a serialized body fragment. Opening a body materializes an editable model. Views share immutable snapshots. Changes, source patches, template resolution, encoded forms and GraphQL envelopes can allocate a complete buffer. JSON formatting accepts up to 16 MiB with a 24 MiB output cap. XML, embedded file loading and CBOR inspection use 4 MiB limits. A parsed image also needs a pixel buffer. These limits apply independently. Large in-memory edits may still stall the UI during snapshotting or replacement.

Files stream in 64 KiB chunks through the existing Hyper transport. The worker opens up to 64 approved regular files. Imported references need local selection. Size and modification time checks cannot detect concurrent modification or an equal-length replacement preserving timestamps. Moving a collection may require rebinding. Body redirects pause and one-shot files cannot automatically replay on a Digest challenge. Buffered Digest retries reuse prepared bytes.

Each reply retains up to 512 KiB in an 8 MiB shared preview budget. Ordinary larger results spill to anonymous temporary storage with 256 MiB per reply and 512 MiB total limits. The last handle releases the backing file. A failed spool leaves a partial preview. Search uses overlapping 64 KiB windows. Explicit direct downloads stage beside a new destination until complete. Cancellation is cooperative and some library calls finish on a worker.

Sensitive sends suppress automatic spooling. Detection cannot identify arbitrary secrets returned by servers, especially beyond the preview. Literal templates, local paths in settings, the clipboard, explicit exports and user-selected downloads need protection. An interrupted multi-file Postman export can leave already published files. No credentials, personal data or original fixture edits were needed.

## Dependencies

[Lockfile](../Cargo.lock) and [notices](../THIRD_PARTY_NOTICES.md) accompany the change. Ten packages joined the lock graph. [minicbor](https://docs.rs/minicbor/latest/minicbor/) 2.3.1 with half support provides typed decoding, async-stream 0.3.6 produces upload chunks and brotli 8.0.4 adds bounded decoding. Existing locked image 0.25.10, flate2 1.1.11, memchr 2.8.4 and xml-rs 0.8.29 became direct dependencies for selected raster formats, gzip/deflate, byte scanning and XML. Tokio fs and serde rc support file IO and shared snapshots. No new HTTP stack, editor framework or runtime schema checker.

## Validation

| Check | Result |
|---|---|
| Formatting and Clippy | Passed rustfmt and all-target warnings denied for software and glow, including review checks |
| Locked debug suites | 104 software and 103 glow passed. Two ignored in each, native Windows vault and the separately run payload benchmark |
| Optimized integration | 12 body, 2 payload and 10 TLS tests passed. Separate ignored release workload passed |
| Locked release | Software and OpenGL builds passed. Default restored to software |
| Offline checker | 44 accepted, 3 deliberately malformed controls rejected |

The 44 cases include nine generated body modes, two extracted Hex/CBOR exports, 20 persistence cases, six authentication cases, one TLS case, four original fixtures and two M2a generated files. The negative controls omitted info or item or supplied a scalar request. An initial run encountered the test's existing-output guard. The complete suite passed using fresh destinations. The offline result establishes structural compatibility. Postman itself was not run. Embedded extensions require extraction for use elsewhere and file references can require reselection.

[Body tests](../tests/bodies.rs) cover serialization, wire bytes, invalid structure, preservation, authorization, privacy, search, cancellation, no-overwrite export, Digest and redirects. [TLS tests](../tests/tls.rs) include exact bytes over reused HTTPS and mTLS. Separate loopback checks cover 10 MiB single-line JSON and text with tail reads and a bounded preview. The existing suites exercise persistence, session restore, shared documents, variables, authentication and cookies. Loopback smoke returned 200 (79 bytes), 404 (82 bytes), 104,857,600 bytes on the large route and a client timeout after two seconds on the delay route.

Visual review used actual captures. Manual keyboard and mouse workflows, OS clipboard and native picker interactions, exhaustive undo/navigation, file permissions and race cases, accessibility, high DPI, interactive OpenGL, Linux and macOS remain unverified. No new Windows vault operation was performed.

## Application measurements

Windows x64, rustc 1.100.1, software release, 1280 × 800. Each [memory](bodies/memory.csv) row below is the median of three trials with 800 ms settling. Generated collections have 1,000 requests in 50 folders and occupy 2 MiB each. Private working set measures resident private pages. Commit includes nonresident private allocations. All sizes below are MiB.

| Windows | M2d private WS | M2e private WS | Change | M2e commit | M2e total WS |
|---|---:|---:|---:|---:|---:|
| 1 empty | 9.703 | 9.781 | +0.078 | 12.887 | 27.297 |
| 1 collection | 15.621 | 15.656 | +0.035 | 19.414 | 34.066 |
| 3 empty | 19.516 | 19.750 | +0.234 | 22.801 | 37.465 |
| 5 empty | 29.082 | 29.055 | −0.027 | 32.297 | 46.789 |
| 3 shared | — | 25.496 | — | 29.363 | 43.953 |
| 5 shared | 35.047 | 34.980 | −0.067 | 38.215 | 53.461 |
| 3 distinct | — | 35.465 | — | 38.938 | 53.926 |
| 5 distinct | 55.902 | 56.086 | +0.184 | 60.637 | 74.566 |

One empty window after unloading shared and distinct collections retained 11.402 and 12.453 MiB private WS respectively. This short run cannot establish long-term allocator behavior. [Idle CPU](bodies/idle.csv) was unchanged at 0.0 process seconds in 60 seconds after 10 seconds warmup. The software executable grew from 24,920,064 to 27,598,848 bytes (23.77 to 26.32 MiB, +10.75%). New codecs and editor/viewer code add linked code. No per-crate binary attribution was measured. Unused private working set changed by less than 0.25 MiB in each reference case.

[M2d startup](tls/startup.csv) and three consecutive M2e batches use one initial launch followed by 20 warm launches per case. Values are milliseconds with nearest-rank p95. The restored case opens one document with four tabs and synthetic protected settings, with zero secret lookups.

| Batch | Empty initial | Empty warm median / p95 | Restored editor median / p95 | Restored usable median / p95 |
|---|---:|---:|---:|---:|
| M2d | 52.74 | 42.21 / 61.55 | 58.40 / 62.40 | 72.70 / 75.85 |
| [M2e first](bodies/startup1.csv) | 606.03 | 114.16 / 134.01 | 57.53 / 59.81 | 69.84 / 73.21 |
| [M2e repeat](bodies/startup2.csv) | 44.43 | 38.69 / 42.65 | 55.13 / 57.71 | 68.14 / 71.40 |
| [M2e final](bodies/startup.csv) | 44.92 | 45.35 / 57.46 | 59.30 / 75.25 | 71.42 / 85.57 |

The first 17 warm empty launches took over 100 ms before falling below 40 ms on trials 18–20. The unchanged binary and same harness were retested twice. The initial slowdown did not persist. There were no collection reads in the empty case. The final restored batch also had a 131.82 ms editor outlier and a higher p95 than M2d. The cause remains unresolved. Launches were not controlled cold boots.

## Transfer, viewing and editing measurements

[Raw samples](bodies/payloads.csv) come from an optimized [integration process](../tests/payloads.rs) including the synthetic loopback server and production client, excluding the desktop renderer. The fixture streams fixed 64 KiB blocks and checks upload sizes and framing. Uploads use zero-filled files. The download checks every exported byte. [Sampler](../tools/payload_windows.py) polls Windows process counters at a requested 2 ms interval. Peaks accumulate from BEGIN through each marker plus 20 ms. Scheduling can miss transient allocations. Each operation below is one observation.

| Transfer | Plan µs | Total ms | Initial commit MiB | Peak commit MiB | Peak private WS MiB | End WS / commit MiB | After drop WS / commit MiB |
|---|---:|---:|---:|---:|---:|---:|---:|
| 100 MiB download | — | 90.504 | 3.254 | 5.863 | 2.871 | 1.531 / 3.988 | 1.605 / 4.156 |
| 100 MiB file | 113 | 121.975 | 4.156 | 4.184 | 1.637 | 1.055 / 3.430 | 1.055 / 3.430 |
| 100 MiB multipart | 52 | 185.005 | 3.430 | 5.113 | 1.785 | 1.211 / 3.742 | 1.211 / 3.742 |
| 1 GiB file | 43 | 1039.155 | 3.742 | 5.156 | 1.805 | 1.234 / 3.738 | 1.234 / 3.738 |

Plan is dispatch preparation before asynchronous file opening. The largest sampled commit increase was 2.609 MiB on download, below 16 MiB. The first progress preview was available after 3.905 ms. Display also depends on active transfer polling and painting. After settling, a 16 KiB read at 73 MiB took 129 µs. Raw UTF-8 conversion with a read took 22 µs and a page read plus formatting 16 hex rows took 43 µs. The settled process held 1.605 MiB private WS and 3.988 MiB commit. A full absent-string scan took 74.176 ms. Export took 81.205 ms. Closed samples follow an 80 ms wait after dropping the reply.

[Panel timings](bodies/panel.csv) measure first response view draw to drawing the prepared result, including the worker handoff. Raw took 14.543 ms, Pretty 13.707 ms, Tree 14.334 ms, binary Hex 14.214 ms, CBOR 11.342 ms, image 11.520 ms and the 100 MiB scene 17.154 ms. These measurements exclude network time and monitor scanout. The Hex request scene's 15.568 ms measures its response panel. Request Hex opening latency was not isolated.

100 successive 1 MiB responses took 430.476 ms. Private WS / commit went from 3.211 / 6.168 to 4.859 / 7.812 MiB and peaked at 5.457 / 8.277 MiB. A 100,000-element array formatted in 7.610 ms. The child limit rejected expansion in 0.506 ms. A gzip sample expanding to 100 MiB hit the 4 MiB cap in 2.401 ms. The combined array and compression phase peaked at 10.184 MiB commit. Cancellation acknowledgment took 447 µs on stalled download, 497 µs on stalled upload and 502 µs for 10 MiB JSON formatting in the original optimized run. UI input latency is additional.

| Source | Open µs | Validate µs | Pretty µs | Serialize µs | XML µs | CBOR µs | Peak private WS / commit MiB |
|---|---:|---:|---:|---:|---:|---:|---:|
| 1 KiB | 68 | 7 | 13 | 26 | 106 | 15 | 1.242 / 3.742 |
| 100 KiB | 99 | 36 | 497 | 109 | 1818 | 38 | 2.160 / 5.156 |
| 1 MiB | 1056 | 148 | 1492 | 949 | 24220 | 735 | 8.344 / 14.203 |
| 10 MiB | 13467 | 3993 | 20399 | 8955 | over limit | over limit | 60.008 / 95.359 |

Inputs were single long JSON strings, single XML text elements and CBOR strings. Open materializes the stored body. A compatible mode field change and one equal-length byte replacement each measured under 1 µs at every size. These isolate model operations and exclude undo, snapshots, layout, collection saves and keyboard latency. The harness includes synthetic source construction, raw JSON, original and editable state, formatted output and serialization. Short operations share sampling windows. The 10 MiB peak shows why editing is unsuitable as a proxy for streaming. A 100 MiB editable document exceeds collection limits. Use File for that size.

## Reproduction

Run in a disposable Windows workspace with the locked Rust toolchain dependencies available and a desktop session. Preserve earlier evidence before rerunning as the tools write CSVs and captures.

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --all-targets --no-default-features --features glow -- -D warnings
cargo test --locked
cargo test --locked --no-default-features --features glow
cargo test --release --locked --test bodies --test payloads --test tls -- --nocapture
cargo build --release --locked --no-default-features --features glow
cargo build --release --locked --features review
New-Item -ItemType Directory -Force .local/m2e
Copy-Item target/release/packetkite.exe,target/release/kite.exe .local/m2e
cargo build --release --locked
python -B -X utf8 tools/session_windows.py --bodies --capture
python -B -X utf8 tools/session_windows.py --bodies
python -B -X utf8 tools/workspace_windows.py --measure
python -B -X utf8 tools/workspace_windows.py --idle
```

Window and idle CSVs land in `.local/workspace`. Pass the optimized payloads test executable path printed by Cargo to `python -B -X utf8 tools/payload_windows.py`. For offline exports set KITE_EXPORT_CASES, KITE_EXPORT_ACCESS, KITE_EXPORT_BODIES and KITE_EXPORT_TLS to distinct fresh empty directories. Run the locked software tests. Pass the JSON paths to `python -B offline/check_postman.py` with the original fixtures and generated M2a cases. Use separate disposable files for invalid controls.
