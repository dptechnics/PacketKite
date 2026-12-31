# PacketKite v0.1.0-beta.2 for Windows and Linux

This beta adds Linux packages and GitHub-hosted builds with verifiable
provenance. It keeps the file-based HTTP, WebSocket and Socket.IO workflow
from beta.1. The source, workflow and build logs are public.

## Choose a download

- **Linux x86-64** — DEB, RPM or AppImage.
- **Linux ARM64** — DEB or compressed tar archive.
- **Windows x64** — portable ZIP or MSI for all users. Extract the whole
  ZIP before launching. Close PacketKite before installing an update.
- **Source** — the PacketKite source ZIP contains the exact tracked files,
  Cargo.lock, tests, fixtures and notices for this revision.

The Linux builds target Ubuntu 24.04 or a compatible recent system with
glibc 2.39 or later. A graphical session and a desktop portal are needed
for normal use. For Debian packages use `sudo apt install ./packetkite-0.1.0-beta.2-linux-x86_64.deb`
or substitute the aarch64 file. For the AppImage, make the downloaded file
executable and run it. Use `--appimage-extract-and-run` if FUSE is unavailable.
For the ARM64 archive, extract it and keep `kite` next to `packetkite`.

## Verify a download

With a recent GitHub CLI, substitute the name of the file you downloaded.

```sh
gh attestation verify packetkite-0.1.0-beta.2-linux-x86_64.deb --repo dptechnics/PacketKite --signer-workflow dptechnics/PacketKite/.github/workflows/native.yml
```

Check the reported source revision against the release commit. You can
also verify SHA256SUMS the same way, then compare individual hashes with
`sha256sum` or PowerShell's `Get-FileHash`. These checks establish where
the packages were built. Independent byte-for-byte reproducibility has
not been demonstrated.

## Limitations

- Windows binaries lack Authenticode signatures. Windows may display an
  unknown publisher warning. Windows Installer displays 0.1.0 for both
  betas, so check the full version in About. Installing beta.1 over beta.2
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
