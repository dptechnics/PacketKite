# PacketKite desktop validation

Windows x64, stable Rust 1.100.1, software renderer, offline Cargo cache.
Synthetic data, local disposable profiles, no public API or release feed.
The measurements are individual observations, not percentile estimates.

## Release smoke

The executable was 29,276,672 bytes. Five simultaneous launches of
one directory elected one leader. Invalid input failed. Directory
forwarding restored a minimized window. The launch sequence below used
tools/workspace_windows.py. Counters are process bytes from
GetProcessMemoryInfo. Private WS means private working set.

| Action | Windows | Private WS | Private bytes | Working set |
|---|---:|---:|---:|---:|
| Same directory | 1 | 10862592 | 14241792 | 29503488 |
| New global | 2 | 15622144 | 19075072 | 34283520 |
| Normal invocation | 2 | 15929344 | 19582976 | 34590720 |
| Open collection | 2 | 16072704 | 19595264 | 35385344 |
| Other directory | 3 | 21278720 | 24719360 | 40591360 |
| New global | 4 | 26562560 | 30040064 | 45887488 |
| New global | 5 | 31543296 | 35041280 | 50876416 |

Closing four left one. The native socket script measured 11,538,432
private WS bytes disconnected and 12,906,496 after the binary send.
The server received exactly fixtures/binary/read-devices.bin, then a
pong and close 1000. Restart produced no connection within 1.5 s.
The disposable source was unchanged. Loopback smoke reported 200 with
79 bytes, 404 with 82, 200 with 104857600 and expected 2 s delay timeout.

## Cross-feature review

* HTTP and WSS share credential prompts, cookies and TLS approvals per
  collection. A separate jar received no session cookie. The raw stress
  case received 10,000 frames alongside a successful HTTP request.
  Synthetic Engine.IO 4 tested direct upgrade, namespace acceptance
  and rejection, heartbeat, ACK in both directions and binary attachment.
  Retry tests cover unlimited recovery after two failures, disabled
  retries, finite cutoff, cancellation during backoff and HTTP 401.
* JSON and YAML 3.0.4, 3.1.2 and 3.2.1 made equivalent loopback requests.
  A prompted path value with slash, question mark, equals and percent
  was encoded once. An answer containing a quote remained one JSON
  string in namespace auth. Neither altered the source. Relative files,
  cycles, remote rejection, exact clean YAML, vendor data, missing
  operation, duplicate keys and end marker were checked.
* Test keys were generated in memory. Signed update checks exercised
  stable version precedence, bad signatures, expiry, untrusted origins,
  excessive length, unavailable service, timeouts, shared requests and
  shutdown during a delayed lookup. The live feed is deliberately
  disabled without a configured key. No executable downloads.

## Compatibility and release gates

| Platform | Evidence | Still required |
|---|---|---|
| Windows x64 | Software GUI, tests on both backends, portable and MSI assembly | Install, upgrade, uninstall, association and drop interaction, high DPI and signing |
| Linux x64 and ARM64 | Packaging script only | Native build, dependency audit, packages, desktop and installation tests |
| macOS Intel and ARM64 | Universal packaging script only | Native builds, DMG, CLI exposure, signing and desktop tests |

Still open are longer soaks, third-party Socket.IO and Postman imports,
full layout sharing, broader OpenAPI serialization and editing, the live
feed, key rollout, native packaging CI and notice review. A failed
lookup is injected in tests for TLS failure. No live invalid-certificate
test of the update origin was performed. See PROGRESS.md for scope
limitations. Earlier measurements and their conditions remain separate.
