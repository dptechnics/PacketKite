# PacketKite M2f | Independent review and validation

Windows x64, 27–29 December 2026. Local branch `feature/m2f-logbook-har` at handoff shared master’s `53def244010e8f72436ed4c1e96bcd6c5198174f`. Index empty. Nine tracked changes covered Cargo metadata, notices, spool storage, desktop integration, session and UI tests, dispatch and transport. Four new sources covered capture, panel, HAR and Logbook tests. The offline package was already untracked. No reset, merge, publication, fixture change or design edit.

## Review and disposition

| Severity at handoff | Finding | Resolution |
|---|---|---|
| High | The extra privacy detector covered the preview only. A late Bearer marker could survive in a shared spool. Encoded paths, custom header echoes and redirect destinations also warranted stricter handling. | Extended the bounded transport scan, decoded path checks and private context checks. Withhold non-allowlisted request header values and responses to such requests. Withhold redirected bodies and destinations. Added synthetic canaries. |
| Medium | Every eligible small reply opened another file, multiplying handles across windows. | Append-only window storage and immutable ranges. Large spools stay shared. Charge both to the same process counter. Moved simulated failure before reservation so it cannot strand quota. |
| Medium | 512 KiB export cutoff discarded retained bytes. Inspection stopped after 8 KiB and displayed binary as Base64. | Stream all retained bytes in 64 KiB reads. Inspect independent 8 KiB pages as text or offset Hex. |
| Medium | Empty query arrays, aggregate errors, missing redirect and interruption information and no form representation made traces hard to diagnose. | Preserve ordered masked pairs, safe form text, known request sizes, timeout classes, redirect counts and partial response metadata. |
| Medium | A single plain-text inspection and small minimum panel made navigation difficult. | Explicit 154 px minimum in logical UI units, initial 205, page controls, vertical list virtualization and horizontal inspection scroll. |
| Low | Full-window count, omission policies and snapshot boundaries were unclear. | Explain the stop, scope, limits and sharing risk in UI and documentation. Replace the unsupported collapsed arrow glyph. |

Keep the inherited weak reservations, write-once completion, private temporary storage, per-window cap, pre-dialog completed-entry snapshot and no-clobber publication. The GUI already sorted its export selection by start. The lower-level writer accepts caller order, so its callers must supply ordered rows. Tests also exercise out-of-order completion. See [architecture](../ARCHITECTURE.md).

## Design acceptance

| Decision | Implemented behavior | Evidence |
|---|---|---|
| §2.19 default and latest | Off initially, no history. Eligible latest per tab survives normal restart. | Five distinct bodies, no previous bodies on disk and only fifth restored. Separate POST restart with history enabled. |
| §2.19 boundaries | Send reserves only while enabled. Off pauses, on appends. Earlier requests never appear. | Switch cycles, pending toggle, temporary-to-saved transition with three sends, native two-entry export. |
| §2.19 non-mutating inspection | Standalone worker reads captured fields and ranges. No draft, jar, vault, collection or dispatch capability. | Earlier entry read, unchanged draft, native request counts and no restart replay. |
| §2.20 isolation | One bottom panel per window across all HTTP tabs. Collapse independent of recording. | Two tabs, two Desktop instances, clear and drop A while B retains its entry. Native trials below. |
| §2.20 rows | UTC, method, sanitized URL, pending or final state, total ms, received bytes. HTTP errors remain responses. | 503 plus short body, redirect, failure, cancellation before and during download, out-of-order completion. |
| §2.20 clear | Forget selection, old slots and pack. Retain switch and tab replies. | Clear before dispatch and during transfer, drop pending tab, share and release large storage, clear with outstanding inspection and frozen snapshot. |
| §2.20 export | Native Save As, completed exchanges only, frozen in displayed order. Existing destination survives. | Native cancel and success, production writer, independent reader, injected stream and actual filesystem errors. |
| §2.20 close | Index and switch are ephemeral. Eligibility for latest response restoration is unchanged. | Automated restart, storage scans, saved HAR bytes compared after native restart. |

## Storage and privacy boundary

The log retains at most 256 slots per window. On the next attempted send it switches off with a warning instead of evicting earlier evidence. Failed preparation contributes no displayed entry. The 8 KiB raw request text budget caps that payload component at 2 MiB per full window. URL input is limited to 2,048 bytes, method display to 32 characters and each side to 32 header names of up to 64 characters with eligible values of up to 128 bytes. Only the first 32 query pairs are represented. The limit bounds metadata, not total process memory across an unlimited number of windows. Large automatic spools are capped at 256 MiB each and 512 MiB collectively, including small packs. A full pack could contain 128 MiB at 256 × 512 KiB. Quota exhaustion can leave only a prefix or metadata. No log-owned Reply, live plan, upload buffer, jar, credentials, permanent database or additional preview-cache reservation.

Protected operations are classified before capturing any resolved URL or header, including header names. The method is literal. Restricted TLS, generated authentication and Ask-on-use suppress resolved request details. The transport also marks jar sends, Set-Cookie, explicit credentials and approved files. Request headers use an allowlist. All query values are masked because arbitrary names may be credentials. Common parameter names and repetition survive. The response to a query is withheld because the server may echo values. URLs with suspicious paths become a reserved invalid destination. Cookie arrays are empty. No dynamic error text from transport is copied. Redirects use a placeholder, never a raw Location. Active content is displayed as inert text or bytes.

The synthetic matrix covers Basic and its Base64 value, Bearer, API key query and header, manual Cookie, Set-Cookie, Proxy-Authorization, runtime jar, dynamic name, URL and body substitutions, encoded paths, reflected credentials, errors, late markers and cross-frame matching. Session tests scan generated files and HAR with the same canaries. The automatic spool is released on detection. Direct user-selected downloads and source literals remain under their existing rules. The live tab can still display private data. A late match can only be recognized after earlier bytes have arrived. Heuristics cannot guarantee detection of an arbitrary unlabeled value, custom encoding, encrypted or compressed payload, novel secret name or unrelated personal information. False positives can suppress otherwise harmless history and latest-response persistence or pause redirects. Treat every HAR as potentially sensitive.

## HAR conventions and checks

One logical exchange per entry. UTC ISO timestamps have millisecond resolution. Total elapsed time includes redirects. HAR requires send, wait and receive, so wait carries the whole measured duration with zero placeholders for the two unmeasured phases and a comment. No DNS, connect or TLS phase is fabricated. Unknown sizes use -1 where supported. Failed or cancelled operations use status 0, an empty version, no body and a fixed comment. A completed response uses its final version, canonical status phrase and received payload count. Header sizes and exact wire framing are unknown. Redirects report the followed count where available. Intermediate exchanges and generated headers are outside the logical view.

Eligible JSON, XML, text and form requests use postData. File, multipart, GraphQL, Hex and CBOR request contents are withheld to avoid path, binary or envelope leakage. Raw binary lengths are reported when known. Empty responses have empty text. Small valid UTF-8 without NUL is text. Other binary and all responses over one page use standard Base64, including JSON, XML and CBOR. Encoded payloads represent captured bytes without content decoding. Truncated content retains the received size with an explicit comment. Reading or writing failure aborts publication. A sibling temporary file is flushed and synced before publishing to a new name. Cancel discards the snapshot. Clear or close cannot insert old rows and does not revoke a running blocking export. While the window remains open a running dialog can retain the generation until dismissed. Closing the window drops the waiting job and ignores a subsequent picker result. Wait for confirmation before exiting.

No local official HAR schema validator was found. [Independent Python checks](../tools/check_har.py) use the standard library. The test-only KITE_HAR_DIR hook writes a production archive. `python -B tools/check_har.py <dir>/controls.har` passed seven ordered entries including empty, CBOR/binary, deliberately shortened retention, failure, cancellation, timeout and streamed bytes. Six mutations failed as expected for missing cache, wrong status type, bad timestamp, invalid Base64, inconsistent timing and canary leakage. Separate native exports use the same checker. This is profile-specific structural and semantic validation. No official schema, browser, Postman SDK or third-party HAR import claim.

## Validation record

Stable Rust 1.100.1, Windows build 26300, Core Ultra 7 155H. Offline Cargo cache only. GPL-3.0-only unchanged. The only lockfile delta is PacketKite's direct edge to already locked time 0.3.55 (MIT OR Apache-2.0, verified against cached manifest). The crate handles Gregorian UTC conversion for HAR timestamps. A monotonic Instant measures duration. No new package, runtime validator, database, network service, telemetry, browser or script execution. Final software binary 28,135,936 bytes, +209,920 (+0.75%) versus 27,926,016. This delta covers the entire feature and does not isolate time.

| Command or suite | Result |
|---|---|
| `cargo fmt --all -- --check` | Clean |
| `cargo clippy --all-targets --locked -- -D warnings` | Clean |
| `cargo test --locked` | 142 passed, 7 opt-in ignored, versus 130 approved |
| `cargo clippy --all-targets --locked --no-default-features --features glow -- -D warnings` | Clean |
| `cargo test --locked --no-default-features --features glow` | 141 passed, 7 opt-in ignored, versus 129 approved |
| `cargo test --release --locked --bin packetkite logbook` | 11 passed |
| `cargo test --release --locked --test retention --test bodies --test payloads --test tls --test access -- --nocapture` | 38 passed including the prior 31 plus seven access tests |
| `cargo test --release --locked --test retention -- --ignored --nocapture` and equivalent payloads command | Quota and release payload probes passed separately |
| `cargo build --release --locked` | Default software build restored and exercised |

The first software run reproduced 135 enabled tests after the initial fixes. Seven additional tests cover five sends and restart, independent export controls, privacy, cycles, tab cancellation, partial redirects and failed writes. Cancellation after headers waits for actual received progress on a deliberately incomplete transfer. Existing tests were retained. No failures remained. Of the seven opt-ins, marker timing, editor profiling, ownership, phase profiling and the device credential test were not run in this pass. No real credentials were accessed. Windows publication passed inside the sandbox including hard-link staging, no-clobber, cancellation and process-exit checks. The reported earlier sandbox failure did not reproduce here. A separate Windows access-denied error occurred when Cargo attempted to replace the running GUI during measurement. After the process exited the optimized commands passed without changing protection or assertions.

With KITE_EXPORT_ACCESS, KITE_EXPORT_TLS, KITE_EXPORT_CASES and KITE_EXPORT_BODIES pointing to four fresh disposable directories, the software suite emitted 38 JSON files. `python -B offline/check_postman.py <38 outputs> <four fixtures> .local/m2a/new.json .local/m2a/modified.json` accepted 44. PowerShell ConvertFrom-Json also read all 44. Separate invocations rejected missing info, missing item and invalid request type. These are the supplied compiled rules. No original schema, SDK, external packages or external endpoints used. Git reported no changes to fixtures or DESIGN.md.

README smoke coverage combined automated UI, filesystem, HTTP and native tests. The loopback example gave 200 / 79 bytes, 404 / 82 bytes and 200 / 104,857,600 bytes. The delayed endpoint timed out at two seconds. Tests cover Ctrl+Enter and Escape, header edits, scrolling, no-op and precise saves, failed saves, conflict and rollback, movement and deletion, restart and lazy restoration. A disposable copy of the native body driver with Keep log enabled on its first launch verified End and Space, undo, redo, format, exact loopback bytes, restored send and a separate long drag resulting in 6,827 bytes. No claim of exhaustive human smoke coverage, every keyboard combination, DPI level or theme.

## Native evidence

[Win64 driver](../tools/logbook_windows.py) uses a disposable desktop, generated local data, isolated application paths, posted input and loopback. Run `python -B tools/logbook_windows.py`, then repeat with `--windows`, `--bench --large`, `--bench` and `--startup`. Pixel positions assume a light 1280 × 800 client at the tested scale. Synthetic automation only. Missed input and timing during preliminary runs led to explicit storage assertions, waiting for the collection row and real server observations. Failed partial series are excluded.

[Collapsed](logbook/collapsed.png) · [Expanded](logbook/expanded.png) · [Inspection](logbook/inspect.png) · [Export](logbook/export.png) · [Transport error](logbook/error.png) · [Clear](logbook/clear.png) · [Resized inspection](logbook/resize.png) · [Restart](logbook/restart.png) · [Restored result and empty log](logbook/empty.png) · [Compact](logbook/compact.png) · [250 entries](logbook/full.png) · [Second window](logbook/second.png) · [Fifth window](logbook/fifth.png)

The inherited minimum-size fix alone did not demonstrate working native drag. An explicit grip tracks the original press and bounded displacement. At 1280 × 800 the measured separator moved from y=567 to 457. Also inspected a 924 × 651 client. Native Save As was cancelled twelve times before a successful two-entry export, followed by another recording, a transport error, Clear and a fresh send. Restart showed Previous result, zero entries and an unchecked switch. The exported bytes survived unchanged and no automatic replay reached the server.

### Picker investigation

[In-process comparison](logbook/picker-inprocess.csv) and [isolated picker](logbook/picker.csv). Repeated in-process Windows picker cancellation increased handles from 683 after one dismissal to 772 after twelve. After saving and another 12 seconds the process still held 779. Switching from a shared worker to an async picker thread alone did not resolve growth. This correlated with opening the dialog without writing a HAR. It does not identify a particular leaking shell component.

Windows now runs only Save As in a short-lived invocation of the same installed executable. The child never initializes the desktop workspace and gets no requests, credentials or body references. An anonymous stdout pipe carries the UTF-16LE selection, with empty output treated as cancel. The application validates the path, writes and publishes. Original parent handles were 232, then 235 at each of twelve dismissals, 235 after save and 234 after settling. The picker has a separate transient footprint reported in [helper.csv](logbook/helper.csv). Process metrics in other tables exclude this child. The picker A/B run preceded a Clippy-only change to use as_chunks in the UTF-16 reader. Later native runs exercised successful publication with the final reader.

### Transfer comparison

[Large trials](logbook/large.csv), three new processes. Each runs recording off then on with a two-byte replacement between transfers. Native timing starts before input posting and ends when the disposable scratch file reaches 100 MiB. It includes driver delays, scheduling, server and file observation. Export time runs from Save confirmation to observing publication. The parent sampler requests 4 ms intervals. It starts before opening the dialog. The independent Python reader, outside the measured client, decoded and matched every byte of the 100 MiB response and the replacement on each run.

| Operation | Median ms | Range ms | Median added peak private WS / commit MiB | Max added peak private WS / commit MiB |
|---|---:|---|---|---|
| Recording off | 212.01 | 210.40–242.82 | 5.438 / 7.105 | 5.746 / 7.230 |
| Recording on | 225.43 | 184.69–354.42 | 3.527 / 4.684 | 5.605 / 7.820 |
| HAR publication | 335.85 | 303.16–365.31 | 0.402 / 1.020 | 0.555 / 1.102 |

Both download modes remained below the 16 MiB added private-memory target. Fixed order, a warmer second transfer and wide variance preclude a speed or memory advantage claim. The recording-on median was 13.42 ms higher. The previous M2e.1 107.712 ms measurement was a transport-only benchmark. The comparable optimized payload probe here recorded 110.233 ms once. File upload, multipart and original-byte export measured 127.455, 124.241 and 62.711 ms once versus prior medians 136.654, 185.222 and 71.072. These are indicative single observations. Dense JSON editor baseline 2.406 ms was not reprofiled.

Temporary storage reached exactly 104,857,600 bytes in each mode. With recording off, replacement dropped it to zero. With recording on, replacement left 104,857,602 bytes, accounting for one shared large response and the new two-byte pack. Export kept that total and Clear dropped it to zero. File size is logical length, not filesystem allocation. Failed exports never replace an existing file. Injected PermissionDenied and StorageFull covered the writer. Real missing-parent, existing-destination and scratch cleanup checks complement the quota tests. Physical disk exhaustion, ACL combinations, crash recovery of a partially written HAR sibling and other filesystems remain unverified.

### Baseline comparison

Implementation checkpoint `777c8e5ff15389f7bf9d09e09240d1762f7a7eb6`. Software rendering, 1280 × 800, outside a debugger. The driver uses the application’s ready timestamp and checks zero credential lookups. The first launch is a cold-process proxy with uncontrolled system caches. No reboot or cache flush. Warm median and nearest-rank p95 use the next 20 launches. The 10-second settle and following 60-second idle interval used the first launch. GPU and monitor driver details were not acquired from the disposable desktop.

| Scenario | M2e.1 reference | M2f |
|---|---:|---:|
| First process to editable URL | 49.246 ms | 78.835 ms |
| Warm median | 42.379 ms | 38.782 ms |
| Warm p95 | 53.313 ms | 44.712 ms |
| Empty private working set | 9.781 MiB | 9.703 MiB |
| Empty private commit | 12.941 MiB | 12.672 MiB |
| Empty total working set | — | 27.496 MiB |
| Idle CPU seconds over 60 s | 0.03125 | 0.00000 at counter resolution |
| Release executable | 27,926,016 B | 28,135,936 B |

The old empty memory reference was the median of the one-window workspace series. The new startup series also gave warm private WS / commit medians of 9.629 / 12.867 MiB. All are within the design budgets. The first-process increase does not recur in the warm distribution. No attribution to a specific component from a single uncontrolled first launch.

### Residency and storage

[Usage](logbook/usage.csv) · [Window isolation](logbook/windows.csv) · [Large bodies](logbook/large.csv) · [Startup](logbook/startup.csv). Three independent release processes per non-startup series. Columns are medians, in MiB except counts and logical bytes. Windows PrivateWorkingSetSize measures resident private pages, PrivateUsage measures private commit, and WorkingSetSize includes shared pages. Process handle counts cover all object types. Samples use the disposable temporary directory, including anonymous file lengths visible there. No forced working-set trimming. Some runs overlapped compilation or other disposable trials. CPU, cache and scheduling differences preclude fine-grained comparisons.

| Scenario | Private WS | Commit | WS | Handles | Temp bytes |
|---|---:|---:|---:|---:|---:|
| Two tabs, collapsed empty log | 9.949 | 13.004 | 28.039 | 219 | 0 |
| Expanded empty | 10.277 | 13.383 | 28.418 | 219 | 0 |
| 12 sends disabled | 11.309 | 15.008 | 30.961 | 231 | 0 |
| 10 entries | 11.246 | 14.559 | 31.238 | 232 | 20 |
| 100 entries | 11.773 | 15.441 | 31.789 | 232 | 200 |
| 250 entries | 12.547 | 15.949 | 32.555 | 233 | 500 |
| After export | 12.578 | 16.137 | 32.648 | 236 | 500 |
| Clear | 12.602 | 16.141 | 32.824 | 235 | 0 |
| First five-send clear cycle | 12.457 | 16.074 | 32.695 | 235 | 0 |
| Tenth cycle | 12.414 | 15.703 | 32.637 | 235 | 0 |
| One recording window | 10.637 | 13.918 | 30.977 | 232 | 2 |
| Two | 16.754 | 20.852 | 37.133 | 242 | 4 |
| Three | 22.418 | 26.133 | 42.801 | 249 | 6 |
| Four | 28.191 | 31.828 | 48.578 | 254 | 8 |
| Five | 33.352 | 36.945 | 53.742 | 260 | 10 |
| Four closed | 11.832 | 15.188 | 32.348 | 240 | 2 |
| 100 MiB off | 15.348 | 20.059 | 35.156 | 234 | 104857600 |
| Replaced off | 12.477 | 16.051 | 32.293 | 233 | 0 |
| 100 MiB on | 16.113 | 21.082 | 35.977 | 236 | 104857600 |
| Replaced on | 12.871 | 16.352 | 32.754 | 237 | 104857602 |
| After large HAR | 12.797 | 16.305 | 32.949 | 240 | 104857602 |
| After large Clear | 12.891 | 16.504 | 33.043 | 238 | 0 |
| Separate dialog while open, 19 samples | 10.453 | 15.664 | 65.348 | — | — |

The 250-entry workload uses a small JSON POST and two-byte response across two tabs. Each exported archive decoded to 250 entries. It exercises handle scaling, not worst-case metadata. The median handle count rose by one between 10 and 250. All 30 clear cycles ended with zero scratch bytes. First-to-last private WS changes were −0.234, −0.059 and +0.121 MiB. Handle counts were constant within each series at 235, 233 and 237. Tests also validate last-reference destruction by weak handles. Resident memory can remain elevated because of allocators, rendering, loaded code and worker caches. No heap attribution was attempted. There was no consistent growth across these trials, which cannot exclude slower leaks.

Each five-window trial used a temporary POST plus four separate synthetic directory collections. The first send in each new window added zero scratch bytes. After enabling recording it added exactly two. Clearing the fifth left eight, closing the four directory windows left two and exit left zero. The last synthetic collection was byte-identical. Compare M2e.1's 29.297 MiB for five **empty** windows with caution because these windows also had loaded collections and latest responses. The multi-window test does not simulate five full 256-entry histories.

## Remaining risk and recommendation

* **High** — No known reproducible leak of a classified credential or corruption of an existing destination. No guarantee for arbitrary unlabeled data. Review exports before sharing.
* **Medium** — Owner review should confirm the visible stop at 256, conservative omission policy, completed-only snapshots, and Windows picker trade-off. Windows application shutdown may wait for an outstanding dialog. A started write can finish after Clear. OS dialog failure may appear as cancellation through rfd. Linux and macOS, other Windows versions, high DPI and third-party HAR import remain unverified. No distribution or signing validation.
* **Low** — Aggregate timing, status 0 for no HTTP result, limited headers, pager boundary Hex fallback, generic cancellation without a partial body, and placeholder redirections reduce diagnostic detail. Exact timeout classification was tested with an injected result. No full 30-second native timeout, live TLS identity, exhaustive native input or long-duration soak claim.

No change to an authoritative design decision was identified as necessary. Recommend M2f for owner review and the separate comprehensive M2 acceptance review subject to those limits. No merge, M3, WebSockets, OpenAPI, distribution, updates or publication.
