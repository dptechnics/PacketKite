# M2b Windows x64 review

Local branch `feature/m2b-session-editor`, based on approved M2a
`098c42537c9f1baca39684fcf011e54ae44e24d3`. Results accompany the code
in this commit. Machine details from the [workspace baseline](README.md)
are Windows build 26300, Core Ultra 7 155H, Intel Arc Pro 32.0.101.8804
and RTX 500 Ada Laptop 32.0.15.9713. Software release at 1280 × 800,
100% scale, outside a debugger. Each harness creates a private desktop
and disposable profile. Runs were sequential with no concurrent builds
or benchmark processes. No working set trimming. Working set includes
shared pages and private commit can include nonresident pages.

## Native release captures

The review executable uses the normal application, session reader and
software renderer. It selects views programmatically and captures the
client framebuffer. The profile uses a disposable handoff copy, temporary
loopback URLs and generated response data. The structured screenshot
shows an unsaved change to the second tag.

| Restored session and previous result | Alternative orientation |
| --- | --- |
| [![Stacked](session/stacked.png)](session/stacked.png) | [![Side by side](session/side.png)](session/side.png) |
| [Parameters](session/query.png) | [Structured URL change](session/structured.png) |
| [Collection settings](session/settings.png) | [Search for devices](session/search.png) |
| [Dark editor](session/dark.png) | [1024 × 700 with sidebar hidden](session/compact.png) |

## Startup and lazy reads

[Raw production launches](session/startup.csv). Timing starts immediately
before launching each process, including initialization, IPC leadership,
preferences, Global and manifest loading. The opt-in marker records UTC
time when the editor has run with both preferences and Global ready, then
when the active previous result has completed reading. These are UI frame
milestones. They exclude marker file IO and do not measure screen scanout.
Trial zero is the first launch of each case. The OS cache was not cleared,
so physical disk-cold timing remains unverified. Warm p95 uses nearest rank.

| Scenario | Editable ms | Result ready ms | Private WS MiB | Commit MiB | Total WS MiB | Session bytes | Documents | Body reads |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Empty first | 119.93 | 119.93 | 9.664 | 12.555 | 26.816 | 188 | 0 | 0 |
| Empty warm median | 41.60 | 41.60 | 9.660 | 12.730 | 26.918 | 188 | 0 | 0 |
| 10 temporary | 53.80 | 53.80 | 9.949 | 12.988 | 27.332 | 1,297 | 0 | 0 |
| 50 temporary | 42.33 | 42.33 | 9.738 | 12.555 | 27.000 | 5,777 | 0 | 0 |
| 10 saved | 56.01 | 56.01 | 10.227 | 13.359 | 27.723 | 3,167 | 1 | 0 |
| 50 saved | 55.10 | 55.10 | 10.246 | 13.359 | 27.742 | 15,127 | 1 | 0 |
| 1,000-request catalog | 57.78 | 57.78 | 14.859 | 18.742 | 32.336 | 485 | 1 | 0 |
| 50 × 4 KiB | 42.01 | 58.83 | 10.867 | 14.008 | 28.398 | 222,077 | 0 | 1 |
| 50 × 1 MiB | 46.49 | 60.01 | 12.227 | 15.402 | 29.605 | 26,231,927 | 0 | 1 |
| 1 × 100 MiB | 39.36 | 52.71 | 11.961 | 15.043 | 29.367 | 524,821 | 0 | 1 |
| Mixed first | 60.73 | 72.73 | 10.777 | 14.527 | 28.586 | 1,927 | 1 | 1 |
| Mixed warm median | 58.79 | 71.59 | 10.836 | 14.340 | 28.590 | 1,927 | 1 | 1 |

Over 20 warm launches each, empty p95 was 58.63 ms and mixed p95 was
64.28 ms to edit and 77.04 ms to the previous result. Both met the 300 ms
median and 600 ms p95 startup targets. Empty first-launch memory was sampled
after ten seconds. Other memory samples followed readiness by 800 ms.
Other startup rows are single observations. The catalog timing includes
opening and indexing the document for its active request. No separate
search interaction was timed.

The empty case uses an empty catalog and zero-tab manifest. The mixed case
has two temporary requests, collection settings and one active saved request.
The saved-tab cases reference separate files. The catalog case adds generated
items around the original request for 1,000 requests in 50 folders and 2 MiB.
Disk bytes cover only the session directory before launch. The small and
1 MiB cases use generated results with a 4 KiB or 512 KiB file per tab.
The 100 MiB case uses the actual bounded result exported by a release
loopback test. PacketKite retains the received byte count and flags the
partial preview. Full-body spooling, export and saved-body hash checks
belong to M2e.

The review release switched 100 times across the 50 larger previews,
waiting for each successful response load. [Selection to result](session/latency.csv)
took 33.92 ms median, 35.05 ms p95 and 35.98 ms maximum. This measures a
programmatic switch through the result frame. The read counter reached 101,
including initial selection. [Quarter-second samples](session/switch.csv)
ranged from 11.58 to 12.76 MiB private WS and 14.83 to 16.01 MiB commit.
One second after clearing those tabs, the replacement GET used 11.60 MiB
private WS and 15.50 MiB commit. Normal shutdown reduced the 26,231,927
session bytes to 273 and removed all preview files.

## Window memory

The final production release passed the isolated five-window launch,
forwarding, focus and close smoke checks. [Three fresh trials per case](session/memory.csv)
with 800 ms settling gave the following medians in MiB. The M2a baseline
is the supplied private working set. All windows share one process after
the launch clients exit.

| Data | Windows | Private WS | M2a | Change | Private commit | Total WS |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Empty | 1 | 9.602 | 9.55 | +0.052 | 12.715 | 26.734 |
| Empty | 3 | 19.438 | — | — | 22.609 | 36.684 |
| Empty | 5 | 29.070 | 28.77 | +0.300 | 32.402 | 46.293 |
| Shared | 1 | 15.344 | 15.07 | +0.274 | 18.988 | 33.254 |
| Shared | 3 | 25.219 | — | — | 28.445 | 43.074 |
| Shared | 5 | 34.809 | 34.43 | +0.379 | 37.984 | 52.754 |
| Distinct | 1 | 15.441 | — | — | 18.723 | 33.230 |
| Distinct | 3 | 35.215 | — | — | 38.945 | 53.125 |
| Distinct | 5 | 54.902 | — | — | 59.508 | 72.852 |

The one-file increment was 5.742 MiB against a 15 MiB target. Five windows
sharing the collection added 5.739 MiB over five empty windows. After closing
all file views, one remaining empty window measured 11.414 MiB after the
shared case and 13.020 MiB after distinct files. The process did not return
to its initial footprint. Small differences from M2a are descriptive only.

A separate [idle run](session/idle.csv) measured 9.58 MiB private WS,
12.50 MiB commit and 26.63 MiB total WS after ten seconds. Windows
reported 0.0 seconds of process CPU over the next 60 seconds, below the
0.5% target at the available timer resolution.

## Stability and ownership

The [M2a protocol](M2A_OFFLINE.md) ran in three fresh review processes.
Each started with one idle window. Each cycle opened another native window,
loaded a generated 2 MiB collection and closed that window. After 250 ms
loaded or one second closed the harness required three fresh identical
50 ms samples with expected views, directory targets and zero desktop jobs.
The series uses an intermediate M2b release before the final fingerprint
and query edits. The [fourth run](session/regions4.csv) used 180 ms after close.
The final [ownership run](session/ownership5.csv) includes the SHA-256
change and restores the one-second delay. Compare median
settled samples from cycles 1–20 and 81–100. Deltas use unrounded inputs.

| Trial | Private WS (MiB) | Change | Private commit (MiB) | Change | Handles |
| --- | ---: | ---: | ---: | ---: | ---: |
| [1](session/stability1.csv) | 10.842 → 15.119 | +4.277 | 14.053 → 18.867 | +4.814 | 218 → 215 |
| [2](session/stability2.csv) | 10.908 → 15.768 | +4.859 | 14.764 → 18.840 | +4.076 | 218 → 215 |
| [3](session/stability3.csv) | 10.805 → 15.557 | +4.752 | 14.305 → 19.000 | +4.695 | 216 → 215 |
| 4 | 10.916 → 13.492 | +2.576 | 14.410 → 17.068 | +2.658 | 218 → 221 |
| 5 | 11.178 → 15.932 | +4.754 | 14.775 → 19.279 | +4.504 | 220 → 213 |

Across all 300 primary cycles, loaded → settled state was two → one
registered views, one → zero documents, 1,050 → zero cached rows and
one → zero directory targets. Each sample showed one watcher, one Global
entry, zero active desktop jobs and zero reserved preview bytes. These
are application counters. They exclude runtime threads and do not verify
OS registration success. Settled private commit rose in all three trials,
within the range of the M2a changes (+1.047 to +5.695 MiB).

### Which allocations belong to the renderer?

VirtualQueryEx grouped committed MEM_PRIVATE regions by allocation base.
In trial 4 there were exactly two 4,096,000-byte groups when loaded and
one after closing, every time. The 4,198,400-byte group also disappeared
every time. An additional 4,079,616–4,087,808 bytes in a single allocation
appeared in 12 settled samples. Its size alone cannot identify its owner.

For trial 5 the software review build recorded the first softbuffer pixel
pointer for the newest window. The disposable child log held the address
only during the run. The harness queried that address before and after
closing each auxiliary window. The committed data contains only region
state, type, size and GDI object counts. This check can distinguish the
specific surface allocation from other private allocations of similar size.
It cannot recover call stacks or distinguish address reuse from retention.

In **100 of 100** loaded samples, the pointer belonged to a committed
private 4,096,000-byte region (1280 × 800 × 4). After **every** close,
the address was free (MEM_FREE). GDI objects fell from 23 to 16. Exactly
one 4,096,000-byte allocation remained with the main window. The
4,198,400-byte group vanished at every close. The tracked application
counters matched the three primary trials.

Despite this, median private commit rose 4.504 MiB. A separate 3,928,064-byte
group was present at 20 settled samples starting at cycle 64. Ten of those
samples also had a 3,895,296-byte group starting at cycle 81. Median total
commit in groups of at least 1 MiB rose from 10,362,880 to 15,599,616 bytes
while the median number of private allocation bases fell from 36 to 33.
The auxiliary surface itself was released. The owner of these other
allocations remains unknown.

No speculative renderer changes were made. To attribute residual growth,
compare native allocation stacks at a high and a low settled sample on a
machine with heap analysis tooling. These results do not rule out a native
leak outside the tracked objects.

## Validation

Formatting passed. All-target Clippy passed with warnings denied in software,
glow and both review configurations. Locked suites passed 60 tests with
software and 59 with glow. Both locked release builds and the software
review build succeeded offline. The approved M2a master checkpoint separately
passed its 48 software tests and locked release build.

- A loopback listener received one POST. After the 201 reply, the test
  changed the URL to include a placeholder, quit, reopened the session and
  selected the inactive tab. It restored the edited request and original
  reply. There was no second connection during restore or the following
  150 ms. The synthetic Set-Cookie value was absent from the manifest.
- The large-response test streamed 104,857,600 bytes and saved 524,288.
  A failed replacement after staging preserved the earlier manifest and
  preview. Of 50 references to the same body, only the selected tab loaded
  it. Removing one reference kept the file. Publishing no references
  removed it. A missing preview reported an error and retained the draft.
- Tests exercised first-launch focus, explicit discard, directory drafts,
  changed and missing files, duplicate names, reordered and ambiguous items,
  settings reuse, layout and theme preferences, invalid entries, corruption
  and incompatible versions. Restore preserved collection bytes and mtime.
  Publication injected permission, interrupted-write and storage-full errors.
  A real invalid destination kept the window and draft open. No real volume
  was filled or ACL changed.
- The README loopback server returned 200, 404 and 100 MiB via curl. The
  delayed route timed out deliberately after two seconds. Isolated UI tests
  exercised keyboard send, cancellation after search dismissal, copy/paste,
  save retry, cross-window edits and conflict behavior.
- The offline compiled checker accepted 26 files with unique keys, comprising
  20 persistence checkpoints, four handoff fixtures and two organization
  outputs. Cases 15–20 cover structured metadata, IPv6, disabled and bare
  rows, escaping, repeated keys, Unicode, string promotion, raw reordering
  and conflict resolution. All three invalid controls exited 1. Both
  organization files passed the independent subset reader. Direct original
  schema validation and Postman SDK import remain unverified.

Linux, macOS, interactive OpenGL operation, native picker workflows,
physical clipboard, multiple monitors and high DPI were not retested.
No claim is made for end-to-end physical input latency. The screenshots
and the automated UI tests do not substitute for hands-on acceptance.

## Reproduction

Use the local toolchain described in the README and set
`$env:CARGO_NET_OFFLINE="true"`. Use fresh export directories and keep
the five supplied offline files untracked. Build and test first, then run
one measurement process at a time. The review executable is copied before
switching features. The diagnostic flags operate only on disposable data.

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --locked
cargo clippy --all-targets --no-default-features --features glow -- -D warnings
cargo test --locked --no-default-features --features glow
cargo clippy --all-targets --features review -- -D warnings
cargo clippy --all-targets --no-default-features --features glow,review -- -D warnings
cargo build --release --locked --features review
New-Item .local/m2b -ItemType Directory -Force | Out-Null
Copy-Item target/release/packetkite.exe,target/release/kite.exe .local/m2b
cargo build --release --locked --no-default-features --features glow
cargo build --release --locked
$env:KITE_EXPORT_LARGE="$PWD\.local\m2b\large"
cargo test --release --locked --bin packetkite large_response_restores
Remove-Item Env:KITE_EXPORT_LARGE
cargo run --release --locked --features review --example organization
$env:KITE_EXPORT_CASES=(New-Item -ItemType Directory .local/m2b/cases -ErrorAction Stop).FullName
cargo test --release --locked --test persistence
Remove-Item Env:KITE_EXPORT_CASES
$valid = (Get-ChildItem .local/m2b/cases/*.json,fixtures/postman/*.json,.local/m2a/new.json,.local/m2a/modified.json).FullName
if ($valid.Count -ne 26) { throw 'Unexpected case count' }
python -B offline/check_postman.py @valid
if ($LASTEXITCODE) {throw 'Positive check failed'}
$base = Get-Content .local/m2b/cases/02-first-save.json -Raw -Encoding utf8
foreach ($bad in 'info','item','request') {
    $doc = $base | ConvertFrom-Json
    if ($bad -eq 'request') { $doc.item[0].request = 42 }
    else { $doc.PSObject.Properties.Remove($bad) }
    $file = ".local/m2b/invalid-$bad.json"
    $doc | ConvertTo-Json -Depth 20 | Set-Content -Encoding utf8 $file
    python -B offline/check_postman.py $file
    if ($LASTEXITCODE -ne 1) {throw "Unexpected control result $bad"}
}
python -B tools/read_postman.py
python -B -c "from tools.read_postman import unique; from pathlib import Path; import json,sys; print(len([json.loads(Path(p).read_bytes(), object_pairs_hook=unique) for p in sys.argv[1:]]),'documents with unique keys')" @valid
```

```powershell
python -B -X utf8 tools/session_windows.py
python -B -X utf8 tools/session_windows.py --capture
python -B -X utf8 tools/workspace_windows.py --measure
foreach ($trial in 1,2,3) {
    python -B -X utf8 tools/workspace_windows.py --m2b --stability $trial
}
python -B -X utf8 tools/workspace_windows.py --m2b --stability --regions 4
python -B -X utf8 tools/workspace_windows.py --m2b --stability --regions --ownership 5
python -B -X utf8 tools/workspace_windows.py --idle
```

Window and stability logs land under `.local/workspace`. Startup, switch
and capture files land under `measurements/session`. Review samples before
committing. Never export a real user's session or collections.
