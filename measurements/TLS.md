# M2d TLS review · Windows x64

The local branch `feature/m2d-tls-mtls` starts at M2c consolidation
`e1759d5291d2e85574f2edf3308062b9faa832ca`. The approved implementation
`26168766ba68e4561fb3f4bad68df84c5679dd8c` is its parent.
The default renderer is software. The existing Hyper and tokio-rustls
stack serves every inspected request. No diagnostic replay occurs.

## Final M2c checks

[Verification details](ACCESS.md#final-m2c-consolidation-review).
75 software and 74 glow tests passed. The 14 redirect cases exercised
different ports and hostnames, generated and manual credentials, Digest
and protected URL substitutions. No connection arrived at the target
listener. The follow-up also covered downgrade rejection, mock credential
identity, cookie separation, inheritance, failure and cancellation.
Response Debug now reports only status and size. Shutdown and save tests
checked synthetic canaries, including Basic encoding and issued login
values. These checks cover files left in disposable storage. A code
review covered staged writer inputs. The earlier opt-in Windows credential
round trip was not repeated.

The separate empty-jar regression released 997 of 1,000 distinct jar
entries on the first collection pass. The three remaining entries had
cookies, a disabled setting or a live reference. Dropping that reference
released the third. The change retains required session state.

## Capabilities

| Feature | Behavior and evidence |
| --- | --- |
| Trust | WebPKI with bundled Mozilla roots, extension or custom-only replacement. DER and PEM bundles. An invalid bundle fails closed. |
| Protocol | TLS 1.2 and 1.3, explicit bounds. Both versions negotiated on loopback. |
| Client identity | Leaf and issuers in order. PKCS#8, PBES2 encrypted PKCS#8, RSA PKCS#1 and EC SEC1. The test server required a client certificate and confirmed receipt. |
| Privacy | Per-user file bindings and explicit approval before applying an exception or identity. Default password lifetime is RAM. Sensitive results omit persisted TLS details. |
| Pool | One idle HTTPS HTTP/1.1 driver per live collection or temporary tab. No HTTP/2 pooling, encrypted-password pooling or ticket resumption. |
| Evidence | Actual negotiated group, ALPN, version, cipher, handshake time, reuse, resumption, target, remote endpoint, SNI and server signature. Failed handshakes retain available peer data. |
| Certificates | On-demand public details, DER and PEM export, SHA-256, chain size and offline public inspection. Local trust mode is shown separately. Exact selected trust anchor unavailable. |
| Hybrid exchange | X25519MLKEM768 tested. P-256 + ML-KEM-768 and P-384 + ML-KEM-1024 exposed by the provider through hybrid policies. No direct negotiation test of those two groups. |
| Classical exchange | X25519 tested. A required hybrid policy rejected a classical-only endpoint. |
| Authentication | ECDSA handshake signature and EC leaf observed alongside a hybrid group. ML-DSA certificate OIDs recognized. No live post-quantum or composite authentication claim. |
| Experimental MTC | Draft -09 AlgorithmIdentifier recognition in X.509, including malformed marker handling. No proof decoding, verification, trust or negotiation. |

### Libraries and specifications

- The locked rustls 0.23.49 [AWS-LC provider](https://docs.rs/rustls/latest/src/rustls/crypto/aws_lc_rs/mod.rs.html)
  puts X25519MLKEM768 first in its default group list. Prefer hybrid adds
  the two NIST curve hybrids. Require hybrid restricts the provider and
  checks the negotiated group. [RFC 10024](https://datatracker.ietf.org/doc/html/rfc10024)
  specifies these three TLS 1.3 groups. Standalone ML-KEM groups in
  the provider are classified if observed but are outside these policies.
  Exact wire offers are unavailable.
- The verifier uses [rustls path validation](https://docs.rs/rustls/latest/rustls/client/fn.verify_server_cert_signed_by_trust_anchor.html)
  and its companion hostname and signature checks. Revocation is not
  checked. Server authentication is independent of key exchange.
  [RFC 9881](https://www.rfc-editor.org/rfc/rfc9881.html) defines the
  ML-DSA algorithm identifiers.
- [x509-parser 0.18.1](https://docs.rs/x509-parser/0.18.1/) and zeroize
  1.9.2 were already locked. They are direct dependencies for bounded
  certificate inspection, issuer signature checks and sensitive buffers.
  [RustCrypto pkcs8 0.10.2](https://docs.rs/pkcs8/0.10.2/pkcs8/struct.EncryptedPrivateKeyInfo.html)
  adds encrypted key decoding. rcgen 0.14.12 is available in tests and
  the opt-in review feature. See [notices](../THIRD_PARTY_NOTICES.md).
- [PLANTS draft -09](https://datatracker.ietf.org/doc/html/draft-ietf-plants-merkle-tree-certs-09)
  specifies OID `1.3.6.1.5.5.7.6.67` in both signature algorithm fields
  with absent parameters. The inspector labels that syntax as an
  experimental marker. A CT extension or SCT is insufficient. The
  [upstream rustls discussion](https://github.com/rustls/rustls/issues/3079)
  concerns future support. The locked verifier lacks MTC trust-anchor
  negotiation, issuance-log trust data and inclusion, landmark and
  cosignature checks. Tests alter identifiers on disposable certificates
  for syntax checks only. They are invalid signatures. No authenticated
  draft -09 vector was verified and no external CA or staging server
  was contacted by PacketKite.

## Validation

Formatting passed. Clippy denied warnings for both normal builds and
both review configurations. Locked suites passed **84 software** and
**83 glow** tests, excluding the opt-in Windows vault test. Both locked
release builds succeeded. All nine TLS integration tests also passed in
release mode. Tests use synthetic identities with an ephemeral loopback
listener and isolated temporary directories.

Coverage includes successful trust, unknown roots, hostname mismatch,
expired and future certificates, omitted intermediates, failed
verification evidence, partial verification, protocol mismatch, actual
hybrid and classical exchange, no silent hybrid downgrade, mTLS required
and rejected, mismatched key, wrong password, DER, PEM, encrypted PKCS#8,
SEC1, PKCS#1, a reversed chain and expired client certificate. Pool
tests count accepted sockets, rotate credentials and trust data, change
policy and block redirected identities. The transport tests restore
historical summaries without a live connection. The suite also checks
300 SANs, excessive certificate counts, malformed inputs, unknown OIDs,
overrides and explicit client disablement.

The offline checker accepted [production serializer output](../tests/tls.rs)
with both TLS scopes and preserved opaque fields, six M2c cases,
20 editing cases, four reference fixtures and two earlier generated
examples. All 33 passed a duplicate-key check. Missing info, missing
item and a scalar request were rejected. No runtime checker was added.

## Release screenshots

| Configuration | Connection |
| --- | --- |
| [Collection TLS](tls/collection-tls.png) | [HTTPS response](tls/https-tls.png) |
| [Custom roots only](tls/custom-tls.png) | [Actual connection](tls/connection-tls.png) |
| [Client certificate](tls/client-tls.png) | [Successful mTLS](tls/mtls-tls.png) |
| [Masked password prompt](tls/password-tls.png) | [Peer chain](tls/chain-tls.png) |
| [Inherited settings](tls/inherit-tls.png) | [Expanded leaf](tls/detail-tls.png) |
| [Request overrides](tls/override-tls.png) | [Hybrid exchange and classical signature](tls/hybrid-tls.png) |
| [Disabled hostname warning](tls/warning-tls.png) | [Hostname failure](tls/failure-tls.png) |
| [Dark theme](tls/dark-tls.png) | [1024 × 700](tls/small-tls.png) |

These are captured software release framebuffers. The review feature
selects views and supplies synthetic settings and the password dialog
model. HTTPS results use the real request path with preauthorized
disposable files and the test server. No interaction with personal
certificates or the OS vault was needed. Visual inspection included
light, dark and compact layouts. Interactive OS file choosers, clipboard,
assistive technology, high DPI and live OpenGL display remain unverified.
No native Linux or macOS runs were available.

## Release performance

### Collection lifecycle and memory ownership

The [M2c ownership log](tls/ownership7.csv) contains 2,000 observations
from one optimized review process. Each cycle opened another 1280 × 800
window, loaded the same 2 MiB, 50-folder, 1,000-request collection with
an Ask variable and closed that window. The first window stayed open.
The harness waited 250 ms on load and one second after close, then
required three matching state samples with no pending jobs. No working
set trimming. These long ownership runs overlapped development activity
and each other. They measure retention, not latency.

Each row below is the median of the last 20 settled samples through
that cycle. Memory is in MiB. Allocation counts group committed private
regions by allocation base. Small groups each contain less than 1 MiB.

| Cycle | Private WS | Private commit | Handles | Groups | Small groups MiB |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 20 | 11.652 | 14.902 | 230 | 37 | 3.191 |
| 100 | 16.230 | 19.273 | 225 | 34 | 2.770 |
| 200 | 17.273 | 20.297 | 225 | 36 | 2.859 |
| 300 | 16.984 | 20.287 | 225 | 34 | 2.816 |
| 400 | 16.936 | 20.352 | 225 | 37 | 2.902 |
| 500 | 17.090 | 20.738 | 225 | 34 | 2.824 |
| 600 | 16.689 | 20.348 | 225 | 34 | 2.836 |
| 700 | 16.977 | 20.348 | 225 | 34 | 2.836 |
| 800 | 17.953 | 21.273 | 225 | 34 | 2.836 |
| 900 | 17.670 | 21.273 | 225 | 34 | 2.836 |
| 1,000 | 17.730 | 21.273 | 225 | 34 | 2.836 |

Private commit rose 6.371 MiB across the run, including 5.395 MiB
by cycle 200. This is inconsistent with repeating the previous
+4.557 MiB per 100 cycles linearly. Higher plateaus correlate with
large allocations. The 4,190,208-byte group occurred in 715 settled
samples with median commit 20.750 MiB versus 15.906 MiB without it.
The 5,058,560-byte group coincided with the last plateau. These sizes
do not establish the allocator or owner.

Every loaded sample showed two views, one document, one directory,
1,050 cached rows and one jar. Every close returned to one view, zero
documents, directories, rows and jars, one watcher and one global
reference. Jobs, preview bytes and credential entries stayed at zero.
This workload sends no requests. The secondary software framebuffer
address went from committed to MEM_FREE in all 1,000 pairs and GDI
objects fell from 23 to 16. One 4,096,000-byte group remained for the
resident window. No growing application object count or retained
secondary surface was observed. General allocator or OS retention
remains plausible. This is a finite run without allocation stack traces.

[M2d with a TLS 1.3 minimum and hybrid preference](tls/stability8.csv)
repeated 100 cycles with the same object counts. Settled first and last
20 medians were 11.662 → 15.740 MiB private WS, 15.422 → 18.891 MiB
private commit (+3.469 MiB) and 232 → 225 handles. Compare +4.504 MiB
in M2b and +4.557 MiB in the original M2c run. Differences in policy
and allocator behavior preclude attributing the difference to TLS.

### Loopback transport and inspector

[Raw samples](tls/transport.csv) cover one optimized test process
containing client and synthetic server. Each first request uses a fresh
pool. Times include file preparation on Send, transport and response
handling, excluding server provisioning and human approval. A pooled
run uses 1,000 more successful requests on the same socket. Each of
100 alternating custom-only and extended trust policies required a
fresh connection, for 101 sockets per protocol. Timings are in ms.

| Case | First | Pooled median / p95 | Policy change median / p95 | Leaf inspection mean µs |
| --- | ---: | ---: | ---: | ---: |
| HTTPS | 5.859 | 0.175 / 0.311 | 2.955 / 4.320 | 9.802 |
| mTLS | 5.826 | 0.296 / 0.487 | 5.437 / 6.864 | 9.609 |

The first requests are single observations, with mTLS second in the
same process. Each leaf timing divides a batch of 1,000 inspections
by 1,000. The [eight panel samples](tls/panel.csv) took 16.234 ms
median and 15.915–17.584 ms from selection through drawing the
next application frame. This excludes display scanout and completion
of background detail parsing. M2c has no equivalent pooling or panel
baseline.

| Process MiB | First WS / commit | After 100 pooled | After 1,000 pooled | After 100 changes |
| --- | ---: | ---: | ---: | ---: |
| HTTPS | 1.320 / 3.699 | 1.359 / 3.738 | 1.359 / 3.738 | 1.766 / 4.422 |
| mTLS | 1.801 / 4.484 | 1.848 / 4.520 | 1.855 / 4.523 | 2.246 / 4.883 |

Private commit increased 0.039 MiB in each pooled run. Changing
policies added 0.684 and 0.360 MiB respectively. The samples include
both endpoints and asynchronous connection teardown. They establish
bounded pool occupancy in these tests and leave longer-term
policy churn uncharacterized.

### Windows production process

[Window samples](tls/memory.csv) repeat the [M2c protocol](ACCESS.md#process-memory).
Each case uses three fresh trials, 800 ms settling and the software
renderer at 1280 × 800. Each populated file has 50 folders and 1,000
requests in 2 MiB. Shared windows open the same path. Values are medians
in MiB for one process.

| Workload | Windows | M2c private WS | M2d private WS | M2d private commit | M2d total WS |
| --- | ---: | ---: | ---: | ---: | ---: |
| Empty | 1 | 9.707 | 9.703 | 12.793 | 27.109 |
| Empty | 3 | 19.582 | 19.516 | 22.656 | 37.094 |
| Empty | 5 | 29.109 | 29.082 | 32.387 | 46.680 |
| Shared | 1 | 15.258 | 15.621 | 19.074 | 33.871 |
| Shared | 3 | 25.148 | 25.398 | 29.176 | 43.688 |
| Shared | 5 | 34.957 | 35.047 | 38.309 | 53.367 |
| Distinct | 1 | 15.266 | 15.402 | 18.539 | 33.512 |
| Distinct | 3 | 35.516 | 35.480 | 38.934 | 53.773 |
| Distinct | 5 | 55.449 | 55.902 | 60.004 | 74.082 |

The largest median private WS increase was 0.453 MiB for five different
files. The two one-file runs differ by 0.219 MiB within M2d. These
small samples do not isolate the cost of the new settings fields.
The production executable grew from 23,216,640 to 24,920,064 bytes
(+7.34%). The build now includes X.509 inspection, encrypted-key
decoding, TLS policy and inspector UI. The test CA generator and
screenshot feature are excluded.

[Startup log](tls/startup.csv) uses one first launch per case followed
by 20 warm launches, nearest-rank p95. The first launch is not a
controlled cold boot. The protected session restores four tabs with
one selected saved request, one document and one prior preview.
It includes inherited Basic, Ask variables and unbound TLS file tokens
with a key password prompt configured. All 42 launches recorded zero
credential lookups at readiness.

| Case | First editor ms | Warm editor median / p95 ms | Warm usable median / p95 ms |
| --- | ---: | ---: | ---: |
| M2c empty | 505.14 | 40.43 / 57.29 | 40.43 / 57.29 |
| M2d empty | 52.74 | 42.21 / 61.55 | 42.21 / 61.55 |
| M2c protected | 57.84 | 58.93 / 67.49 | 71.95 / 80.14 |
| M2d protected | 58.60 | 58.40 / 62.40 | 72.70 / 75.85 |

Empty warm median increased 1.78 ms and p95 increased 4.26 ms.
The first attempt measured 40.57 / 55.21 ms warm empty but stopped
when a capture preset selected a temporary tab for the protected case.
The harness now preserves the saved selection and checks the loaded
document count. Only the complete rerun is in the table and CSV.
Variation across runs is comparable to the change. The protected
editor median decreased 0.53 ms. No consistent startup regression
was isolated. [Idle CPU](tls/idle.csv) measured 0.0 process CPU seconds
over 60 seconds after 10 seconds settling, within timer resolution.

The production window smoke test verified concurrent launches, routing,
Unicode paths, restore from minimized, invalid paths and window closure.
Loopback smoke returned 200, 404 and 104,857,600 bytes on the large
route. The delayed route hit the expected two-second curl timeout.
Automated coverage and captures supplement these checks. The full
manual keyboard, file interaction and drag sequence was not repeated.

## Security and verification limits

- Keep both checks on. Disabled verification does not establish peer
  identity. No revocation service or OS root import is used. A missing
  intermediate and an unrecognized issuer can produce the same error.
  Remote alerts may leave cipher, key exchange or client rejection
  ambiguous. A late alert can arrive during HTTP.
- The user must approve exceptional policy and local identity use each
  Send. Paths are local preferences. A relocated collection or Save As
  needs rebinding. Removing a reference leaves the original file, any
  old binding and remembered password intact. Use Forget to clear an
  incorrect saved password. OS permissions, symlink targets and local
  profile integrity matter. Zeroization cannot cover every OS or
  library copy. Ordinary literal input remains ordinary collection data.
- Files are capped at 2 MiB apiece and client chains at 16 certificates.
  Encrypted keys require supported PBES2 PKCS#8 parameters. Legacy
  encrypted RSA/EC PEM, PKCS#12, hardware keys and unsupported provider
  algorithms are outside this adapter. Password protection skips
  pooling. Resumption is deliberately off. HTTP/2 always connects fresh.
- See [architecture](../ARCHITECTURE.md#m2d-tls) for rotation, scope,
  privacy, storage and inspection. Relative paths live only in local
  bindings. No certificate path is portable in shared JSON. The inspector
  lists only the peer chain and cannot reconstruct a full local trust path.

## Reproduction on Windows x64

Use stable Rust with the project's Windows build tools and Python 3.
Run from the root with a disposable desktop available. These scripts
write benchmark outputs. Preserve previous captures before rerunning.

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo clippy --locked --all-targets --no-default-features --features glow -- -D warnings
cargo test --locked --no-default-features --features glow
cargo build --release --locked --no-default-features --features glow
cargo build --release --locked --features review
New-Item -ItemType Directory -Force .local/m2d
Copy-Item target/release/packetkite.exe,target/release/kite.exe .local/m2d
cargo build --release --locked
python -B -X utf8 tools/session_windows.py --tls --capture
python -B -X utf8 tools/session_windows.py --tls
python -B -X utf8 tools/workspace_windows.py --measure
python -B -X utf8 tools/workspace_windows.py --idle
python -B -X utf8 tools/workspace_windows.py --m2d --extended-counts --stability 8
cargo test --release --locked --features review --test tls --no-run
```

Pass the resulting test executable path as the only argument to
`python -B -X utf8 tools/tls_windows.py`. Window logs land in
`.local/workspace`. For M2c use its own release review binaries
in `.local/m2c` and the [ownership command](ACCESS.md#final-m2c-consolidation-review).
To regenerate collection cases set KITE_EXPORT_TLS, KITE_EXPORT_CASES and
KITE_EXPORT_ACCESS to separate empty directories. Run
`cargo test --release --locked --test tls --test persistence --test access`
and check the generated files with `python -B offline/check_postman.py`.
Use the original offline package separately from the runtime.
