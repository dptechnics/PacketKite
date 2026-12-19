# PacketKite

Native HTTP client for Windows, Linux and macOS. M1b workspace review build by DPTechnics, GPL-3.0-only. See [LICENSE](LICENSE). No account, telemetry, browser runtime or update service.

## Appearance

Click the half-filled circle just left of **About** and choose **System**, **Light** or **Dark**. System is the default and follows desktop theme events. Changes take effect immediately. Native decorations follow where the window system supports it.

Only an explicit choice saves the preference. The file is `%APPDATA%\PacketKite\appearance` on Windows, `~/Library/Application Support/PacketKite/appearance` on macOS and `$XDG_CONFIG_HOME/PacketKite/appearance` on Linux (default `~/.config/PacketKite/appearance`). For troubleshooting, setting `PACKETKITE_LOG_APPEARANCE=1` prints the startup preference, effective theme and OS theme to redirected standard error. No log file is created by the app.

## Build and launch

Software rendering is the development default. For the OpenGL fallback
run `cargo build --release --locked --no-default-features --features glow`.
Each build writes the same executable path. Copy it before switching features.
See the [software renderer evaluation](measurements/SOFTWARE_RENDERER.md) for
the release comparisons, limitations and test commands.

Use stable Rust with rustfmt and Clippy. The tested Windows GNU setup uses x64 MinGW GCC, CMake 3.30 and Ninja. The aws-lc-rs provider needs native build tools. Linux needs a working X11 or Wayland desktop with an XDG file portal and, for the glow fallback, OpenGL. macOS needs Xcode command line tools. Linux and macOS builds remain unverified.

This Windows workspace has an ignored local toolchain. In a new PowerShell session in this directory, the following changes affect only the current shell.

```powershell
$env:CARGO_HOME="$PWD\.local\cargo"
$env:RUSTUP_HOME="$PWD\.local\rustup"
$env:PATH="$env:CARGO_HOME\bin;C:\Espressif\tools\cmake\3.30.2\bin;C:\Espressif\tools\ninja\1.12.1;$env:PATH"
$env:CMAKE_GENERATOR="Ninja"
cargo build --release --locked
.\target\release\packetkite.exe
```

With a standard Rust installation, use `cargo run --release --locked`. The uninstrumented executable is in `target/release`. Run the following before handoff.

```
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo build --release --locked
```

## Workspace and command line

Keep both executables together. From the repository root in PowerShell, use
`Set-Location target/release` and invoke the launcher directly. No PATH edit
or installation is needed. Substitute your own paths for the examples.

```powershell
.\kite.exe
.\kite.exe .
.\kite.exe ./api
.\kite.exe "collection.json"
.\kite.exe --new-window
```

Relative paths use the shell's working directory. Running the launcher by
absolute path also works. Use `./kite` on Unix. A directory has one window.
Reopening it restores that window. File arguments open the original file in
Global. On software, the newest Global-only window gets the file.

Drag Global rows to reorder. Use the ellipsis or right-click for collection
actions. Global saves paths and display metadata in `global.json` alongside
the appearance setting. Remove drops the reference and leaves the file
and open tabs intact. Locate and Retry repair missing references. Local
Directory scans only the top level, and only **Add to Global** promotes an
entry from that list. OpenAPI is identified for discovery only.

Use **+** or Ctrl+N for a draft, Ctrl+W to close a tab and Ctrl+S to save
the active collection across windows. Use Cmd on macOS. Send captures the
request and independently attempts the same save. Discard restores one
request in every view. Edited temporary drafts offer discard or cancel.
Check [M1b results and screenshots](measurements/WORKSPACE.md) for limitations.

## Manual smoke checklist

1. Run `cargo run --locked --example loopback` in a second shell. Use only synthetic headers. The development server echoes the request. Stop it with Ctrl+C.
2. Launch PacketKite, paste `http://127.0.0.1:18080/`, then press Ctrl+Enter (Cmd+Enter on macOS). Check 200, HTTP version, time, size, selectable Body and Headers. Try /404, /delay followed by Esc or Cancel, and /large for the partial-preview notice. Drag the divider and resize the window.
3. Try long URLs, long header values, duplicate keys and disabled rows. Focus the empty header row without typing. Confirm no header was added. Tab between fields and copy a selection. Check both themes and desktop scaling.
4. Copy `fixtures/postman/roundtrip.json` to a disposable directory. Use Open collection or Ctrl+O and select Lab → Devices → List devices. Save with Ctrl+S. Confirm bytes and modification time are unchanged. Set X-Device to walter-02 and Send. Compare against `fixtures/postman/expected-after-edit.json` with `Get-FileHash`. Check repeated tags, absence of X-Disabled on the wire and the sibling script warning.
5. On another disposable copy, change the header and make the file read-only before Send. Expect HTTP 200 alongside Not saved. Toggle Hide sidebar. Restore write access, choose Retry save and confirm the server receives no second request. Repeat with an external edit and confirm external bytes survive. Preserve both versions externally before manually resolving a conflict. The review build has no force-overwrite action.
6. Close with unsaved edits and cancel the prompt. Save before quitting. Temporary requests have no persistence or recovery in this build.

## Review scope

Each window can show multiple collections and request tabs. Each tab can run one exchange. File edits cover methods, string URLs and existing header keys and values. Structured URLs and file-backed header enablement are read-only. Add, remove and enable controls apply to temporary headers. Unsupported request bodies, unresolved variables and unsupported authentication block dispatch. Scripts never execute. Response previews retain up to 512 KiB each in 8 KiB pages within a shared 8 MiB budget. No body export, history, session restoration or automatic redirects.

[Measurements and captures](measurements/README.md) · [Architecture](ARCHITECTURE.md) · [Milestones](PROGRESS.md)
