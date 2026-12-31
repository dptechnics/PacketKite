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

## Hosted checks and release drafts

The [native workflow](../.github/workflows/native.yml) builds from Cargo.lock
with Rust 1.101.0. On pushes and pull requests it runs rustfmt, Clippy,
both renderer suites and a release build on Windows x64, macOS Apple
silicon and Ubuntu 24.04 x64 and ARM64. The macOS job checks compilation
and tests only. Never run the installation scripts on your workstation.

Linux needs GCC, CMake, pkg-config, OpenSSL, D-Bus, X11, Wayland and
xkbcommon development headers. The workflow lists Ubuntu package names.
The test VMs install and purge the DEB, compare executable hashes,
launch the native UI on Xvfb and forward a second window via kite.
On x64 the jobs also extract RPM and AppImage payloads for comparison.
The AppImage combines a pinned MIT-licensed [type-2 runtime](https://github.com/AppImage/type2-runtime/commit/fedfad51acc2860b2916a1eef32ba4a500ff31ef)
with a SquashFS filesystem. Its digest is checked before packaging.
Keep the [runtime notice](AppImage-LICENSE) with the image. Local builds
can use appimagetool instead. The Windows job tests replacement of the
published beta.1 MSI, repair, binary identity, PATH and uninstall.

Each native job runs with read-only repository access. On push, the
assembly job requires all three complete package sets. It compares all
source ZIP entries against Git blobs and merges the platform checksums.
Download the verified-packages artifact from the corresponding run.
Pull requests cannot create releases or attestations.

To prepare a release, update Cargo.toml, Cargo.lock and RELEASE_NOTES.md
together. Run Native checks on main with the draft option, or push a
matching v-prefixed version tag on a commit already in main. A push to
main whose tip commit starts with `release: prepare draft ` also opts
that specific revision into the same flow, without creating a public tag.
Only the official repository can create a draft. The pipeline verifies provenance
for every file, including SHA256SUMS. Existing releases are never replaced.
Review the draft and publish separately. The GitHub-generated source
archives are separate from the verified PacketKite source ZIP.

Use the command in the project README for each downloaded asset and
compare the reported source digest with the commit behind the tag.
On Linux, if all packages are present, verify SHA256SUMS first with
GitHub CLI and then run `sha256sum -c SHA256SUMS`. These provenance
checks establish which Actions workflow produced the files. They do
not establish independent reproducibility, platform code signing or
the correctness of the source.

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
