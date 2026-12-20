# M2a validation follow-up

See the [subsequent offline review](M2A_OFFLINE.md) for compiled-rule results.
The supplied offline directory was absent at the time of this earlier run. Its README,
CODEX instructions and checker could not be evaluated. The reported agreement
on 1,281 variants is background supplied by the owner. It does not establish
the validity of these outputs.

## Production editing

The release organization example used production create and commit operations.
The existing independent subset reader accepted the on-disk files
`.local/m2a/new.json` and `.local/m2a/modified.json`. It checked the request
and verified that removing the added Devices folder restores the original
JSON value. Full schema validation remains open.

The repeated transfer test exposed a formatting issue. Removing the only
folder left its surrounding whitespace behind. Reinsertion after the opening
bracket moved the original indentation to the end of the array. Insertion now
uses the vacant line when available. The test reopens both files throughout
ten outbound and return moves with a pending header edit on the first move.
Every return matched expected-after-edit.json and the original empty destination
byte for byte. This covers the structured URL, repeated query keys, disabled
header, example response, script text and unknown fields of this fixture.

## Windows software renderer

[Raw samples](editing/baseline300.csv) cover one process on an isolated
desktop at 29399c1 before the insertion fix. No structural edits occur during
this measurement. An idle window remains open. Each cycle opens another
window with the same generated 2 MiB file containing 1,000 requests, waits
250 ms, samples, closes the window and samples after 180 ms. Cycle 1 and
every tenth cycle include a further two-second wait. The harness asserts
window counts and successful commands. It does not instrument parse completion.
Builds and tests ran concurrently during parts of the series.

Reproduce with `cargo build --release --locked` and
`python -X utf8 tools/workspace_windows.py --cycles --extended`.
The table gives medians in MiB. Settled columns use only the extra samples.

| Cycles | Loaded private WS | Unloaded private WS | Unloaded private bytes | Settled private WS | Settled private bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1–50 | 21.69 | 11.69 | 15.06 | 11.46 | 14.76 |
| 51–100 | 23.61 | 12.10 | 15.36 | 12.15 | 15.89 |
| 101–150 | 24.03 | 15.84 | 19.73 | 15.37 | 18.71 |
| 151–200 | 23.98 | 16.00 | 19.68 | 16.04 | 19.68 |
| 201–250 | 24.02 | 16.02 | 19.68 | 16.06 | 19.68 |
| 251–300 | 24.14 | 15.82 | 19.68 | 15.64 | 18.70 |

Settled private working set rose from 10.78 to a peak of 16.78 and ended
at 12.30 MiB. Settled private bytes started at 14.36, peaked at 19.73
and ended at 15.49 MiB. Handles ranged from 212 to 220, GDI objects stayed
at 16 and USER objects ranged from 16 to 19. The second half shows a
plateau with intermittent drops. The last sample understates typical
retention. There is no sustained linear growth evident in this run.

A separate egui regression uses a weak reference to verify that closing
one of two users preserves the shared document and closing the last clean
view releases it while Global and an idle window survive. The test covers
document ownership. It cannot attribute native memory to the allocator,
watcher or rendering surfaces. Heap profiling remains open.

Formatting, default all-target Clippy with warnings denied, locked tests
(45 software and 44 glow) and the locked software release build passed.
Loopback smoke returned 200, 404 and 100 MiB, with a client timeout before
delayed headers. Full manual GUI checks, Linux and macOS remain unverified.
