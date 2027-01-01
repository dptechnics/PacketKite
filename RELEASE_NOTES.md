# PacketKite v0.1.0-beta.3 for Windows and Linux

This maintenance release fixes ten community-reported bugs. Users
working with TLS policies or authenticated sockets should update.

## Security and privacy

- Explicit TLS versions and non-automatic key exchange settings require
  HTTPS or WSS. Check the URL if a plaintext request now stops before
  connecting. Inherited settings apply too. (#9)
- WebSocket and Socket.IO upgrade failures show the HTTP status and
  omit server response bodies, which can contain credentials. (#7)

## Collections and requests

- Save YAML OpenAPI requests with labels such as `Get item #1` repeatedly
  and export the clean contract. Actual inline comments still block
  ambiguous edits. (#2)
- Save shared WebSocket layouts from nested folders while preserving
  surrounding JSON whitespace and a UTF-8 byte order mark. (#3)
- Keep unresolved legacy OpenAPI variants ahead of WebSockets. (#8)
- Disabled or absent request bodies no longer block redirects or
  WebSocket upgrades. Active bodies still require review. (#5)
- Engine.IO CLOSE ends the session without automatic reconnection. (#4)

## Desktop and storage

- Recover spool capacity after a failed logbook write. (#6)
- Scroll to the last page of UTF-16 responses in Raw view. (#10)
- Keep the selected tab when saving and closing an earlier temporary tab. (#11)

Thank you to everyone who reported these issues. The repository also
has issue forms and monthly grouped dependency updates. (#12, #13)

## Choose a download

- **Linux x86-64** — DEB, RPM or AppImage.
- **Linux ARM64** — DEB or compressed tar archive.
- **Windows x64** — portable ZIP or MSI for all users. Extract the whole
  ZIP before launching. Close PacketKite before installing an update.
- **Source** — the PacketKite source ZIP contains the exact tracked files,
  Cargo.lock, tests, fixtures and notices for this revision.

The Linux builds target Ubuntu 24.04 or a compatible recent system with
glibc 2.39 or later. A graphical session and a desktop portal are needed
for normal use. For Debian packages use `sudo apt install ./packetkite-0.1.0-beta.3-linux-x86_64.deb`
or substitute the aarch64 file. For the AppImage, make the downloaded file
executable and run it. Use `--appimage-extract-and-run` if FUSE is unavailable.
For the ARM64 archive, extract it and keep `kite` next to `packetkite`.

## Verify a download

With a recent GitHub CLI, substitute the name of the file you downloaded.

```sh
gh attestation verify packetkite-0.1.0-beta.3-linux-x86_64.deb --repo dptechnics/PacketKite --signer-workflow dptechnics/PacketKite/.github/workflows/native.yml
```

Check the reported source revision against the release commit. You can
also verify SHA256SUMS the same way, then compare individual hashes with
`sha256sum` or PowerShell's `Get-FileHash`. These checks establish where
the packages were built. Independent byte-for-byte reproducibility has
not been demonstrated.

## Limitations

- Windows binaries lack Authenticode signatures. Windows may display an
  unknown publisher warning. Windows Installer displays 0.1.0 for these
  betas, so check the full version in About. Installing an older beta over beta.3
  may replace it.
- Linux smoke tests use X11 under Xvfb. Physical displays, Wayland sessions,
  desktop keyrings and native RPM distribution installs need user testing.
  No macOS download is included.
- Windows screen reader support remains incomplete. Physical high-DPI,
  multi-monitor use and import into Postman desktop remain unverified.
- Try a copy of your collection first. Sending can save edits. Postman
  scripts never execute. Live update checks remain disabled.

Please report issues with reproduction steps and sanitized examples.
Keep credentials, private API files and raw traffic out of public issues.
