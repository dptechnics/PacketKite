# PacketKite

PacketKite is a native Rust desktop client for HTTP, WebSocket and
Socket.IO. Open a Postman Collection v2.1 or OpenAPI 3 file, edit requests
and inspect responses without an account or a browser runtime.

## Download v0.1.0-beta.3

| Platform | Downloads |
| --- | --- |
| Windows x64 | [MSI installer](https://github.com/dptechnics/PacketKite/releases/download/v0.1.0-beta.3/packetkite-0.1.0-beta.3-windows-x86_64.msi) · [Portable ZIP](https://github.com/dptechnics/PacketKite/releases/download/v0.1.0-beta.3/packetkite-0.1.0-beta.3-windows-x86_64.zip) |
| Linux x64 | [DEB](https://github.com/dptechnics/PacketKite/releases/download/v0.1.0-beta.3/packetkite-0.1.0-beta.3-linux-x86_64.deb) · [RPM](https://github.com/dptechnics/PacketKite/releases/download/v0.1.0-beta.3/packetkite-0.1.0-beta.3-linux-x86_64.rpm) · [AppImage](https://github.com/dptechnics/PacketKite/releases/download/v0.1.0-beta.3/packetkite-0.1.0-beta.3-linux-x86_64.AppImage) |
| Linux ARM64 | [DEB](https://github.com/dptechnics/PacketKite/releases/download/v0.1.0-beta.3/packetkite-0.1.0-beta.3-linux-aarch64.deb) · [tar.gz](https://github.com/dptechnics/PacketKite/releases/download/v0.1.0-beta.3/packetkite-0.1.0-beta.3-linux-aarch64.tar.gz) |

[Release notes](https://github.com/dptechnics/PacketKite/releases/tag/v0.1.0-beta.3) · [SHA256SUMS](https://github.com/dptechnics/PacketKite/releases/download/v0.1.0-beta.3/SHA256SUMS) · [Source ZIP](https://github.com/dptechnics/PacketKite/releases/download/v0.1.0-beta.3/packetkite-0.1.0-beta.3-source.zip) · [Verify a download](#verify-a-download)

![PacketKite in dark mode showing a GET request for weather station devices and a formatted JSON response with HTTP 200 OK.](docs/screenshots/http-dark.png)

## Try the beta

### Windows x64

The Windows packages are unsigned. Compare the SHA-256 hash of your
download with the matching line in [SHA256SUMS](https://github.com/dptechnics/PacketKite/releases/download/v0.1.0-beta.3/SHA256SUMS).

- **Portable ZIP** — extract the whole archive and run `packetkite.exe`.
  Keep `kite.exe` beside it. No administrator access is required.
- **MSI** — install for all users with administrator approval. The installer
  adds the installation directory to the machine PATH. Open a new terminal
  and run `kite` to launch PacketKite.

### Linux x64 and ARM64

Use Ubuntu 24.04 or a compatible desktop with glibc 2.39 or later.
Install the DEB or RPM for your system, or make the AppImage executable
and run it. For the ARM64 archive, extract it and keep `kite` beside
`packetkite`.

### Before sending requests

Start with a copy of a collection. Sending a request from a collection can
save your edits to the source file. Postman scripts and tests never run.
Check the [session and privacy settings](#sessions-and-privacy) before
working with sensitive data.

This beta has no telemetry and makes no live update checks. Windows
accessibility APIs currently expose no editor controls. Physical high-DPI
and multi-monitor behavior, Postman desktop import, Wayland and native
RPM installation remain unverified. Linux smoke tests ran under X11
on both architectures. This release has no macOS download.

Developed by DPTechnics under [GPL-3.0-only](LICENSE).
See [third-party notices](THIRD_PARTY_NOTICES.md).

## Verify a download

[Native checks](https://github.com/dptechnics/PacketKite/actions/workflows/native.yml)
run on GitHub-hosted Linux, Windows and macOS machines. For releases
built by this workflow, verify a downloaded file using a recent GitHub CLI.

```sh
gh attestation verify packetkite-0.1.0-beta.3-linux-x86_64.deb --repo dptechnics/PacketKite --signer-workflow dptechnics/PacketKite/.github/workflows/native.yml
```

Check the reported commit against the release. See the [packaging guide](packaging/README.md)
for build inputs, verification scope and Linux requirements.

## Inspect WebSocket messages

Save a named message, send it over a WebSocket and compare the outgoing
and incoming bytes in the timeline. This example uses a local echo server.

![PacketKite in light mode showing a WebSocket connection and the same 19-byte message sent and received in hex.](docs/screenshots/websocket-light.png)

## Appearance

Click the half-filled circle at the right of the toolbar and choose **System**, **Light** or **Dark**. System is the default and follows desktop theme events. Changes take effect immediately. Native decorations follow where the window system supports it.

Only an explicit choice saves the preference. The file is `%APPDATA%\PacketKite\appearance` on Windows, `~/Library/Application Support/PacketKite/appearance` on macOS and `$XDG_CONFIG_HOME/PacketKite/appearance` on Linux (default `~/.config/PacketKite/appearance`). For troubleshooting, setting `PACKETKITE_LOG_APPEARANCE=1` prints the startup preference, effective theme and OS theme to redirected standard error. No log file is created by the app.

## Build and launch

Software rendering is the development default. For the OpenGL fallback
run `cargo build --release --locked --no-default-features --features glow`.
Each build writes the same executable path. Copy it before switching features.
See the [software renderer evaluation](measurements/SOFTWARE_RENDERER.md) for
the release comparisons, limitations and test commands.

Use stable Rust with rustfmt and Clippy. The tested Windows GNU setup uses x64 MinGW GCC, CMake 3.30 and Ninja. The aws-lc-rs provider needs native build tools. Linux needs a working X11 or Wayland desktop with an XDG file portal and, for the glow fallback, OpenGL. macOS needs Xcode command line tools. For Linux build dependencies see the [packaging guide](packaging/README.md).

Run `cargo run --release --locked` from the repository root. The compiled
executables are in `target/release`. To verify a source build, run the
following checks.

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
entry from that list. OpenAPI editing is described below.

Use **+** or Ctrl+N for a draft, Ctrl+W to close a tab and Ctrl+S to save
the active collection across windows. Use Cmd on macOS. Send captures the
request and independently attempts the same save. Discard restores one
request in every view. Edited temporary tabs offer Save Request, Discard Request and Cancel.

## Editing requests

Use Ctrl+O to open a collection, Ctrl+P to find a request and Ctrl+Enter
to send. Use Cmd on macOS. Escape dismisses a menu before cancelling an
exchange. The method menu accepts custom tokens. Switch between **Stacked**
and **Side by side** and drag the divider. **Hide sidebar** gives the editor
more room. Open **Collection settings** from a collection menu or Tools.

Edit the URL directly or use **Parameters**. Uncheck **=** for a bare key.
The first checkbox controls whether a row is sent. The arrows change order.
A string URL stays a string until a disabled row or description needs an
object. A shorthand request that cannot represent the edit reports a save
error. If raw and structured URLs disagree, choose the intended source before
sending or saving a URL change. Unrelated edits leave the URL intact.

## HTTPS and client certificates

Open Collection settings → TLS to choose trust roots, protocol bounds
and a client identity. The TLS section in request Settings inherits each option separately.
Use Reset override for a single field or Reset overrides for all fields.
Temporary tabs start with the built-in defaults.

- By default both chain validation and hostname checks are on, TLS 1.2
  and 1.3 are allowed, and the bundled Mozilla roots are trusted.
  Choose a DER certificate or a PEM bundle to extend trust. **Use custom
  roots only** excludes all default roots. An invalid bundle blocks Send.
- For mTLS choose a leaf certificate with its issuers in order, then a
  separate private key. Use **Private key password · Ask on use** for
  encrypted PKCS#8. Forget an incorrect password before retrying or replacing
  the key. Optional device storage uses the same native vault as variables.
- Review the origin and local filenames before approving each affected
  send. A disabled check leaves the peer identity unverified. Keep both
  checks enabled when sending secrets. Cross-origin redirects with a
  local identity, custom trust or relaxed policy require a separate request.
- Local paths stay in the user's PacketKite settings under `tls`. Only
  opaque references and policy travel with a collection. Reselect files
  after Save As, moving the collection, or opening it on another machine.
  Removing a selection detaches it. It does not erase the file, previous
  local binding or a remembered password.
- Automatic already offers hybrid exchange. Prefer hybrid also offers the
  supported P-256 and P-384 hybrids. Require hybrid demands TLS 1.3 and
  rejects a classical result. A classical handshake describes that exchange
  alone. The server signature and certificate key have separate rows.

Use Response → TLS for the actual handshake, or TLS details on failure.
Expand a certificate to copy fields and export public PEM or DER.
Collection settings → TLS → Inspect public certificate works offline.
Experimental MTC recognition identifies the draft algorithm marker only.
See [TLS measurements and limits](measurements/TLS.md).

## Variables, authentication and cookies

Open Collection settings → Variables to add an enabled variable. Reference
it as `{{site}}` in the URL, parameters, headers or authentication fields.
Save with Ctrl+S or Save collection. Other windows see pending edits
immediately. Renaming a variable requires updating its references.

Ordinary values and explicit literals are plaintext. For secrets, tick
**Ask on use** and save. PacketKite writes an empty variable plus a version 1
`packetkite.askOnUse` instruction. Other Postman readers may ignore the
instruction. Check the destination in the Send dialog before continuing.
Answers last until exit by default. Choose **Always remember on this device**
per answer for Windows Credential Manager, macOS Keychain or Linux Secret
Service. Linux builds require the D-Bus development files and a running
Secret Service for permanent storage. If unavailable, use memory only.
Use **Forget** before renaming, deleting or replacing a variable or file.
Moving or copying a file changes the lookup path. Reusing the same path,
variable and origin can reuse an answer. Review imported changes first.

Choose the collection or a folder under Authentication → Scope. A request
can override the nearest setting under Authorization. No Auth stops
inheritance and still allows cookies. Basic, Bearer, API Key and Digest
support templates. Temporary requests use their own explicit settings.
Use HTTPS. Query API keys may appear in server and proxy logs.
Redirects default to off. In request Settings, **Follow redirects** allows up to five GET or HEAD
hops. Review blocked redirects manually, especially for credentialed sends.

Collection settings → Cookies shows the shared in-memory jar. Hold to
reveal a value, remove entries individually or clear the jar. Disabling it
pauses sending and receiving. Turn off **Use collection cookies** in request Settings to skip the jar for that request.
Explicit Cookie headers are separate. Remove conflicting headers or
disable the corresponding automatic mechanism. All jars expire at exit.

See the [Windows validation report and screenshots](measurements/ACCESS.md).

## Sessions and privacy

Launch without arguments after a normal quit to restore the main editor.
A fresh session starts with a focused GET. Closing an edited temporary tab
asks whether to save or discard it. Leaving the tab open at quit keeps the
draft, including edits made after Send. Resolve unsaved collection changes
separately. Directory windows contribute unassigned drafts and stay closed.
A failed session write offers Cancel, Retry and Quit without saving. The last
option can lose drafts and bring back older tabs. There is no crash journal.

**Treat session files as private plaintext.** They include paths, literal
request fields, placeholders, response headers and up to 512 KiB of each
latest response. A manually entered secret or a token returned in JSON can
remain on disk. Runtime cookie and authorization response headers are
redacted. Restart never sends a request or reconstructs authentication state.
A previous result can predate the current edits. Missing or ambiguous
requests need manual selection. An unavailable preview does not block editing.

Tools → Session privacy → **Restore previous responses** controls future
response saves independently of open tabs and drafts. Protected exchanges,
cookie traffic and likely login or token results retain status information
with an omission notice. Unknown formats and unexpected secrets can escape
detection. Disable response saving for sensitive work. Confirm **Clear saved
session data** to remove the previous manifest and previews now. Open drafts
remain available and can be saved on the next quit. Collection files,
remembered credentials and the response preference remain intact.

With all windows closed, remove the session directory to forget tabs and
previews. This also removes unsaved temporary requests. Global and appearance
preferences are separate. Check backups and profile synchronization as well.

| Platform | Session directory |
| --- | --- |
| Windows | `%LOCALAPPDATA%\PacketKite\session` |
| macOS | `~/Library/Application Support/PacketKite/session` |
| Linux | `$XDG_CONFIG_HOME/PacketKite/session` or `~/.config/PacketKite/session` |

See the [session format](ARCHITECTURE.md) and [M2b results and screenshots](measurements/SESSION.md).

## Organizing collections

The **+** beside Global starts New Collection. Pick a JSON filename in the
native dialog. The initial display name comes from the filename without
its final extension. Edit the selected name or press Escape to keep it.
The chosen file keeps its path when the display name changes.

The **+** beside the request tabs makes a temporary request. Send leaves
it unassigned. Press Ctrl+S to choose a request name, collection and nested
folder or New Collection. A successful save keeps the same tab and response.
Use a collection or folder context menu to create an item directly. Enter
commits the name. Escape cancels. Use F2 on a selected row to rename it.

Expand the target collection first. Drag an item to an insertion line,
a highlighted folder or a collection root. Hold Ctrl when dropping to copy.
Moving a folder includes its descendants. Find includes collection, folder and request names, methods and URLs.
Unopened files are searched in the background with up to 200 hits. Dragging collection headers changes only sidebar order.

**Structural changes immediately save all pending edits in the affected
collections across windows.** Copy saves only the destination. Remove from
Global keeps files and open requests. Confirming Delete closes affected
tabs only after the save succeeds.

For an external conflict, choose Resolve. Reload from Disk discards shared
local changes. Overwrite File replaces the confirmed external version.
Save As writes a separate copy and keeps the original open. A missing file
requires explicit recreation or Save As. Send remains independent.
If a move is incomplete, inspect both paths and preserve both versions
before taking further action. There is no cross-filesystem atomic commit.

See [M2a results and screenshots](measurements/EDITING.md).

## Bodies and responses

Open **Body** in the request editor. JSON, XML and Text share a source
editor. Changes to indentation, formatting or minification require an edit
or an explicit command. Validation is advisory for raw JSON and XML.
Templates keep their {{variables}} on disk. GraphQL takes a query, an
optional operation name and a JSON object for variables. The form editors
keep duplicate rows in order. Disable a manual Content-Type before
sending multipart data so the generated boundary can be used.

Choose **Binary File** for large files or firmware. Re-select any imported
file on this device. Review all paths and the destination before approving
Send. A file whose length or modification time changed needs reselection.
The client pauses redirects with a body and blocks file replay during
Digest challenges. Use the same origin and send only to a trusted server.

Choose **Hex** or **CBOR** to embed bytes. Select a byte, Shift-click to
extend, enter pairs such as `0x01, 0x02, 0xFF` and use Insert or Write.
The inspector starts at the cursor. CBOR offers typed composition and a
diagnostic subset such as `{1: 3300, 2: 22.5, 3: h'00ff80'}`. Encoding
replaces the embedded value. Decode keeps the original bytes intact.
Use **Collection settings → Overview → Export for Postman** to extract
embedded payloads into a new empty directory. Include the files when
sharing. Postman may require local file selection.

The response toolbar switches views without another Send. Use **Find**
to search original bytes. Right-click a JSON tree row to copy a pointer
or a value. **Save original** preserves content encoding. **Save display**
saves the active formatted or decoded text. For large or private responses,
right-click **Send** and choose **Send and download response** before sending.
This explicitly writes the result, including any secrets echoed by a server.
Choose a new filename. Interrupted downloads cannot be published as complete.

Large unprotected downloads use temporary storage up to 256 MiB per body
and 512 MiB total. Private responses keep a RAM preview only unless
explicitly saved. Closing or replacing a result releases its temporary file.
A restored session has only its retained preview. See [M2e limits and
measurements](measurements/BODIES.md).

### Inspection and selection

Choose **CBOR** on the response toolbar or **Tree** in the CBOR editor.
Select **Split Hex** and drag the divider to adjust the panels. Select a
row to highlight its full encoding. Choose **Header** or **Payload** on a
string to narrow the selection. Choose a byte to reveal its enclosing
node. Use **Tokens** for a linear CBOR listing. The request **Sequence**
switch allows multiple items during inspection. Diagnostic input accepts
comma-separated items and explicit indefinite containers. Encoding can
change floating-point precision and integer widths.

Use **Tree** for UTF-8 XML through 4 MiB or complete uncompressed JSON
through 16 MiB.
Use **Next node** to search decoded JSON keys and values or XML and
CBOR labels and leaf content. Response **Find** searches retained bytes.
F3 and Shift+F3 cycle matches with wraparound. UTF-8 text search uses
Unicode lowercase and word checks. Canonical normalization and full
Unicode case folding are unavailable.
Ctrl+F opens search. Use Shift-click to extend a byte selection, then
**Save selected bytes** for ranges that exceed clipboard limits.
The Hex clipboard limit is 256 KiB of input and Raw accepts 1 MiB.
Large selections can include data outside the current page. Partial
responses only allow saving explicitly selected retained bytes.

Drag beyond the viewport or use Shift with navigation keys to extend a
selection across pages. The text editor copies or cuts up to 4 MiB.
Use **Export text** to save the complete unresolved text independently.
On especially dense pages the editor simplifies syntax colors to keep
typing responsive.

The combined session manifest is limited to 16 MiB. A collection is
limited to 32 MiB including metadata and JSON escaping. If a session
save fails, choose **Cancel** to keep editing and save or export your
work. Quitting without saving can lose temporary requests. Windows
direct downloads require a new destination on a volume supporting hard
links. Explicit downloads and exports can include sensitive content.

See the [final M2e.1 review](measurements/BODIES_1_FINAL.md) and
[earlier measurements](measurements/BODIES_1.md).

## Window Logbook and HAR

Expand **Logbook** above the status bar and drag the grip under its
controls to resize it.
**Keep log** starts off in every window. It records future HTTP sends from
temporary and saved requests in that window. Collapse the panel to keep
working, or turn off recording to pause it. Select a row to read a snapshot.
The time is UTC. A status followed by ! indicates an interrupted response.
Inspection pages through retained bytes in 8 KiB chunks, showing Hex for
NUL or invalid UTF-8. It never submits a request.

**Clear log** leaves the switch and every tab's latest result alone, even
when requests are pending. At 256 reserved entries the next send stops
recording and displays a warning. Clear and re-enable to resume. Closing
the window discards its history. Normal session restoration still applies
to eligible latest tab results.

**Export HAR…** snapshots completed rows when clicked, including failures
and cancellations. Choose a **new filename**. Cancelling leaves the log
alone. A started export can finish after Clear or window close. On Windows
a temporary PacketKite process hosts the native dialog and receives no history.
Dismiss it and wait for confirmation before quitting. Large HAR files can
exceed the size of the recorded bodies by about one third due to Base64.

This is a redacted diagnostic view. It keeps at most 32 headers per side,
32 query pairs with values masked and 8 KiB of eligible request text.
Protected exchanges, file and binary uploads, multipart metadata and
suspect bodies are withheld. Unavailable or partial data is marked.
The existing 256 MiB per body and 512 MiB process spool caps still apply.
**Review exports before sharing.** Unmarked secrets, opaque application
data and personal information can evade detection. See the
[M2f report](measurements/LOGBOOK.md) for precise limits.

## Manual smoke checklist

1. Run `cargo run --locked --example loopback` in a second shell. Use only synthetic headers. The development server echoes the request. Stop it with Ctrl+C.
2. Launch PacketKite, paste `http://127.0.0.1:18080/`, then press Ctrl+Enter (Cmd+Enter on macOS). Check 200, HTTP version, time, size, selectable Body and Headers. Try /404, /delay followed by Esc or Cancel, and /large for temporary storage and exact export. Drag the divider and resize the window.
3. Try long URLs, long header values, duplicate keys and disabled rows. Focus the empty header row without typing. Confirm no header was added. Tab between fields and copy a selection. Check both themes and desktop scaling.
4. Copy `fixtures/postman/roundtrip.json` to a disposable directory. Use Open collection or Ctrl+O and select Lab → Devices → List devices. Save with Ctrl+S. Confirm bytes and modification time are unchanged. Set X-Device to walter-02 and Send. Compare against `fixtures/postman/expected-after-edit.json` with `Get-FileHash`. Check repeated tags, absence of X-Disabled on the wire and the sibling script warning.
5. On another disposable copy, change the header and make the file read-only before Send. Expect HTTP 200 alongside Not saved. Toggle Hide sidebar. Restore write access, choose Retry save and confirm the server receives no second request. Repeat with an external edit and confirm external bytes survive. Use Resolve and Save As to preserve a separate copy. Verify a newer external edit prevents an outdated overwrite.
6. In two disposable files, create nested folders, move one request and Ctrl+drag a folder to copy. Reopen both files and check order. Confirm that cancelling a deletion or removal changes neither file.
7. Close a modified collection tab, cancel, then save. Send a temporary POST to loopback. Change the draft URL, switch layouts, discard a second temporary tab and quit. Relaunch without arguments with the server stopped. Check the latest draft, previous result, active tab, layout and absence of the discarded tab.

8. Record two loopback sends in one window and leave a second window off.
   Pause recording, send again and inspect both historical rows. Cancel
   Save As, then export to a new file. Clear while a delayed request runs.
   Confirm no late row appears and restart with the HAR still present.

## Compatibility and limits

Each window can show multiple collections and request tabs. Each tab can run one exchange. File edits cover methods, string and structured URLs, query rows and headers. Unsupported request bodies, unresolved variables and unsupported authentication block dispatch. Postman scripts and tests stay in the file and never run. Select Learn more beside the warning for details. Send and Connect need no script confirmation. Response previews retain up to 512 KiB each within a shared 8 MiB budget. Raw and Hex views use 16 KiB pages.

[Measurements and captures](measurements/README.md) · [Architecture](ARCHITECTURE.md) · [Milestones](PROGRESS.md)

## Editor shortcuts and response details

Open **Help → Keyboard shortcuts** for the current platform. Use Ctrl+L
(Cmd+L on macOS) to select the request URL. Paste a replacement and
press Ctrl+Enter (Cmd+Enter) to send. Esc cancels an active HTTP request.
Use **Settings** for redirects, collection cookies and TLS. **Send body**
lets you omit a body while keeping it editable.

In a narrow request pane, select the current section name to switch
sections. Widen the window or hide the sidebar to restore side by side
if the panels temporarily stack. The selected section follows its tab.

**Cookies** shows names and security flags from the final response.
This view hides values and does not indicate whether a cookie was
accepted. Collection settings → Cookies shows the active jar.
**Timing** shows the time to the final headers, the remaining time
and the total. The first interval includes any redirects. The second
includes response processing and file writes. Restored results keep
total elapsed time only. Switching views does not resend a request.

## WebSocket smoke check

On a disposable copy of fixtures/postman/mixed.json select Device events,
then Read devices. Check the 19-byte preview without connecting. Set a
loopback echo URL, press Connect and Send message, then inspect Hex and
disconnect. Save a named message before enabling its independent connect
and reconnect triggers. Connection changes apply on the next Connect.
Socket.IO requires direct Engine.IO 4 WebSocket transport. Enter arguments
as a JSON array. For Custom Binary choose Design record layout and load
the gateway example or build fields manually. Use a length row immediately
before its payload. Named messages and namespace auth are file content.
Keep sensitive literals out of them. The timeline is private to the tab.

## OpenAPI smoke check

Use File → New OpenAPI document for a .yaml, .yml or .openapi.json
contract. On a disposable copy of fixtures/openapi/with-extension.yaml,
expand Untagged, select listDevices and review Operation details.
Right-click the operation, choose Duplicate as variant, rename the copy
and edit its headers. Save, reopen and check the variant. Collection
settings offers clean export to a new file and Postman export to an
empty directory. An unchanged operation does not insert an extension.
Bindings use method, path and operationId. Review diagnostics in settings
after an external change. Relative servers use a base_url variable.

For the independent Postman checks, put the supplied offline package
in offline/ and set KITE_CHECK_EXPORTS=1 for
`cargo test --locked --test contracts --test websocket -- --nocapture`.
The checker reads temporary files produced by the real save and export
paths. It is optional and is never part of the application.

### Reuse a binary layout

In Custom Binary, expand Design record layout, load the gateway or add
fields, enter a layout name and choose Share on save. Save the collection.
Other connections can select that name in Collection layouts. Choose
Detach editable copy before changing a shared definition. Existing named
messages keep their field values. A copy to a collection with a different
definition of the same name stops before either file changes.

The timeline keeps up to 1,000 rows per tab within the byte budgets.
Older, Newer and Latest move between groups of 32 matching rows. Use
Previous and Next inside a large message to inspect subsequent 4 KiB
slices. Filtering uses the displayed slices. On Windows, set
`KITE_SOCKET_SOAK=120` and run `python -B tools/socket_windows.py` for
a private loopback run with 120,000 extra frames and memory samples.

### Use a contract with multiple choices

Expand Operation details to switch servers, load a media example or
choose a supported authentication scheme. Loading an example replaces
the draft body and Content-Type. Server changes retain query rows,
including disabled ones. Check the URL and credentials before Send.
A relative server uses the collection variable `base_url`.

If a binding disappears, open the context menu on the unbound row and
choose Reassign variant. Selecting a target saves the change immediately.
The target provides the destination and method. The variant keeps its
name and explicit header, authentication and body overrides. Review these
before sending to a different origin. Other operations remain usable.

Conversion creates server variables for absolute bases and includes
examples with numeric response codes. It exports the chosen request
body and authentication. Alternate request templates, schema validation
rules, callback execution, and WebSocket connections are outside the
Postman HTTP mapping. Use the original contract to change those choices.
