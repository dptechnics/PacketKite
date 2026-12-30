# Building PacketKite packages

Build from a clean tracked checkout. Run `cargo build --release --locked`
with the native stable toolchain and the default software backend.
The script only packages existing binaries. It needs Python 3.11 or
later, Git, Cargo, cached source dependencies and an unused output path.

| Target | Local command | Additional prerequisites |
|---|---|---|
| Windows x64 | `python -B packaging/bundle.py target/dist --msi` | 64-bit Python 3.11 or 3.12 with msilib |
| Linux x86_64 | `python3 -B packaging/bundle.py target/dist` | dpkg-deb, rpmbuild, appimagetool |
| Linux aarch64 | `python3 -B packaging/bundle.py target/dist` | dpkg-deb and tar |
| macOS | `python3 -B packaging/bundle.py target/dist` | Build both Apple targets with Cargo --target, then use lipo and hdiutil |

The native MSI uses Program Files and adds kite to the machine PATH at
installation. Portable ZIP users can launch packetkite.exe or run
`.\kite.exe` in the extracted folder. Optional PATH changes are manual.
On macOS the command is in PacketKite.app/Contents/MacOS. Linux system
packages put both executables in /usr/bin. No file associations,
automatic installation, startup agents or background services.

The script packages the tracked source at HEAD, the lockfile, GPL text,
current-target dependency inventory and available license files.
Review the inventory for missing notices and non-code assets. Build and
test on each target, verify dependencies and compare the checksum file.
The scripts create unsigned candidates. Verify the source revision,
checksums, licenses and release notes before distributing a build.
The Windows installer uses the numeric portion of the Cargo version.
A beta and its stable counterpart can share an MSI version number.
Avoid installing the beta over a stable release with the same number.

## Release feed contract

The app stays offline unless PACKETKITE_RELEASE_PUBLIC_KEY was set at
compile time to a base64-encoded 32-byte Ed25519 public key. Configure it
only after reviewing deployment of the fixed HTTPS origin packetkite.dev
and /releases/stable.json. The response is a JSON object with two
base64 strings named payload and signature. Sign exactly the decoded
UTF-8 payload bytes. Include version, released and expires (Unix seconds),
security (boolean), notes (URL), and artifacts (array of target, url, size
in bytes and sha256 in hex). Use one target per Rust OS-architecture pair
such as windows-x86_64 or macos-aarch64. The universal DMG can appear
under both Mac target keys. All URLs must use the official HTTPS origin
and /releases/ prefix. Development tests generate ephemeral test keys.

Keep the private signing key offline. Before rotating, ship a transition
build through the currently trusted channel with the replacement public
key. Coordinate the switch with an overlap period and a documented
manual recovery path for clients that miss the transition. Verify live
metadata, native installation, uninstallation and signing separately
before any public release.

After building, run `python -B packaging/verify.py target/dist HEAD`.
For a previous build replace HEAD with the matching commit. This checks
the artifact set and hashes, ZIP integrity, tracked source inventory,
license and lockfile, required Windows portable files and MSI tables.
It does not install the application. For an offline source rebuild,
extract the source ZIP into a fresh directory, enter its top-level
folder and run `cargo build --offline --release --locked` with the
toolchain and dependency cache described in the main README.

## Native verification

Use `python -B packaging/check.py target/candidate` in a clean checkout
with an unused output path. The driver runs formatting, Clippy, both
renderer suites, default release builds, packaging, checksum and source
checks, then compiles the extracted archive with cached dependencies.
Install tests are separate. The Windows verification also checks MSI
action ordering for downgrade detection, upgrade removal and PATH updates.

The manual workflow in `.github/workflows/native.yml` requires trusted
disposable self-hosted runners labelled packetkite, plus OS and CPU.
Each needs the tools in the table, Python available as python, stable
Rust with rustfmt and Clippy, and a preloaded Cargo cache. Mac runners
need both Rust targets. Use fresh workspaces. The checkout step accesses
GitHub. The build driver forces Cargo offline. Artifacts stay on the
runner. The workflow has no publishing or signing step.

When a crate lacks a standalone license file, inspect PROVENANCE.txt and
Cargo.toml in its notice folder. Supplemental texts use the declared
Apache option, the Boost standard text or the allocator project's
sibling crate license. The driver stops on unrecognized missing licenses.
Review notices and assets on each target before distribution.

Linux desktop metadata offers the specific *.postman_collection.json
pattern in Open With. Select a preferred app through desktop settings.
The package does not set a default handler. Mac images include instructions
for exposing kite using the user's shell profile. The verification driver
also needs rpm on Linux x86_64 for the package digest check.
