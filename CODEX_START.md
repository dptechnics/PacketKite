> Historical milestone brief. For current setup and usage, see [README.md](README.md).

Build PacketKite, an open-source native Rust desktop client for HTTP and WebSockets.
Read DESIGN.md and any repository instructions first. Inspect existing work and preserve it.
Implement M0 and M1 as a working end-to-end slice, then stop for review.
Include the complete GPLv3 text in LICENSE and set license = "GPL-3.0-only"
in Cargo.toml as specified in §2.35. Preserve third-party notices.

Start with a runnable graphical GET client, a cancellable loopback test server and
a bounded response preview. Measure a release build as soon as the GUI is usable.
Then open Postman Collection v2.1 JSON directly, show nested folders, select a GET,
edit a header and auto-save the entire collection on Send. Reuse the manual Save path.
Dispatch independently of disk I/O. Show a persistent Not saved warning on failure.
Test that retrying a save never resends a request.
Skip clean writes and omit draft recovery. Include dirty state,
a conflict check and a clear message when an unsupported feature prevents sending.
Prototype retrieval of TLS metadata from the connection that actually served the
request. Record any limits in the HTTP adapter. Do not build the full TLS viewer yet.
Use a temporary copy of fixtures/postman/roundtrip.json if supplied. Keep the
fixture intact. Otherwise provide a fixture with unknown fields, scripts, disabled
entries and a saved example. Use a loopback server and a synthetic header value.
Prove a no-op save is byte-identical and a one-value edit changes only that token.
Do not implement persistence by serializing a simplified request model over the source.
Keep the UI responsive. No browser runtime or external test endpoints. The production
update check belongs to M5. Use fake transports in tests and no live feed in M0 or M1.

Run cargo fmt --all -- --check, cargo clippy --all-targets -- -D warnings,
cargo test --locked and cargo build --release --locked. Include Cargo.lock in the
project files. Add build and run instructions, test fixtures and a manual smoke checklist.
Report what works, commands run, results, untested platforms, unmeasured targets and
open issues. Stop after M1.
Do not start M1b, publish a release or provision external services.
