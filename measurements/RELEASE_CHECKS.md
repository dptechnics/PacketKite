# Windows release checks, 2026-12-30

Candidate 4bd0f12 on x86_64-pc-windows-gnu. Software renderer, one
1920×1200 display, 96 DPI. The initial offline pass was followed by an authorized machine-wide
installer test. No signing or publication. Keep the candidate private.

## Packages and upgrade

Both ec9853d and 4bd0f12 passed packaging/verify.py against their Git
revisions. Each had three matching SHA256 entries and 259 notice folders.
Source file counts were 401 and 404 respectively. For each MSI, all eight
cabinet entries expanded locally and all 503 files including the nested
license archive matched the corresponding portable ZIP byte for byte.

Both builds are 0.1.0. In a disposable profile the earlier portable build
opened a fixture copy. After shutdown the newer ZIP was extracted over it
and launched without arguments. The collection index still referenced
the same file, its bytes were unchanged and kite opened a second window.
This tests same-version portable replacement. A disposable MSI with
synthetic version 0.1.1 and the same binaries also passed the payload
check. Its ProductCode changed while UpgradeCode and component identities
stayed stable. The upgrade table includes equal and older versions and
the launch condition blocks newer installed versions.

### Authorized Windows Installer test

After an earlier cancelled prompt, the owner approved two elevated runs
on this PC. Both runs used the actual 0.1.0 MSI and a temporary 0.1.1
MSI containing the same binaries. Neither test package was present at
preflight. Both runs produced the following Windows Installer results.

| Operation | Exit | Observation |
|---|---:|---|
| Install 0.1.0 | 0 | One registered product and one machine PATH entry |
| Forced repair | 0 | Both installed executable hashes matched |
| Upgrade to synthetic 0.1.1 | 0 | Only the new product remained registered |
| Attempt to reinstall 0.1.0 | 1603 | Expected newer-version launch condition in log, 0.1.1 intact |
| Uninstall 0.1.1 | 0 | No related registration, application directory or PacketKite PATH entry |

Registration, version, both executable hashes and exactly one PATH
entry were checked after every step before removal. The first combined
cleanup assertion failed without identifying the condition. All 13 final
machine PATH entries appeared in order in the inherited process PATH.
Exact restoration on the first run cannot be established. The instrumented
repeat passed on the first cleanup sample, including exact raw PATH text,
registry type and expanded PATH. Independent MSI queries confirmed neither
product was installed. No manual PATH edits were made. Forced rollback
and upgrades between different executable versions remain untested.

Authenticode reported NotSigned for the MSI, packetkite.exe and kite.exe.
No current code-signing certificate with a private key was found. Live
update checks remain disabled without a configured release key.

## Desktop

Windows UI Automation found the correct packaged application process and
ControlType.Window with **zero descendants**. The same probe found the
named WinForms reference button as ControlType.Pane on the private desktop.
Control discovery failed for PacketKite. Role fidelity on this desktop
is limited. Require an accessibility provider and repeat with a screen
reader on an interactive desktop before claiming support.

The follow-up probe also queried the MSAA client object through
AccessibleObjectFromWindow. The reference window reported one child
and PacketKite reported zero. UI Automation again found the named
reference control and zero PacketKite descendants. These results cover
the initial window on the isolated desktop, without a screen reader.

The egui regression checks the GET, Send and selected Settings labels
against their clipping rectangles at 1280×800 and 820×520 logical points,
including the compact menu. Each size transitions through 100%, 125%,
150%, 200% and back to 100%. Physical scaling changes and moving between
displays remain untested. No native Linux or macOS environment was available.

Release samples in bytes, collected once per state by the workspace smoke
test. The second sample precedes file forwarding.

| Windows | Private working set | Private bytes | Working set |
|---:|---:|---:|---:|
| 1 | 10768384 | 14151680 | 29499392 |
| 2 | 15876096 | 19533824 | 34623488 |
| 3 | 21348352 | 24981504 | 40792064 |
| 4 | 26296320 | 30015488 | 45748224 |
| 5 | 31543296 | 35151872 | 50999296 |

Five simultaneous launches elected one primary. Closing extra windows
left one. HTTP loopback returned 200/79 bytes, 404/82 bytes, 200/104857600
bytes and the expected two-second delay timeout. These automated checks
cover part of the manual checklist.

## Interoperability

The production client connected to a real Socket.IO 4.8.1 server from
the local npm cache over direct WebSocket on loopback. The server observed
the /chat namespace, exact binary 00 FF attachment, acknowledgement
callback and heartbeat pong. This probe does not assert client display of
the acknowledgement. No new runtime dependencies.

One native raw WebSocket smoke attempt timed out before connection.
An unchanged retry passed. The driver now allows more startup time and
waits for the handshake before Send. Three consecutive runs passed with
2,000 extra frames each, 19-byte binary payload, pong, close 1000 and
no reconnect on restart. The first timeout's cause remains unconfirmed.

Six production exports passed the supplied offline Postman checker.
Postman is installed but its desktop app was not launched because this
test environment cannot guarantee loopback-only traffic from that app.
Real Postman import remains unverified.

## Reproduction from the repository root

Use trusted local packages and 64-bit Python 3.11. NODE_PATH must point
to an existing local node_modules with Socket.IO 4.8.1 for the opt-in test.

```powershell
python -B packaging/verify.py target/dist-4bd0f12 4bd0f12
python -B packaging/check_payload.py target/dist-ec9853d target/dist-4bd0f12
python -B tools/portable_upgrade_windows.py target/dist-ec9853d target/dist-4bd0f12
python -B tools/accessibility_windows.py .local/portable4bd/packetkite-0.1.0
python -B tools/workspace_windows.py
$env:KITE_SOCKET_SOAK="2"
python -B tools/socket_windows.py
$env:NODE_PATH="$PWD\.local\peer-check\node_modules"
cargo test --locked --test websocket external_socket_io_peer -- --ignored
$env:KITE_CHECK_EXPORTS="1"
cargo test --locked
```
