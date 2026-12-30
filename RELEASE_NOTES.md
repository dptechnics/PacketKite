# PacketKite v0.1.0-beta.1 for Windows x64

This first beta focuses on working with API files on your own machine.
Open a collection or directory with `kite`, edit a request and inspect the
response. PacketKite needs no account and collects no telemetry.

## What's included

- HTTP requests, authentication, cookies, TLS inspection and client certificates
- Postman Collection v2.1 editing and OpenAPI 3 operations and variants
- WebSocket and direct WebSocket transport for Socket.IO 4
- Text, binary and structured response views, a window logbook and HAR export

## Choose a download

- **Windows x64 ZIP** — extract the entire folder and run `packetkite.exe`.
- **Windows x64 MSI** — installs for all users in Program Files and adds
  the folder to the machine PATH. Administrator approval is required.
  Windows Installer displays the numeric version 0.1.0.
- **Source ZIP** — the tracked source for this release, including Cargo.lock,
  fixtures, tests, license and third-party notices.
- **SHA256SUMS** — hashes for the three PacketKite archives and packages.
  In PowerShell, run `Get-FileHash .\packetkite-0.1.0-beta.1-windows-x86_64.zip -Algorithm SHA256`
  or substitute the MSI filename. Compare the output with the matching entry.

The binaries and installer are unsigned. Windows may show a publisher warning.
Download only from the project's release page.

## Before testing

Use a copy of your API files. Sending from a collection can save edits.
Postman scripts and tests are preserved but never executed. Review saved
sessions and HAR files for sensitive information before sharing them.

## Known limitations

- Windows accessibility probes found no editor controls. Screen reader
  support remains unverified.
- Simulated scaling was tested. Physical high-DPI and multi-monitor
  configurations still need testing.
- Postman exports passed offline validation. Import into the Postman
  desktop app remains unverified.
- Live update checks are disabled. Linux and macOS binaries are not
  included in this beta.

Please report issues with steps to reproduce and sanitized sample data.
Do not include credentials, private collection files or raw traffic logs.
