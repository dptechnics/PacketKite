> Historical milestone brief. For current setup and usage, see [README.md](README.md).

# PacketKite · Codex handoff

The engineering baseline is DESIGN.md, specification 1.0, dated 18 December 2026. This is a specification and fixture bundle. It contains no desktop executable or deployment credentials.

## First session on Windows

1. Extract the contents into a local `packetkite` directory. DESIGN.md and CODEX_START.md should be in the project root.
2. Open that folder in VS Code. In Codex, paste the contents of CODEX_START.md or use the following line.

> Read DESIGN.md and CODEX_START.md. Implement the first Codex task in this folder, run the checks and stop after M1 for review.

3. Review the runnable native client, the no-op and one-header diffs, cancellation behavior, measured release build and known limitations. Keep original fixtures unmodified. Progress through §7 one milestone at a time after review.

## First review

- Can I immediately type a URL, send to a local service, cancel a delayed request and see a real 404 response?
- Can I open a nested request in a temporary copy of the supplied collection and change just one header without rewriting scripts, examples or unknown fields?
- Does the edited request reach the server once even when the file is unwritable? Can I retry the save without repeating the request?
- Does a file modified by another process survive an automatic save attempt?
- Are startup and memory numbers measured for the release executable? Which TLS fields can the actual HTTP connection expose?

The startup release check is a product requirement for M5. It must not delay the first interactive frame. Develop it against a synthetic transport. The deployment path and signing arrangement are proposals until configured and verified by the project owner.

## Included files

- DESIGN.md contains all 36 decisions. Sections 3–6 cover implementation and performance. Section 7 defines delivery gates.
- CODEX_START.md is the first task, ready to paste.
- fixtures/README.md lists inputs, expected outputs and release-check cases.
- LICENSE contains GPL version 3. Use GPL-3.0-only for PacketKite's Cargo metadata.
