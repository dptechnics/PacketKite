# PacketKite M0 and M1

## M1a renderer decision

The approved development default is software on Windows. Cargo features are
portable, so this is also the starting configuration elsewhere. Use only
`--no-default-features --features glow` for the OpenGL fallback. The Windows
working set, startup and active CPU results justify the change. Linux and
macOS, accessibility, native IME and clipboard, physical DPI changes, battery
use, glyph coverage and SIMD review remain open.

`src/main.rs` constructs one shared application type and delegates the native
loop to eframe (optional glow) or `src/software.rs` (software). Both feed the
same egui editor, appearance, collection, transport and response code. The
software host uses winit and egui-winit for events and platform output. Each
window owns its state, context, texture mirror and softbuffer surface. Tokio
completions wake the event loop by proxy. Native redraws are immediate and
egui animation requests use a deadline. The opt-in review feature exercises
additional empty editors without workspace or document sharing.

See [M1a results](measurements/SOFTWARE_RENDERER.md) and the [vendored
rasterizer changes](vendor/egui_software_backend/README.md).

## M0 and M1 baseline

DESIGN.md governs product behavior. One stable Rust package separates a desktop binary from a headless library.

* desktop owns a temporary GET and one open collection. A selected index refers into shared drafts. Eframe/egui 0.38.1 (MIT or Apache-2.0) provides native input, clipboard and scaling. Start with glow, default fonts, X11 and Wayland. Measure driver overhead before committing to a renderer. rfd (MIT) supplies native file selection.
* request validates editable templates and builds an owned, immutable outbound snapshot. Runtime data never enters the document.
* transport uses one two-worker Tokio runtime (1.54.2, MIT). Hyper 1.13.1 (MIT), hyper-util and http-body-util provide HTTP framing, Tokio IO and streamed frames. One active exchange and one bounded preview in this slice. Cancellation drops network work. Completion wakes the event loop.
* reqwest 0.13.5 (MIT or Apache-2.0) TlsInfo lacks the chain and group required by §2.27. Use tokio-rustls 0.26.6 over rustls 0.23.49 (MIT option) with aws-lc-rs for hybrid exchange and webpki-roots for trust. Inspect the serving stream before HTTP, allowing the same connector boundary for future WSS. No diagnostic replay. No pooling, signature hook or failed handshake chain yet.
* document indexes JSON token ranges using serde and serde_json. Source bytes and immutable saved revision stay separate from the editable fields. Save snapshots go to blocking workers independently of HTTP. Stage validated patches with tempfile beside the source, compare source bytes again and atomically replace. Serialize writes and keep newer edits dirty. No session store, background sync or script runtime.
* Tests use private copies and ephemeral loopback listeners. rcgen generates local TLS identities only in tests.

See Cargo.lock for resolved versions. Distribution requires a complete transitive notice inventory in M5.

## M1 desktop and measurement boundaries

The thin binary creates a single native eframe window and a two-worker Tokio runtime. The desktop module owns selection, the temporary draft, one active task, and the latest reply. The UI never waits for a network result or disk operation. Each job has a one-result channel and requests repaint on completion. Dropping the active handle cancels the HTTP task and its connection driver. Closing with unsaved collection changes needs an explicit decision.

* `desktop/style.rs` sets logical spacing, colors for both system themes, the kite icon and vector controls. Windows loads just Segoe UI regular and semibold from the system font directory on a worker. The default fonts remain available for fallback and monospace. No platform font is distributed. Focus uses a steady caret.
* `desktop/appearance.rs` uses the shared egui context's ThemePreference. System tracks native theme events without polling. Egui synchronizes native decorations for each viewport. Reuse the same menu function for View → Appearance when the full menu bar exists. The startup read overlaps window creation. A later manual choice supersedes a pending read. Writes on the blocking pool serialize by revision and atomically replace just the appearance file. Review captures continue to select their explicit palette with KITE_DARK.
* `desktop/editor.rs` lays out one shared method and URL bar and a scrollable header grid. Stable widget IDs preserve focus across row materialization. A blank temporary row is transient until input. File-backed rows retain their source ordering and disabled flags.
* `desktop/collection.rs` owns the immutable indexed document in an Arc and a draft map keyed by request index. Selection computes the breadcrumb. The active save owns a snapshot. Later explicit saves coalesce into one pending snapshot. Completion updates the base revision, leaving later edits dirty. Retry calls Save only. A stalled save cannot prevent dispatch. The sidebar and toolbar share failure state.
* `desktop/response.rs` reads one 8 KiB page at a time from the bounded reply. Changing views never sends a request. Preview text uses lossy UTF-8 conversion, including at a page boundary. Large payloads beyond 512 KiB are counted and discarded for M0/M1. No spool or export yet.
* `desktop/review.rs` is compiled only with the opt-in review feature. The optional png crate encodes egui's own framebuffer. It is already present transitively in the GUI stack. The harness uses temporary fixture copies and loopback. Normal builds contain no timing or screenshot hooks.

The M1 adapter uses exact byte comparison instead of a hash and checks before staging and immediately before replacement. The 32 MiB source cap is an interim protection. The temporary JSON index and staged text can still exceed that amount. No portable atomic compare-and-swap is available across independent editors, so a last-moment change between recheck and replacement remains possible. Symlink targets are refused. There is no file watcher or conflict resolution dialog yet.

Release data, measurement boundaries and screenshots are in [measurements](measurements/README.md). The renderer remains provisional pending cross-platform measurements.
