# PacketKite engineering

Read DESIGN.md (authoritative, edits require owner approval), CODEX_START.md, START_HERE.md, fixtures/README.md and LICENSE before coding. Review ARCHITECTURE.md and update PROGRESS.md with evidence. Stop at the assigned milestone.

Use stable Rust, focused modules, explicit errors and documented public contracts. Keep GPL-3.0-only, third-party notices and Cargo.lock. Justify new dependencies. Avoid unsafe and recoverable panics. Use native dialogs, no browser or script execution, no telemetry or live update checks before M5. Bound memory, prefer lazy parsing, wake on events, keep IO and heavy work off the UI thread. Save only unresolved source patches, protect external changes and dispatch independently. Never modify fixtures in tests. Use loopback only.

Build with cargo build --release --locked and run target/release/packetkite. Check cargo fmt --all -- --check, cargo clippy --all-targets -- -D warnings and cargo test --locked. Run the README smoke checks and record actual release measurements and untested platforms. No publishing or system changes without authorization.
