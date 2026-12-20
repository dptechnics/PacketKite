# M2a offline validation · Windows x64

The expected editing checkpoint `29399c1fd0e64ad461da1255fb5a7b4902f767fa`
is the direct parent of `2e638241a328d31f9c1f45f397c196bb7ea93975`,
the starting point of this pass on `feature/m2a-collection-editing`.
The supplied five-file offline package remains untracked. No download,
package installation or runtime validation dependency was needed.

## File checks

The supplied checker verified its compiled program checksum
`242c7095c77a296d12c3947ffe624647c5e03ba86cee0837eb15f81be0a4015c`.
**20 of 20 files passed.** The 14 checkpoints below are exact bytes read
from disk by the release integration test. The test reopens each file,
checks request counts and compares the entire parsed value with an independent
expected tree. The same file can serve as the after-state of one operation
and the before-state of the next. New paths start absent.

| Operation | Before | After and request count |
| --- | --- | --- |
| Create empty lab.v2 | Absent | 01 (0) |
| Save temporary POST to source | Absent | 02 (1) |
| Save temporary POST under Lab / Devices | 03 (2), disposable handoff copy | 04 (3) |
| Rename collection | 04 | 05 (3) |
| Move last sibling first | 05 | 06 (3) |
| Ctrl-copy Devices and all children | 06 and 02 | 07 (3), byte-identical origin, and 08 (4) |
| Move Devices to lab.v2 | 07 and 01 | 09 (0) and 10 (3) |
| Delete copied folder | 08 | 11 (1) |
| Save As with unsaved header | 11 | 12 (1), unchanged origin, and 13 (1), edited copy |
| Recreate missing original explicitly | 12 then confirmed missing | 14 (1), byte-identical to 13 |

The other six files were the four original Postman fixtures and two release
organization outputs, new.json and modified.json. The latter two also passed
the Python subset reader. A duplicate-key check passed for all 20 files.
Three separate negative runs each exited 1. Removing info or item produced
the corresponding missing-property error. An integer request failed at
`$/item/0/request`. Positive and negative cases used disposable outputs.

The original schema was absent and Python jsonschema was unavailable.
No direct Draft 7 validation, rerun of the supplied 1,281-variant comparison,
Postman SDK import or Postman execution was performed. The variant comparison
is owner-supplied evidence about the checker. The assertions above cover
PacketKite output and preservation separately.

## Integrity and identity

- The existing scalar and ten-round-trip tests passed byte comparisons.
  The transfer matrix preserved pending drafts and verified compensation
  or a visible incomplete move. A destination edited during rollback kept
  its external bytes.
- The new overwrite test changes the confirmed revision after staging and
  before replacement. The second external edit survives and the draft
  still materializes identically. The public recovery test also rejected
  stale confirmation.
- After read-only deletion failed, a later normal save retained both
  requests and persisted the pending header. No deferred deletion ran.
- Moving an open request before a same-named destination shifted the
  original to index 1. Both windows followed the moved request at index 0,
  retained independent reply markers and kept the unrelated source tab.
  Reopening verified both distinct request values.

## Three fresh software release processes

Each process ran 100 cycles concurrently with the other trials on separate
private desktops and disposable profiles. Each had one idle window plus
a second 1280 × 800 window opening the same generated 2 MiB collection
with 1,000 requests in 50 folders. Builds and tests overlapped part of the run.
The review build samples counts every 50 ms on a separate thread. After
250 ms loaded or one second after close, the harness requires three new
identical samples, zero active desktop jobs, the expected view count and
the expected directory count. No forced working set trimming.

Median settled samples for cycles 1–20 and 81–100. Memory in MiB.
Deltas use unrounded inputs. Raw CSVs also include all loaded samples.

| Trial | Private WS | Change | Private commit | Change | Handles |
| --- | ---: | ---: | ---: | ---: | ---: |
| [1](editing/stability1.csv) | 10.916 → 13.594 | +2.678 | 14.475 → 17.574 | +3.100 | 216 → 213 |
| [2](editing/stability2.csv) | 10.535 → 15.867 | +5.332 | 13.750 → 19.445 | +5.695 | 215 → 209 |
| [3](editing/stability3.csv) | 10.822 → 12.049 | +1.227 | 14.666 → 15.713 | +1.047 | 223 → 222 |

| Counters | All 300 loaded | All 300 settled |
| --- | ---: | ---: |
| Registered views | 2 | 1 |
| Live parsed documents including worker revisions | 1 | 0 |
| Watcher instances | 1 | 1 |
| Directory targets processed by watcher | 1 | 0 |
| Active desktop jobs | 0 | 0 |
| Cached sidebar rows | 1,050 | 0 |
| Global references | 1 | 1 |
| Preview bytes reserved | 0 | 0 |

Counts represent application state. Directory targets do not verify OS
registration success. Job counts exclude runtime threads. The observer
is compiled only for review. The higher private commit across all three
trials warrants investigation even though these tracked objects were released.

### Allocation follow-up

A [fourth isolated process](editing/regions4.csv) ran another 100 cycles.
This diagnostic used the earlier 180 ms post-close delay plus the same
drain check. It ran separately, so its medians are excluded from the three
primary runs. VirtualQueryEx grouped committed MEM_PRIVATE regions by
allocation base. The CSV records sizes only. It sums allocations below
1 MiB and lists larger allocations in bytes.

Settled median private WS rose from 10.717 to 11.428 MiB and private
commit from 14.244 to 14.604 MiB. The process had 34–35 private allocation
bases after closing. The 4,198,400-byte allocation present in all 100
loaded samples was absent in every settled sample. At cycles 86, 89,
92, 95 and 99 an additional 4,087,808–4,096,000 committed bytes in a
single allocation coincided with elevated memory. Each time that pattern
cleared at the next settled sample. A 1280 × 800 × 4 pixel buffer would
occupy 4,096,000 bytes. Size alone cannot identify its owner.

The evidence supports intermittent large allocations plus some baseline
growth. No accumulation of the measured application objects was observed.
A native leak remains possible. No usable local heap stack analysis tool
was found. Windows Performance Recorder was present without the analysis
tools and no system tracing settings were changed. Before attributing the
growth to a renderer or allocator, compare heap allocation stacks across
a peak and the following lower sample. No production memory fix is justified
by these counts alone.

## Reproduction and build checks

Use PowerShell at the repository root with the local toolchain and
`CARGO_NET_OFFLINE=true`. The untracked package must be present for
the compiled checks. Use a fresh cases directory on each run. The two
organization files were regenerated during the previous validation pass.

```powershell
cargo run --release --locked --features review --example organization
$env:KITE_EXPORT_CASES=(New-Item -ItemType Directory .local/m2a/cases1 -ErrorAction Stop).FullName
cargo test --release --locked --test persistence
Remove-Item Env:KITE_EXPORT_CASES
$valid = (Get-ChildItem .local/m2a/cases1/*.json,fixtures/postman/*.json,.local/m2a/new.json,.local/m2a/modified.json).FullName
if ($valid.Count -ne 20) { throw 'Unexpected case count' }
python offline/check_postman.py @valid
if ($LASTEXITCODE) {throw 'Positive check failed'}
$base = Get-Content .local/m2a/cases1/02-first-save.json -Raw -Encoding utf8
foreach ($bad in 'info','item','request') {
    $doc = $base | ConvertFrom-Json
    if ($bad -eq 'request') { $doc.item[0].request = 42 }
    else { $doc.PSObject.Properties.Remove($bad) }
    $file = ".local/m2a/invalid-$bad.json"
    $doc | ConvertTo-Json -Depth 20 | Set-Content -Encoding utf8 $file
    python offline/check_postman.py $file
    if ($LASTEXITCODE -ne 1) {throw "Unexpected control result $bad"}
}
python tools/read_postman.py
python -c "from tools.read_postman import unique; from pathlib import Path; import json,sys; print(len([json.loads(Path(p).read_bytes(), object_pairs_hook=unique) for p in sys.argv[1:]]),'documents with unique keys')" @valid
```

The following commands ran in separate shells. The review executable was
copied before the normal builds so each trial used the same binary.
The allocation run followed the three primary trials.

```powershell
cargo build --release --locked --features review
New-Item .local/stability -ItemType Directory -Force | Out-Null
Copy-Item target/release/packetkite.exe,target/release/kite.exe .local/stability
python -X utf8 -c "import subprocess as s,sys; runs=[s.Popen([sys.executable,'-X','utf8','tools/workspace_windows.py','--stability',str(i)]) for i in range(1,4)]; print([p.wait() for p in runs])"
python -X utf8 tools/workspace_windows.py --stability --regions 4
```

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --locked
cargo clippy --all-targets --no-default-features --features glow -- -D warnings
cargo test --locked --no-default-features --features glow
cargo clippy --all-targets --features review -- -D warnings
cargo clippy --all-targets --no-default-features --features glow,review -- -D warnings
cargo build --release --locked --no-default-features --features glow
cargo build --release --locked
python -X utf8 tools/workspace_windows.py
```

Software passed 48 tests and glow passed 47. All four Clippy configurations,
formatting and both locked release builds passed. The normal Windows software
release passed the isolated five-window launch, forwarding and close smoke
check. Earlier README loopback smoke results are in the [previous report](M2A_VALIDATION.md).
Full interactive picker and DPI checks, Linux and macOS remain unverified.
No M2b work or merge.
