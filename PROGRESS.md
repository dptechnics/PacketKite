# PacketKite handoff

## Dependency integration · 2 January 2027

Combined #25–#28 for hyper-util 0.1.23, pkcs8 0.11.0, base64 0.23.1
and brotli 9.1.6. Updated third-party notices. PKCS#8 loading uses the
borrowed type and retains the existing limits. The new Brotli test
checks a binary response and the 4 MiB decoded limit. After a 403 on
the AppImage runtime request, the workflow uses its read-only token
for the pinned asset. The digest check is unchanged.

The packager now selects the resolved alloc-no-stdlib version. The
local inventory of 269 dependencies included the 3.0.0 sibling license
byte for byte. Temporary tests ignored a stale 2.0.4 cache and rejected
missing, ambiguous and mismatched sources.

Windows GNU passed formatting, strict Clippy, 180 tests, six offline
exports and the locked release build. Private working set measured
10,813,440 bytes at one window and 31,567,872 at five. Loopback HTTP
returned 200/68 bytes, 404/71, a delay timeout and 200/104857600.
The socket smoke verified 19 bytes, pong, close 1000 and no automatic
connection on restart. The published beta.3 files are unchanged.

## Beta.3 publication

Published [v0.1.0-beta.3](https://github.com/dptechnics/PacketKite/releases/tag/v0.1.0-beta.3)
as Latest from [7364df9](https://github.com/dptechnics/PacketKite/commit/7364df9).
Verified the notes and all nine asset hashes against the tested candidate
from [the release workflow](https://github.com/dptechnics/PacketKite/actions/runs/53132347621).
The later dependency changes in #24 and #29 are outside this release.

## Direct XML dependency

Replaced the direct xml-rs dependency with xml 1.4.0 to supersede #21.
The packaging inventory included the original MIT license byte for byte.
The optional Glow renderer still builds gl_generator with xml-rs 0.8.29.
No packaging exemptions or application code changes were needed.

Windows GNU passed formatting, strict Clippy, 179 tests, six offline
export checks and the locked release build. XML coverage includes
namespaces, mixed content, CDATA, malformed input and DTD rejection.
Private working set measured 11,128,832 bytes at one window and
31,412,224 at five. Loopback HTTP returned 200/68 bytes, 404/71 bytes,
a delay timeout and 200/104857600 bytes. The socket smoke verified
19 bytes, pong, close 1000 and no automatic connection on restart.

## Dependency review after the beta.3 draft

Reviewed #15–#20, #22 and #23 together. The four Actions revisions
match their upstream version tags. The six direct Rust updates retain
the existing license options. The new transitive packages support
compression, directory monitoring and Digest authentication. The
xml-rs update in #21 is excluded because its archive lacks a standalone
license file and the packaging check rejected it on Windows and Linux.

On Windows GNU, the combined locked release build passed the isolated
workspace smoke check. Private working set measured 11,108,352 bytes
at one window and 31,698,944 at five. Loopback HTTP checks returned
200/68 bytes, 404/71 bytes, a delay timeout and 200/104857600 bytes.
The socket check sent 19 bytes, handled pong and close 1000, and
confirmed no reconnect on restart. The existing beta.3 draft remains
at 7364df9. Its verified downloads predate these dependency changes.

## Beta.3 candidate · 1 January 2027

Reproduced issues #2–#11 in eleven failing Windows regression cases
before applying fixes. Added a twelfth case for the lazy body flag after
reopen. The transport, source patching and failure boundaries are described
in ARCHITECTURE.md. Added issue forms (#12) and monthly grouped Cargo
and GitHub Actions updates (#13). Parsed all three YAML files and
checked their structure locally. No new application dependencies.

Windows GNU Rust 1.100.1 passed formatting, strict all-target Clippy,
the locked release build and 179 tests with eight ignored. Six exported
collections passed the independent offline checker. The isolated Windows
release harness measured 11,227,136 bytes private working set with one
window and 31,313,920 with five. It returned to one window. The socket
smoke sent 19 bytes, handled pong, verified 10,000 additional frames and
closed with code 1000. No automatic reconnect occurred after restart.
The HTTP loopback peer returned 200/68 bytes, 404/71 and 200/104857600.
The delayed request timed out as expected. Tests used temporary files.
Manual physical display, screen reader, Wayland and native RPM installation
checks remain outstanding. Hosted CI validates both renderers, native
packages and the beta.2 MSI upgrade before the release draft.

## Main branch protection

Ruleset 30966642 requires an up-to-date pull request and four native
GitHub Actions checks. No bypass actors are configured. Run 52939261634
lost its macOS runner to hosted capacity limits. In run 52939096209,
publishing beta.2 triggered a tag push and a redundant draft attempt.
For tag pushes, the workflow now leaves an existing release intact and
exits successfully after verification. Main still rejects duplicate drafts.
Publishing remains manual.

## Beta.2 release

Published [v0.1.0-beta.2](https://github.com/dptechnics/PacketKite/releases/tag/v0.1.0-beta.2)
as Latest from 78dab12. All seven [workflow jobs](https://github.com/dptechnics/PacketKite/actions/runs/52933980702)
passed, including the Windows MSI upgrade, repair and removal. Both
renderer suites together passed 335 tests on Windows and 333 each on
macOS and the two Linux architectures. All nine assets passed provenance
verification. The downloaded set matched the eight manifest entries,
416 tracked source paths and 503 portable files compared with the MSI.
The portable upgrade preserved the collection and index.

## Beta.2 preparation

[Hosted validation](https://github.com/dptechnics/PacketKite/actions/workflows/native.yml)
replaces the manual self-hosted workflow. See [packaging](packaging/README.md)
and [release notes](RELEASE_NOTES.md). The first hosted check exposed
a Clippy module-order failure on Rust 1.101.0. The session test module
now follows the production items. macOS passed both test suites and
the release build at 5c6f0aa. Windows passed both suites and built
the MSI, but source verification caught CRLF conversion of Cargo.toml.
Reproduced with core.autocrlf=true and confirmed that disabling conversion
for git archive alone restores the original blob.

[Ubuntu ARM64 run](https://github.com/dptechnics/PacketKite/actions/runs/52931741747/job/163876036913)
at 5c6f0aa passed 333 tests across both renderers, verified the DEB
and archive and installed and removed the DEB. Two Xvfb windows had
14,380 KiB private clean, 4,468 KiB private dirty and 29,956 KiB RSS.
The [Linux x64 run](https://github.com/dptechnics/PacketKite/actions/runs/52931741747/job/163876036906)
also passed 333 tests and compared RPM and AppImage executable bytes
with the installed DEB. Two Xvfb windows had 16,276 KiB private clean,
4,516 KiB private dirty and 32,548 KiB RSS. These are individual samples.
The release assembler rejected an incorrect version tag, changed
binary and an unexpected source file in local negative tests.

Local Windows GNU checks on 31 December 2026 passed formatting, Clippy,
the software release build, 168 tests and six offline exports. Three
download publication checks failed under filesystem restrictions and
passed with regular Windows file access. The release smoke harness
measured 11,014,144 bytes of private working set at one window and
31,678,464 at five. The WebSocket harness timed out before connection
once and passed on retry with 19 bytes, pong, close and no reconnect.
HTTP loopback returned 200/79 bytes, 404/82, 200/104857600 and a
two-second delay timeout. These are local observations. Hosted job
logs provide the per-commit platform results. Wayland, physical displays,
native RPM installation and macOS distribution remain untested.

## Windows beta preparation

The first Windows candidate uses Cargo version 0.1.0-beta.1 and numeric
MSI version 0.1.0. About reads the package version. See [release notes](RELEASE_NOTES.md)
for scope and [installer evidence](measurements/RELEASE_CHECKS.md) for
the preceding 0.1.0 build. The offline validation kit remains local.
The history scan included 35 commits, 767 file objects and OCR of 149
PNG images. Flagged credential patterns were synthetic test inputs.
The Windows release build remaps local source paths.

## Windows follow-up

[Both accessibility APIs](measurements/RELEASE_CHECKS.md) found zero
PacketKite controls and detected the reference child. Two authorized
MSI runs passed installation, repair, synthetic upgrade, downgrade
rejection and removal. The first combined cleanup assertion failed.
The instrumented repeat confirmed exact machine PATH restoration, no
registration and no installation directory. See the report for limits.

## Release checks for 4bd0f12

[Evidence and reproduction](measurements/RELEASE_CHECKS.md). Formatting,
all-target Clippy and locked software release build passed. Software passed
168 tests and Glow 167 with eight opt-in tests skipped each. The new
Socket.IO 4.8.1 opt-in test passed separately. Portable replacement and
MSI payload comparisons passed. Windows UI Automation found no child
controls. Keep release blocked pending accessibility work, MSI lifecycle,
signing, physical DPI, screen reader, Postman and other platform checks.

## Desktop usability review

[Findings, release measurements and captures](measurements/UX_REVIEW.md).
Request Settings now includes redirects, cookie handling and TLS. New
Cookies and Timing views use bounded live metadata. The request editor
keeps its selection across layout switches. Added shortcut discovery,
URL selection, compact controls and clearer save and download labels.

Windows x64 software release, formatting and all-target Clippy passed.
Locked tests passed 167 software and 166 Glow, seven opt-in cases skipped
per backend. Six offline exports passed. Native loopback checks covered
response inspection, resize, five windows, WebSocket send and restart.
Release gates in the decision review remain open.

## Script notice

The owner requested a non-blocking warning in place of the explicit
confirmation in DESIGN.md §3.1. Send and Connect no longer require a
checkbox. Learn more opens local help. Scripts remain inert and preserved.
The design file is unchanged. Existing variable and authentication checks
still apply.

Windows x64 software release, isolated desktop and temporary profile.
One Send with a local pre-request script produced a single GET and 200 OK.
The help popup opened in place. Connect with an inherited script passed
19-byte send, pong, close 1000 and disconnected restart. Both source
copies remained byte-identical. Private working set was 10.109 MiB before
HTTP selection and 12,595,200 bytes after WebSocket send. README loopback
smoke, formatting, Clippy, release build and 165 enabled tests passed.
Seven opt-in cases skipped. Other platforms and Glow were not rerun.

## Completion pass on feature/m5-distribution

[Review by decision and release measurements](measurements/DESIGN_REVIEW.md).
Formatting, locked all-target Clippy with warnings denied, software release
build, 164 software tests and 163 Glow tests passed. Seven opt-in tests
skipped per backend. Six generated files passed the offline checker.
A 120,000-frame desktop soak exposed timeline growth. After bounding UI
identities and visible rows, final private WS fell from 122.78 to 14.33 MiB.
Both runs passed ping, close, restart and unchanged-source checks.

Shared binary layouts, response page highlights, OpenAPI choices, common
structured parameters, example conversion and isolated binding recovery
supersede the corresponding earlier limitations. Added private native
workflow, inventory provenance, installer sequencing and package checks.
Native foreign platforms, actual installation, independent consumer
applications, notice approval, signing and service deployment remain open.
No publication, merge, installer execution or system changes.

## Windows development build

[Desktop review and compatibility](measurements/DESKTOP_VALIDATION.md).
Windows Rust 1.100.1 passed formatting, locked all-target Clippy with
warnings denied, 160 software tests, 159 Glow tests, seven opt-in cases
skipped per backend, and the locked software release build. Independent
Postman checker passed five generated files. New tests include finite
and disabled retries, percent escaping of prompted parameters and safe
JSON substitution in Socket.IO namespace auth. All prompts are resolved
on a dispatch copy.

The first private build at 5fd6201 assembled an MSI, portable ZIP and
tracked source ZIP. Verified checksums, source rebuild using cached
dependencies, installer tables and portable socket smoke. The inventory
covers 259 crates with 11 requiring manual notice review. No installation,
live update traffic, publication or merge. Packaging remains provisional.

## Distribution engineering and cross-feature review

Added one process-level signed release check with an isolated TLS client,
Help refresh and a compile-time key gate. The development build remains
offline. Local tests use ephemeral signing keys, fake transport, timeout,
shutdown, concurrent HTTP, signature rejection, target selection, expiry
and stable version ordering. No live feed, signing, install or publication.

The updated socket timeline pages through 4 KiB slices and releases its
lock before painting. Socket.IO supports multiple attachment lines and
explicit empty-array ACKs. tools/socket_windows.py drove the x64 release
GUI through a 19-byte binary send, pong and close 1000 on loopback.
Private working set was 11,472,896 bytes before Connect and 12,623,872
after Send. No reconnect over 1.5 s after restart, unchanged input bytes.
Earlier M3 limits on preview length, single attachment and ACKs are
superseded. Remaining limitations in the earlier reports still apply.

## OpenAPI implementation and review

Windows x64. Built from the WebSocket checkpoint 73341a0. Locked tests
passed, including JSON/YAML 3.0.4, 3.1.2 and 3.2.1 loopback requests,
local reference resolution, cycles, remote rejection, exact clean YAML,
end markers, conversion, variant saves, no-op saves and operation removal.
Formatting, Clippy and release build passed. The isolated Windows build
opened with-extension.yaml and showed listDevices, Ask on use, a variant
and Live telemetry. The temporary file remained unchanged. One launch
took 319.8 ms to visible, 10.305 MiB private working set before selection,
0 CPU seconds measured across 2 s after selection. After tightening
expansion bounds and tag search, reran Clippy and contract tests.

Limits include conservative YAML syntax, first server, first media type
and first security alternative, simple scalar parameters and example
arrays. Missing bindings disable saved overrides and require manual
source reconciliation. No full schema form, reassignment wizard, complex
object serializers or comprehensive conversion of examples. Native
dialogs and external consumers need more coverage. Other platforms unrun.

## M3 implementation and review

M2f reviewed against §2.20 and the recorded trials. Retain the visible
256-entry stop, conservative omissions, completed-only export and isolated
Windows chooser. These bounds and late-dialog behavior remain relevant.
Earlier platform and M2 limitations still apply.

Windows x64, offline. Formatting, Clippy with warnings denied, locked
tests (149 passed, seven opt-in) and locked release build passed. Two
additional socket integration cases and a history pressure test passed
separately. Includes two failed retries then recovery, auth pause, 10,000
messages with concurrent HTTP, oversized rejection, control interleaving,
WSS after HTTPS cookie login, isolation, direct Socket.IO protocol peer,
mixed moves and exact binary bytes. The source-size test now uses real
disk bytes for its 32 MiB boundary. Loopback smoke returned 200/79,
404/82, 200/104857600 and expected delay timeout. Release GUI opened a
disposable mixed fixture and showed the 19-byte message disconnected.
One launch took 185.5 ms to a visible window, private working set 10.285
MiB with file open before selection, 0 CPU seconds measured over 2 s
after selection. File unchanged on exit.

Limits pending further work include inline layouts per connection, single
outgoing Socket.IO attachment, no server ACK reply editor, a 4 KiB
timeline preview, and edits to triggers taking effect on next Connect.
No third-party Socket.IO implementation, long-duration soak, full GUI
interaction matrix, Linux or macOS run. No external traffic or publishing.

## M2f review checkpoint

Implementation and Rust regressions at `777c8e5` on
`feature/m2f-logbook-har`. Local master remains at M2e.1 `53def24`.
[Report, measurements and screenshots](measurements/LOGBOOK.md).

* Software 142 and glow 141 enabled tests passed. Release integration
  tests passed 38 plus two standalone workloads and 11 Logbook tests.
  Independent HAR controls passed. Postman compiled rules accepted 44
  documents and rejected three malformed cases.
* Windows isolated automation covered a five-window session, two tabs,
  250 entries, large export, cancellation, Clear, resize and restart.
  The Windows HAR chooser runs in a short-lived invocation of the same
  executable to isolate observed native dialog handle growth.
* Warm median 38.782 ms. Empty private WS 9.703 MiB. Recording-on 100
  MiB trials peaked at most 5.605 MiB above ready private WS. Repeated
  clears released scratch data and held handle counts steady.
* Owner review pending. Confirm privacy trade-offs, the 256-entry stop,
  snapshot policy and picker lifetime. Other OS and third-party HAR
  readers remain unverified. Stop here before comprehensive M2 review.

## Final M2e.1 pass

Stop for review on `feature/m2e-body-editors-response-viewers`. Master
remains M2d at `95b9129c54cc5e61aa1338b632a166d5f792beb4`. Started from
`4bb5bb2`. Transport, storage and Unicode changes are in `45cb706`.
Desktop selection, layout, size warnings and search are in `b945cfc`.
Fault injection, native Windows automation and benchmark tools are in
`c464cab`. [Final evidence and outstanding items](measurements/BODIES_1_FINAL.md).

Windows passed 130 software, 129 Glow and 31 selected optimized tests.
The supplied checker accepted 44 cases and rejected three malformed
controls. Native automation exercised editing, undo, redo, formatting,
loopback POST, restart and replacement after a four-page drag. Dense
JSON improved from 27.309 to 2.406 ms median. Warm empty startup was
42.379 ms. The Windows direct-download stage passed forced termination.

Review the Windows hard-link prerequisite, partial cross-page inactive
match highlighting, Unicode limitations, native interaction coverage,
and higher retained-download and multipart medians. Additional allocation
work, first-launch diagnosis, extended CBOR, actual Postman, cross-platform
and high-DPI checks are deferred. No merge or publication. M2f is untouched.

## M2e.1 review

Remain on `feature/m2e-body-editors-response-viewers` with master at
M2d. Started from `de201d2`. Changes cover session preview ownership
and spool privacy (`d0e9ad7`), editable snapshot reuse, bounded history,
counted response search and linked CBOR/XML inspection (`0d5443c`),
plus regression and measurement tools (`6677831`).

[Report, raw data and 25 release captures](measurements/BODIES_1.md).
Windows passed 119 software, 118 Glow and 29 selected release tests.
All 44 offline collections passed and three invalid controls failed.
Direct 512 MiB and 1 GiB downloads passed byte verification.
The 10 MiB JSON publication workload dropped from 84.12 to 63.01 MiB
peak commit. The original combined workload still reached 95.41 MiB.
The 40% goal remains unmet. Review dense syntax layout, slower 100 MiB
transfers, first-launch latency, request text page selection, search
coverage and outstanding manual and cross-platform checks. Stop here
for review. M2f has not started.

## Earlier M2e checkpoint

Follow DESIGN.md §7. Stop for architectural and functional review on
`feature/m2e-body-editors-response-viewers`. Local master was fast-forwarded
from `e1759d5291d2e85574f2edf3308062b9faa832ca` to M2d at
`95b9129c54cc5e61aa1338b632a166d5f792beb4`. No blocking finding in the
final review of imported TLS policy, key consent, connection isolation,
secret handling, required hybrid negotiation or experimental MTC labels.
All 84 enabled software tests passed before consolidation.

[M2e evidence, limits and screenshots](measurements/BODIES.md) cover
source-preserving body editing, file approvals, bounded streaming,
read-only response views, search and export. Windows passed 104 software
tests, 103 glow tests and 24 optimized integration tests. The offline
checker accepted 44 cases and rejected three malformed controls.
Review large source copy costs, partial structured editors and platform
coverage before consolidation. M2e remains separate. M2f has not started.

## Backlog after M2d

- HTTP/2 connection reuse
- Password-protected mTLS connection reuse
- TLS session resumption
- PKCS#12 support
- Certificate revocation inspection
- Hardware-backed private keys
- Full Merkle Tree Certificate support when practical
- Remaining Linux and macOS validation

## Prior evidence

[M2d evidence and captures](measurements/TLS.md) cover TLS inheritance,
local mTLS bindings, trust checks, isolation, live peer inspection and
hybrid negotiation with classical authentication. Experimental MTC
recognition is limited to marker syntax. Windows passed 84 software and
83 glow tests, both locked builds and nine optimized TLS tests. All 33
positive offline cases passed and three invalid controls failed as
expected. Linux, macOS and interactive OpenGL remain unverified.

[Final M2c checks](measurements/ACCESS.md#final-m2c-consolidation-review)
passed 75 software and 74 glow tests after tightening response diagnostics
and releasing unused empty cookie jars. The 1,000-cycle ownership review
found +6.371 MiB private commit, mostly in the first 200 cycles. All
secondary surfaces were freed and tracked document state cleared.
The owner of the remaining large allocations is unresolved.

## Earlier checkpoints

M2b was fast-forwarded into master at
`e0c0101dd4759efd2244d50d0692b8b188589b2b` after 60 software tests
and a locked release build.

M2a approved and fast-forwarded into local master at
`098c42537c9f1baca39684fcf011e54ae44e24d3`. The master software suite
passed 48 tests and the locked release built. M2b was reviewed on
`feature/m2b-session-editor`. See [M2b evidence](measurements/SESSION.md).

[M2a offline review](measurements/M2A_OFFLINE.md) · 20 positive and three
negative compiled-rule checks passed. Software passed 48 tests and glow 47.
In three fresh 100-cycle runs all documents and sidebar rows were released.
Settled private commit increased across the runs. Memory attribution and
direct original-schema validation remain open. See also the
[earlier byte-preservation fix and 300-cycle baseline](measurements/M2A_VALIDATION.md).

- [x] M0 Native shell and TLS path, Windows review build
- [x] M1 Postman file test, Windows review build
- [x] M1a Software renderer evaluation on the experimental branch
- [x] M1b Sidebar and windows · approved on master
- [ ] M2 Everyday HTTP
  - [x] M2a Organization · approved on master
  - [x] M2b Session and layout · Windows review build
  - [ ] M2c Authentication and variables
  - [ ] M2d TLS diagnostics
  - [ ] M2e Bodies and viewers
  - [x] M2f Logbook and HAR implementation (pending review)
- [ ] M3 WebSockets
- [ ] M4 OpenAPI
- [ ] M5 Distribution and updates

## M2b Windows review · 21 December 2026

- Software remains the default. Locked tests passed 60 software and 59
  OpenGL cases. Both release builds, formatting and all four Clippy
  configurations passed offline. The offline checker accepted 26 files
  and rejected three controls.
- A counted loopback POST restored the edited draft and previous result
  with no replay. Fifty saved tabs loaded one document. Fifty previous
  results triggered one preview read. The 100 MiB loopback download retained
  a 512 KiB partial preview. Session content is sensitive plaintext.
- Twenty warm launches reached the empty editor in 41.60 ms median,
  58.63 ms p95. Mixed-session previous result p95 was 77.04 ms.
  Private WS was 9.60 MiB empty, 15.34 MiB with one 2 MiB file and
  29.07 / 34.81 MiB for five empty / shared windows.
- Settled private WS increased 4.28–4.86 MiB over three sequential
  100-cycle trials. Tracked objects drained. The final review build released
  the measured secondary surface in all 100 cycles while private commit
  rose 4.50 MiB. See [measurements and
  ownership evidence](measurements/SESSION.md) for attribution limits.
  Linux, macOS, interactive OpenGL, physical input and DPI review remain open.
  No M2c work.

## M2a Windows review · 20 December 2026

Verified a clean M1b branch at `10f54f49c1ed82035bf213fcd11fbba6bd22fad8`,
fast-forwarded local master and passed the default locked release build and
28 tests there. Work continued on `feature/m2a-collection-editing`. No
M2b work, fixture changes or DESIGN.md changes.

- Added native collection creation, temporary first save and close handling,
  inline names, duplicate hints, filter, drag ordering, subtree transfers,
  deletion and removal confirmations, conflict protection and Save As.
- Destination-first moves retain both source revisions. Fault injection
  covered preparation, both stages, both replacements, compensation failure
  and external changes. Verified byte-for-byte rollback and preservation
  of active jobs on failed deletion. Successful deletion cancels jobs from
  shared bindings even before another window redraws.
- Windows tests passed on software (43) and glow (42), along with formatting,
  Clippy with warnings denied and locked release builds. Both native save
  dialogs opened and cancelled without creating files. Independent Python
  checks passed on generated new and edited documents. Pinned official
  schema and independent Postman SDK checks remain outstanding because the
  downloads were not permitted. No runtime network dependency was added.
- [Evidence, limitations and ten captures](measurements/EDITING.md).
  Median 2 MiB file open was 7.097 ms. Five windows sharing it used 34.43
  MiB. The follow-up 100-cycle run showed fluctuating retained working set
  and stable handles. Profile heap behavior before treating this as resolved.
- Still unverified on Linux and macOS. Repeat interactive native chooser,
  overwrite, mixed-DPI drag, accessibility, interrupted-drive and full glow
  multi-window checks. Temporary session restoration remains M2b.

## M1b Windows review · 19 December 2026

Local branch `feature/m1b-workspace` starts at the approved software default
`7c920f4`. Global paths persist in manual order. Local membership is per window.
The kite launcher routes directories and individual files into one session.
Native windows share documents and appearance. Request tabs own independent
transport and response state. Modified close, discard and collection save
work across views. OpenAPI is discovery only. No M2 work or DESIGN.md changes.

- Locked release builds and tests passed on software (28) and glow (27).
  Formatting and Clippy with warnings denied passed, including review feature
  Clippy checks for each renderer. A Windows access error reproduced during
  settings replacement. Added bounded worker retries, then reran both suites.
- Five cold concurrent launches elected one owner. Relative Unicode reopen
  restored a minimized window. Invalid arguments failed without disrupting
  the owner. Created five native windows, closed four, checked the saved index
  and observed clean exit. Glow received a single-window launch smoke check.
- [Evidence, raw samples, test boundaries and eight images](measurements/WORKSPACE.md).
  Empty private working set medians at one, three and five windows were
  9.42, 19.22 and 28.86 MiB. Five windows with the same 2 MiB file used
  34.18 MiB versus 53.01 MiB with distinct files. Median instrumented URL
  focus was 16.29 ms. The response cache now enforces the shared 8 MiB cap.
- Remaining validation includes interactive foreground behavior, native
  picker and clipboard, platform accessibility and scaling, glow multi-window
  parity, macOS and Linux. Repeat the delayed-save, shared edit, directory
  reactivation and discard tests with POST bodies, WebSockets and folder
  changes as those features land. The proposed Save As action is outstanding.

## Review checkpoint · 18 December 2026

Stopped after M1. No commits or publication. DESIGN.md and the supplied fixtures are unchanged. See [build instructions and manual smoke checklist](README.md), [implementation boundaries](ARCHITECTURE.md) and [Windows measurements and screenshots](measurements/README.md).

- [x] Native Windows release launched with the isolated review harness. Captured focus, nested request, loopback response and HTTP 200 alongside Not saved.
- [x] All 16 tests passed. Coverage includes 200, 404, delayed cancellation before headers and during streaming, 100 MiB counted with a bounded preview, serving-connection TLS 1.3 chain and hybrid group, duplicate keys, byte-preserving no-op and one-token saves, missing files, conflict during stalled persistence, retry without replay and newer edits remaining dirty.
- [x] Isolated egui input tests exercise URL focus, long paste and copy, Tab, empty header focus, long header value, scrolling, nested tree selection, structured URL protection, Ctrl+S, Ctrl+Enter and Esc.
- [x] cargo fmt --all -- --check, cargo clippy --all-targets --locked -- -D warnings, cargo test --locked and cargo build --release --locked passed. The normal executable has no review probes.
- [ ] Private working set remains above the 30 MiB goal. See the renderer investigation before selecting a backend for release.
- [ ] Manual native picker, OS clipboard, physical DPI transitions, Linux and macOS checks remain. No independent Postman import or schema validation was run.
- [ ] Await review before M1b. Preserve the document and dispatch boundaries when adding shared file identities and independent window state.

### Renderer follow-up · 19 December 2026

[Windows renderer measurements and raw samples](measurements/RENDERER.md) cover native controls, OpenGL, DX12, Vulkan, software, font stress and up to five native windows per process. M1 measured 57.03 MiB median private working set. Bare WGL measured 59.87 MiB. The isolated software scene measured 8.27 MiB and needs full application and cross-platform validation. The 30 MiB goal and the 300 ms median warm focus goal remain open.

Native picker cancellation and opening a disposable fixture passed in an isolated rfd release harness. The toolbar path remains manual. Windows denied a private clipboard station, so only egui-level clipboard checks passed. Formatting, Clippy, 16 tests and the normal release build passed. No production renderer change. Stopped at M1 for review.

### Appearance follow-up

The original screenshots used the review-only KITE_DARK override. The normal executable now provides a System / Light / Dark toolbar menu. The earlier performance results and screenshots predate this change.

The release-mode isolated egui test clicked the menu and wrote all three preferences. Two launches per saved selection of the normal Windows release (SHA-256 `9349D91843E0DB0D94F5F20D3AE8ED77C3CB939DC27EA45257FA1AFFEC09EFDB`) used temporary AppData roots. The startup diagnostic reported System → Light, Light → Light and Dark → Dark on both launches with Windows reporting Light. Synthetic OS changes and native title-bar commands passed in tests. Physical OS theme switching, title-bar rendering, additional native windows and non-Windows platforms remain unverified. No M1b work started.

### Recovery verification · 19 December 2026

The workspace had no Git commits for a source comparison. Stable Rust 1.100.1 passed formatting, locked all-target Clippy with warnings denied, all 16 locked tests and the locked release build offline. The Windows executable matched the full SHA-256 above. With temporary AppData it reported System → Light and responded after five seconds. One sample measured 126.98 MiB total working set and 151.25 MiB private committed memory. Neither measures private working set.

The README loopback example returned 200, 404 and 104,857,600 bytes on /large to curl. A two-second client timeout interrupted /delay before headers. Automated tests covered application cancellation, bounded preview, fixture preservation, conflicts and retry. The full manual desktop checklist, physical DPI changes, native clipboard, Linux and macOS remain unverified. M1 remains the review boundary.

### M1a architectural review · 19 December 2026

On experiment/software-renderer from 127b82a, the complete shared M1 editor runs through default eframe/glow or optional software rendering. [Report, screenshots, release hashes and raw evidence](measurements/SOFTWARE_RENDERER.md). Windows 1280 × 800 production median private working set was 9.17 MiB software and 57.34 MiB glow. Software warm review focus was 16.23 / 20.93 ms median / p95. Software reached 37.20 MiB at 4K and 36.02 MiB with five review windows.

Formatting, four Clippy configurations, locked release builds and 17 glow / 18 software tests passed. Both builds handled native picker cancellation via a synthetic shortcut, theme reloads and loopback transfers. No clipboard access. Native clipboard and IME, accessibility, physical scaling, power, Linux and macOS remain open. Both builds showed missing Japanese glyphs. Retain glow by default pending review. No M1b work, merge or publication.

### M1a approved

Fast-forwarded master to ddd9432 and adopted software by default. Both locked release builds and test suites passed (18 software and 17 glow). OpenGL remains available via --no-default-features --features glow pending native platform, accessibility, input, scaling, font and energy checks described in ARCHITECTURE.md.
