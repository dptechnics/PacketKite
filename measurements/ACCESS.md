# M2c Windows x64 review

The approved M2b commit `e0c0101dd4759efd2244d50d0692b8b188589b2b`
is the local master and parent of this work. Its software suite passed
60 tests and the locked release built before branching. The test machine
and renderer match [M2b](SESSION.md). Windows build 26300, Core Ultra 7
155H, software default, private desktop, 1280 × 800 at 100% scaling.
All profiles and requests used disposable synthetic data.

## Release views

| Collection settings | Requests and session |
| --- | --- |
| [![Variables](access/variables.png)](access/variables.png) | [![Ask on use](access/ask.png)](access/ask.png) |
| [Collection authentication](access/collection-auth.png) | [Request override](access/override.png) |
| [Folder inheritance](access/folder-auth.png) | [API Key editor](access/api-key.png) |
| [Cookie management](access/cookies.png) | [Masked preview](access/masked.png) |
| [Authenticated result](access/authenticated.png) | [Session privacy](access/privacy.png) |
| [Dark mode](access/access-dark.png) | |

The software review build captures the application framebuffer. The
harness selects tabs, supplies a two-field prompt and seeds the cookie
view. The authenticated result comes from a real loopback GET whose
server checks the synthetic Bearer header. No credentials are visible.

## Startup and session restoration

[Launch samples](access/startup.csv) use the M2b editor and usable frame
markers measured from process launch. Usable includes reading the active
preview. First launches are reported separately. OS caches were left
intact. Warm columns use 20 further launches and nearest-rank p95.

| Scenario | First editor ms | Warm editor median / p95 ms | Warm usable median / p95 ms | Warm private WS MiB |
| --- | ---: | ---: | ---: | ---: |
| M2b empty | — | 41.60 / 58.63 | 41.60 / 58.63 | 9.660 |
| M2c empty | 505.14 | 40.43 / 57.29 | 40.43 / 57.29 | 9.721 |
| M2c protected collection | 57.84 | 58.93 / 67.49 | 71.95 / 80.14 | 10.986 |

The slow first empty launch is a single observation. Its cause is unknown.
The protected session restores four tabs, one document with inherited
Basic referencing an Ask variable, and one selected prior preview. Empty
launches read zero previews. All 42 runs recorded zero native credential
entries opened at readiness. Only an explicit Send can start a prompt.

## Process memory

[Three fresh production trials](access/memory.csv) per case, 800 ms
settling, medians in MiB. Each generated file holds 1,000 requests in 50
folders and occupies 2 MiB. Shared windows address one file in a single
process. Distinct windows each open a separate file.

| Case | Windows | M2b private WS | M2c private WS | M2c private commit | M2c total WS |
| --- | ---: | ---: | ---: | ---: | ---: |
| Empty | 1 | 9.602 | 9.707 | 12.762 | 27.062 |
| Empty | 3 | 19.438 | 19.582 | 22.758 | 37.090 |
| Empty | 5 | 29.070 | 29.109 | 32.508 | 46.637 |
| Shared | 1 | 15.344 | 15.258 | 18.594 | 33.324 |
| Shared | 3 | 25.219 | 25.148 | 28.715 | 43.258 |
| Shared | 5 | 34.809 | 34.957 | 39.023 | 53.133 |
| Distinct | 1 | 15.441 | 15.266 | 18.668 | 33.387 |
| Distinct | 3 | 35.215 | 35.516 | 39.203 | 53.680 |
| Distinct | 5 | 54.902 | 55.449 | 59.180 | 73.637 |

[100 open and close cycles](access/stability6.csv) used the release review
build. A second window opened the same large collection with inherited
Bearer and a protected token, then closed. This measures lifecycle
without sending. The controller waited one second after close and for
three stable counter samples. All 100 settled samples returned to one
view, zero documents, zero cached rows, zero directory windows, zero jobs,
zero preview bytes, one watcher and one Global reference.

| Settled measure | First 20 median | Last 20 median | Change |
| --- | ---: | ---: | ---: |
| Private WS MiB | 11.602 | 16.385 | +4.783 |
| Private commit MiB | 15.260 | 19.816 | +4.557 |
| Handles | 232 | 225 | −7 |

Private commit growth remains unresolved. The earlier M2b ownership run
measured +4.504 MiB even after the second surface was released. Similar
magnitude alone cannot identify the cause. No allocator or renderer tuning
was applied. The window measurements precede final query escaping,
inherited protocol flag and queued variable save fixes in this branch.

## Credential service and request costs

With owner approval the isolated Windows release test timed the first
entry construction and missing lookup at 643.4 µs. It then stored and
read a synthetic answer, deleted it and confirmed absence. The identifier
used a unique temporary directory and a review prefix. This measures
client first use on this machine, without restarting the Windows service.

A separate mock delays retrieval by 25 ms and exercises concurrent
windows, cancellation, restart, path changes, origin changes, rollback,
unavailability and failed writes and deletion. It runs via the blocking
pool. The async test continues polling while the mock sleeps. This gives
no native macOS or Linux timing and no bound on OS service latency.

One sequential optimized run after the Windows capture harness exited
gave the following elapsed times. The request test includes a loopback
listener and validates the header on every GET. The variable test includes
both passes and wire plan construction.

| Work | Total ms | Mean per iteration |
| --- | ---: | ---: |
| 1,000 plans with 100 header fields and 100 variables | 165.162 | 165.16 µs |
| 100 authenticated GETs | 95.169 | 0.952 ms |
| Populate 100 jars with ten cookies each | 1.382 | 13.82 µs per jar |
| 10,000 cookie lookups with isolation assertions | 14.849 | 1.485 µs |

## Verification

- Formatting passed. Clippy denied warnings for software and glow,
  including the review configurations. Locked test suites passed 72
  software and 71 glow tests. Both locked release builds succeeded.
  The opt-in native test ran separately.
- The production save tests exported 20 persistence cases and six auth
  variants. These include ordinary variables, versioned Ask instructions,
  inherited Basic, explicit No Auth, Bearer, API Key and Digest plus
  preserved unsupported OAuth metadata. The offline checker accepted all
  26, four original Postman fixtures and two earlier generated examples.
  All 32 also passed a duplicate-key check. Missing info, missing item and
  an invalid request failed as expected. No official Postman app was run.
- Session tests inspected every file left in the disposable session
  directory after loopback responses echoed raw and encoded credentials,
  query API keys and cookies or issued a login value. None of the tested
  canaries appeared. A deliberately authored header literal remained.
  Restoring retained status with an omission notice and no network replay.
  The tests cover disabling response persistence and confirmed clearing.
  This scan covers surviving files and cannot prove that arbitrary
  response content is safe or inspect transient OS storage.
- The final Windows production executable passed startup routing, focus,
  five-window and close smoke checks. The README loopback server returned
  200, 404 and 104,857,600 bytes on the large route. The delay route timed
  out as intended with a two-second client limit. Automated desktop tests
  exercised Escape cancellation, conflicting writes and shared edits.
  Manual pointer, clipboard, scaling and native dialog walkthroughs remain
  unverified. OpenGL runtime, macOS and Linux were not exercised.

## Repeat locally

Use the repository's Windows toolchain setup. Run the capture commands
on disposable profiles. The native test needs separate consent because it
creates and removes a Credential Manager entry.

```powershell
cargo build --release --locked --features review
New-Item .local/m2c -ItemType Directory -Force
Copy-Item target/release/packetkite.exe,target/release/kite.exe .local/m2c
cargo build --release --locked
python -B -X utf8 tools/session_windows.py --access --capture
python -B -X utf8 tools/session_windows.py --access
python -B -X utf8 tools/workspace_windows.py --measure
python -B -X utf8 tools/workspace_windows.py --m2c --stability 6
cargo test --release --locked --features review --test access release_access_measurements -- --ignored --nocapture
```

Window and cycle logs land under `.local/workspace`. To reproduce the
production JSON checks, set `KITE_EXPORT_CASES` and `KITE_EXPORT_ACCESS`
to separate empty directories. Run `cargo test --release --locked --test
persistence --test access` and pass the resulting files to
`python -B offline/check_postman.py`. See [architecture](../ARCHITECTURE.md)
for credential scope and [privacy controls](../README.md#sessions-and-privacy).

## Final M2c consolidation review

The follow-up on `26168766ba68e4561fb3f4bad68df84c5679dd8c`
exercised 14 cross-origin redirect cases (host change or port change
with Basic, Bearer, header or query API key, Digest, manual Authorization
or a protected query variable). The second loopback listener received
no request. An isolated policy test rejected HTTPS downgrade. Mock vault
coverage now includes a hostname change in addition to port and file changes.

The existing shutdown, no-replay, literal preservation, cookie boundary
and authentication tests ran again. Additional assertions inspected
Debug output, queued file writes, save conflict diagnostics and surviving
temporary files. Response Debug now exposes only status and byte count.
Transient filesystem writes are assessed by reviewing the writer inputs
and scanning completed test directories. No OS-wide file tracing was used.

The store previously retained an empty jar per distinct path even when
the document had been released. It now releases unused empty enabled
jars. A regression with 1,000 different paths retains only a disabled
jar, a populated jar and an outstanding reference, then drops the last
of those when released. Session cookies still survive closing a window.

The extended ownership run uses this correction, plus jar and credential
counters, in a separate immutable review executable. Reproduce with
`python -B tools/workspace_windows.py --m2c --extended-counts --thousand
--regions --ownership --stability 7`. The extended data belongs to
the subsequent TLS measurement report. The regular regression runs
passed 75 software and 74 glow tests. The opt-in credential write test
was left out of the follow-up.
