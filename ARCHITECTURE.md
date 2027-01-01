# PacketKite through M2f

## M2f window history

A Desktop owns one PanelState independently of the shared document
store. The Send handler reserves a slot only when enabled. A weak ticket
crosses asynchronous preparation, picker and vault boundaries. Cancelled
preparation leaves no visible exchange. Empty abandoned reservations
are reclaimed at the next reservation. A successful preparation installs
a sanitized request immediately before transport. Rows sort by monotonic
start and identity, independently of completion or the wall clock.
The result cell is write-once. Dropping an active recording fills it with
a cancellation if no outcome won the race. Clear swaps storage generations
and forgets all slots and the inspector job. No worker has an insertion
channel. A late worker can at most finish an unreachable old slot.

The HTTP capture module borrows the plan before sending and the reply at
completion. The log retains neither. It applies the protected-operation
flag before inspecting resolved fields. The hop layer protects cookies,
auth, selected uploads and restricted TLS. Response scanning carries 16
bytes across blocks. A match releases the automatic spool. This is
heuristic for arbitrary server output. See [policy and tests](measurements/LOGBOOK.md).
The log has no session, preference or document serializer.

Large bodies share immutable Arc spools with the viewer. Small eligible
previews append to one anonymous file per window generation on a blocking
worker. A mutex serializes append and seek/read. Each range has fixed
bounds. The underlying file owns its entire byte reservation through the
last reference, including outstanding snapshots. Storage failure leaves
metadata. The eight-MiB preview budget belongs to live responses only.

Inspection uses the same range reader as the viewer with separate selection,
page and job state. Export freezes completed slots before opening the native
picker. Requests that finish later are excluded. Running blocking jobs
can outlive their windows. The worker streams one entry at a time into a
sibling temporary file, flushes, syncs and publishes without replacement.
No existing destination is opened for writing. The picker and worker
can hold the selected generation until completion. Closing the window
while choosing drops the awaiting job, so a later dialog result is
ignored. An already started blocking write can finish. On Windows only,
a transient invocation of the same executable opens the native Save As
dialog before normal launch parsing. It gets no trace data or destination
arguments. It returns a UTF-16LE path over a private stdout pipe, or
empty output on cancellation. This isolates persistent Windows shell
allocations observed in repeated dialog tests. Dismiss an outstanding
dialog to allow worker shutdown. Other platforms use rfd asynchronously. See the M2f report for HAR
conventions and resource measurements.

## M2e.1 completion pass

These final details supersede the corresponding earlier review notes.
See [final measurements and limitations](measurements/BODIES_1_FINAL.md).

* Source selection stores an absolute anchor and caret in UTF-8 bytes.
  Only the visible page is lent to TextEdit. The controller intercepts
  range edits before page-local input and records one delta. Focus stays
  with the source during drag and release. A shared viewport helper
  requests a frame only while advancing scroll or changing pages.
  Raw and formatted views map glyph positions back to scalar boundaries.
  The byte grid retains original byte offsets across changes of window.
* The syntax pass falls back to one foreground after roughly 384 sections.
  Search and selection backgrounds are independent. Literal search uses
  bounded windows, optional Unicode lowercase with an original-offset map
  and scalar word checks. JSON tree navigation moves the existing tree
  to a worker while searching decoded keys and values. Display and depth
  safeguards still apply. CBOR and XML search also examines leaf content.
* A debounced session size estimate omits replaceable response bodies.
  The final manifest has a 16 MiB ceiling. Optional previews are dropped
  first if their metadata would prevent saving the drafts. Failed normal
  shutdown stays in the session recovery dialog until the user decides.
  The 32 MiB collection ceiling remains independent.
* Automatic response storage checks the previous 16 bytes with every
  new block for late privacy markers. Detection releases the spool and
  prevents session content persistence. Already written bytes may have
  reached disk. Recognition remains heuristic.
* Windows direct downloads use exclusive create-new handles with
  delete-on-close. The flushed stage is hard-linked to a new destination
  before handle release. No path-based deletion or startup sweep runs.
  An existing target or unsupported hard link fails publication. Other
  platforms keep the earlier named-file behavior.

## M2e.1 refinements

These changes supersede the corresponding M2e limits below. See
[ownership, lifecycle and measurements](measurements/BODIES_1.md).

### Editor snapshots

An editor remembers the Arc identifying its published version. Before
drawing, it drops its identity reference and moves the contents out of
a unique Arc. An unchanged frame restores the contents in place. A
changed frame moves the body into a new shared snapshot. With another
owner, the editor makes a working copy on first use and retains it until
publication or invalidation. An outstanding save, sibling window or
request therefore retains exactly the version it captured. An unopened
serialized body is materialized by a worker and remains unmodified on
disk until an edit. Deserialization moves raw strings out of metadata.
The serde serializer borrows raw text while emitting the body map.

Text undo records the common-prefix offset and just the removed and
inserted UTF-8 ranges. Retention stops at 256 operations or 4 MiB.
Page-local widget undo is cleared. Hex history holds 128 changes or
1 MiB. Body replacement and external snapshot changes invalidate history.
The view still uses contiguous strings. Length-changing edits can shift
the suffix or reallocate, and explicit operations can still require
a complete immutable input and separate output. Highlighting covers
the current 16 KiB page. JSON validation can use borrowed RawValue
without formatting. XML validation is separate from indentation.

### Navigation and structured inspection

A byte selection stores two absolute endpoints. Clipboard and export
derive half-open ranges checked against the retained length. Raw pages
map displayed scalar boundaries to original UTF-8 or UTF-16 offsets.
Hex uses virtual rows and shared read-only and editable grid controls.
Counted response search scans overlapping 64 KiB windows on a worker
and retains only the first, last and desired hit. Each new job replaces
the receiver and signals cancellation of the old one. Counts use
non-overlapping hits, ASCII case folding and byte word boundaries.
The search applies to retained entity bytes, including content encoding.

CBOR and UTF-8 XML use a bounded preorder index of original spans.
Each row has a parent, a subtree end, a header boundary and a compact
label. Binary search followed by parent traversal finds the smallest
containing span. A selection across roots has no single owner. The grid
uses the same bytes. The request editor lends its buffer to the inspector
during drawing and uses a transient snapshot for indexing. Break bytes
belong to indefinite containers. Tree UI construction is virtualized,
though the index itself is built up front with depth 64 and 65,536
nodes maximum. XML syntax validation precedes fragment indexing.
No DTD, external schema or entity retrieval is allowed. Content decoding
changes the offset space. Save original always exports the retained
encoded entity. Node export is disabled on encoded responses.

Explicit JSON Tree can inspect complete uncompressed input up to
16 MiB. It validates one source and expands levels on demand without
a full owned JSON object graph. The 4 MiB cap remains for decoded
structured data, XML and CBOR. Automatic view choice is unchanged.

### Session ownership and response privacy

Only previews referenced by the previous version 1 session manifest,
with valid generated names, regular file type and expected length, are
eligible for cleanup. Publication removes obsolete previews only after
the new manifest succeeds. Clear removes known previews before deleting
the manifest so a filesystem error can be retried. Unrecognized or
unreferenced files are left alone. Local profile permissions remain
part of the trust boundary. The manifest is separate from anonymous
transfer spools. On Windows the latter use exclusive, delete-on-close
handles. Direct downloads use named staging files in the chosen folder.
A process crash may leave an unpublished named file. No directory-wide
pattern sweep runs at startup.

Login paths and sensitive query names affect privacy across redirects.
Before starting a spool the worker checks the prefix including the frame
crossing the preview boundary. This is bounded heuristic detection.
Late secrets can still reach disk. File Digest replay remains blocked
because reopening or rewinding does not establish immutable source
identity and the sent bytes cannot safely be assumed reproducible.

## M2e payloads

### Source and dispatch

`request::Draft` owns an optional reference-counted `body::Body`.
Absence differs from a zero-length entity. File-backed collections keep
a serialized source fragment per request with a body. This duplicates
that fragment in the index but delays interpreting body metadata and
Base64 until editing, sending or extracting. Per-view editor state stays
outside the shared collection. An edit publishes a new immutable template.
The collection writer patches just the affected request members and
performs its normal external-change checks, including during Send.
Unknown object fields and row descriptions travel with the corresponding
template or row. An explicit incompatible mode replacement discards the
old body after confirmation.

`access::Pending` snapshots the unresolved draft at Send. A worker
materializes the body and discovers protected variables. Substitution
runs again with answers only for the outbound copy. Text, GraphQL and
enabled textual form fields participate. File paths and binary bytes
never undergo substitution. Raw JSON can be intentionally invalid.
GraphQL variables must form an object for envelope construction.
Explicit Content-Type wins except that multipart requires an automatic
boundary. Conflicting framing headers remain rejected. The transport
sets the actual length after encoding and inspecting authorized files.

Hyper uses the existing HTTP/1.1 and HTTP/2 connectors, TLS observation,
cookie and authentication code. An immutable Bytes owner shares raw or
embedded bytes. A prepared form or GraphQL envelope occupies an encoded
buffer. Digest can reuse these exact bytes. Streamed files are one-shot.
A redirect with a body or a Digest challenge requiring file replay stops
with a diagnostic. No unapproved destination receives the entity.

### Upload trust

Native selection creates an opaque identifier scoped by resolved
collection path and upload role. Local settings contain the chosen
relative or absolute path and selection metadata. Imported src strings
are inert. Approval lists the local paths and the effective origin.
The worker checks size and modification time after approval, then opens
up to 64 regular files for streaming. File contents are read in 64 KiB
chunks. A short read aborts. Metadata checks cannot detect a change that
preserves both size and modification time or prevent concurrent writes.
Choose a stable file and check the approval dialog. Save As or relocation
can require reselection. Local profile permissions remain a trust boundary.

Hex and CBOR use the §2.29 embedded extension. Export for Postman stages
separate binaries in an empty chosen directory and rewrites corresponding
file references in a copy. Existing files are never replaced. A late
publish failure can leave completed extracted files. This is separate
from saving the original collection.

### Response ownership

The current reply owns its bounded preview and optional anonymous
temporary file. The first 1 KiB of a received frame can appear during
transfer. Progress counters are read during active transfers only.
The shared RAM preview budget is 8 MiB with a 512 KiB per-reply ceiling.
Once an ordinary response crosses the preview limit the worker writes the
prefix once and streams the remainder. Automatic storage stops at
256 MiB per body or 512 MiB per process. Failing storage leaves a
clearly partial preview. The wire is still drained when possible.
The last handle releases storage and quota. Session restoration uses
the existing preview mechanism and never serializes a scratch file path.
Explicit Send and Save stages beside a chosen new destination and
publishes only on successful completion. It does not retain a second
full spool. Explicit exports can contain sensitive data.

Protected requests, local identities, file uploads, runtime credentials,
sensitive headers and recognized login exchanges suppress automatic
disk spooling. Response marker detection is heuristic and limited to
the preview. Arbitrary server output can still contain secrets.
Session omission follows M2c. UI copies or user-initiated exports are
outside automatic redaction. Source templates can contain literal data.

### Views and limits

A viewer reads the same reply through bounded windows. Raw and Hex
use 16 KiB pages. The shared byte grid virtualizes visible rows,
maintains byte selections and supports bounded edit history in request
mode. Response mode has no mutation interface. Text edits use egui
on the active UTF-8 page. A changed large template still requires a
complete snapshot. Temporary drafts use the existing 16 MiB session
manifest limit and collections retain the 32 MiB source limit.

Auto selects structured views only for complete inputs through 256 KiB.
Explicit structured response views require complete data up to 4 MiB.
Workers decode gzip, zlib-wrapped deflate and Brotli with a 4 MiB
output limit. Raw and Hex preserve the encoded entity. Text supports
UTF-8 and UTF-16 BOMs, plus manual byte order. Invalid text remains
accessible as bytes. HTML and SVG are source only.

JSON formatting validates lexical input while retaining duplicate keys,
number spelling, escapes and order. The tree records source spans and
JSON Pointers, expands one level at a time, and virtualizes rows.
The first level runs on a worker. Further explicit expansion uses the
bounded in-memory source. Limits are 4,096 children per level and 8,192
visible nodes. XML rejects DTDs and entity declarations, limits nesting
to 64 and preserves mixed content. CBOR uses minicbor tokens with
offsets and a bounded stack. Definite lengths never control allocation.
Diagnostic input is a subset with explicit encoding. Inspection never
normalizes the bytes. Raster decoding checks dimensions and pixel count
and limits decoder allocations. Inactive tabs release prepared views
when no job is running.

Search scans original bytes in 64 KiB windows with overlap and retains
one match. Case folding is ASCII. Abort signals stop searches, formatting
loops and export between blocks. Some library operations run to completion
on workers after cancellation. Body data, byte interpretation, search and
decoder interfaces require no alternative network stack. Future socket
messages can reuse the byte, text and structured data helpers independently
of the HTTP-specific request framing and reply owner.

## M2d TLS

### Ownership and configuration

`tls::Policy` is a sparse collection or request overlay. A missing field
inherits. Explicit false disables inherited client auth. An empty CA
reference clears inherited custom roots. The portable representation is
`packetkite.version = 1` with `packetkite.tls` on the collection or
request. The document adapter patches just this member together with
other extension edits. It preserves unknown TLS attributes, sibling
properties and unrelated original bytes. Unsupported settings block Send.
No environment or global TLS policy is inferred from sidebar state.

`desktop/tls_ui.rs` generates a random 128-bit file token on native file
selection. The per-user binding filename is a digest of the resolved
collection path, file role and token. It contains only the user's selected
path, relative to the collection directory when possible. Windows uses
the existing PacketKite application settings directory in AppData, macOS
Application Support and Linux XDG config. Local bindings are private
plaintext preferences. User profile permissions and local filesystem
integrity are trusted. A moved collection needs a new binding. Temporary
requests have a separate empty owner namespace. Ordinary JSON cannot
supply an arbitrary path, and the CA, certificate and key roles are
distinct. Per-send confirmation shows the origin and local selections
before loading file contents, consulting the vault or using relaxed
checks. Existing references at the same path can survive file replacement.
Review both the path and the destination, especially for symlinks.

`desktop/vault.rs` uses the resolved origin and a reserved key-password
identifier containing the key token. Ordinary variable references reject
the reserved NUL prefix. The user can remember the answer in RAM,
explicitly request device storage or forget it. Passwords never enter
the resolver's request substitution map. Files are loaded in blocking
workers with a 2 MiB limit each. PKCS#8 password derivation is bounded.
Private file buffers and temporary password strings use zeroize.
The vault retains session answers, and backend and OS copies may remain
in memory. There is no guarantee of locked or fully scrubbed RAM.

### Handshake and reuse

Hyper continues to use the serving tokio-rustls stream. The provider
is rustls 0.23.49 with AWS-LC. The verifier calls rustls/WebPKI path and
name checks individually, with both on by default. It always delegates
TLS handshake signature validation to the provider. No retry relaxes
verification. WebPKI uses the bundled Mozilla trust store, optionally
augmented or replaced in full by selected CA certificates. Revocation
checking is unavailable. The adapter checks client validity, linkage,
issuer signatures and key matching. The server decides client trust.
An explicit rustls resolver distinguishes a configured key from a selected
identity. A successful client handshake alone cannot prove application
authorization.

The original transport used one driver per exchange. A live collection
or temporary tab now owns at most one idle HTTPS HTTP/1.1 driver, returned
only after successful body drain. Use consumes the slot. There is no
automatic retry of a broken connection. The expiry task is canceled with
the slot after reuse or disposal, with a 15 second idle limit. HTTP/2
uses a fresh driver and encrypted identities skip pooling. Resumption is
disabled. No tickets or cross-identity session caches survive. An idle
connection matches only the exact origin, effective policy and SHA-256
fingerprint of the selected file contents. Local files are reread on Send
to detect rotation even with unchanged timestamps. A hit skips parsing
and handshake. There is no watcher or persistent key cache. A concurrent
request can open a fresh connection. Redirects re-enter connection
selection and block origin changes for exceptional TLS contexts.
The independent policy, configuration and observation code can be used
by a future WSS connector.

### Evidence and privacy

A per-send trace retains up to 12 HTTPS attempts including Digest retries.
The verifier captures the peer-provided public chain and check outcomes
even when validation subsequently fails. Negotiated group, protocol,
cipher, ALPN and handshake kind come directly from the active connection.
Signature callbacks record the verified server scheme independently.
The issuer signature and public key come from X.509. Group classification
uses rustls NamedGroup values and keeps unknown groups unknown.
The three provider hybrids are available through the preference selector.
Required hybrid limits the provider to those groups and TLS 1.3 and checks
the negotiated group before handing the stream to HTTP.

The inspector parses full details on demand on workers. Public DER bytes
are shared across inspection and reuse. No inspection request is sent.
An ordinary prior result retains an allowlisted handshake summary. Local
trust exceptions, custom roots, mTLS and other sensitive exchanges omit
the summary. Session files exclude peer DER, remote addresses, private
key material, passwords and tickets. Historical summaries are labeled.

`tls::certificate::Format` distinguishes X.509, experimental MTC marker,
malformed marker and unknown. Draft -09 detection compares both algorithm
identifiers and absent parameters. No MTC proof decoder or trust verifier
is configured. A detected marker never authorizes a connection. A future
backend must supply negotiation, proof validation, authenticated trust
material, policy and endpoint validation before enabling trusted use.

The new direct dependencies are x509-parser with its AWS-LC verifier,
RustCrypto pkcs8 for PBES2, and zeroize. rcgen generates disposable test
identities for automated tests and the opt-in review build only.
See [measurements and specifications](measurements/TLS.md).

## M2c ownership and dispatch

A resolved collection path selects one shared document, pending edits,
credential namespace and process-lifetime cookie jar. A tab's saved link
selects its owner. Temporary tabs supply an empty profile and no jar.
`document/profile.rs` indexes collection and folder auth by source item
ordinals. Variable original indices preserve row metadata. The settings
overlay joins request edits in the existing save snapshot. The editor
pauses settings edits while writing and retires committed row indices
from queued saves. A save compares the disk revision before replacing it.
An external conflict leaves the in-memory snapshot available for Send.

Source patches use Postman variable and auth arrays. Empty auth or null
inherits. Explicit noauth ends lookup. Unsupported active methods fail
closed. The version 1 collection extension names Ask variables in
`packetkite.askOnUse`. Their stored value is empty. The dispatch path
has no write access to this document. The request editor keeps authored
headers and request protocol preferences separate from generated fields.

`access::Operation` snapshots the draft, enabled inputs' variable context
and nearest effective auth on Send. A bounded pass discovers requirements,
checks cycles and computes the destination. A second pass uses answers
as opaque strings on a private copy. Expansion is limited to 16 nested
levels, 4096 substitutions and 1 MiB per pass. Query replacements escape
field delimiters. Future body handling can use the same two passes.
The destination must remain the same scheme, canonical host and port.
Ambiguous host interpretations between URL and HTTP parsers are rejected.

### Credential boundary

The local OS user owns entries under service `PacketKite.Ask.v1`.
The entry name is unpadded URL-safe Base64 of SHA-256 over encoded resolved
path bytes, a zero separator and UTF-8 variable name. This avoids embedding
paths in identifiers. File copies and Save As to different paths use
different keys. File IDs and display names from imports have no authority.
The record stores one answer and HTTP origin together. A changed origin
requires fresh input. Replacement at the same path retains identity, even
after external edits. The trust boundary includes every path at the
approved origin. It cannot detect a change of operator or DNS ownership.
Review edits and use Forget before repurposing files or names.

The shared vault serializes protected resolution and deletion with an
async gate. Concurrent sends recheck the cache after an earlier decision.
An unanswered prompt can delay another protected send. Ordinary sends
and rendering do not wait for this gate. Native calls run on blocking
workers. Dropping the prompt aborts the send. Continue commits explicit
device choices before publishing answers to RAM. A failed batch attempts
to restore earlier entries and reports any rollback failure. Native
operations already underway can finish after network cancellation.
Forget evicts RAM first and suppresses further lookups for the forgotten
key until a new answer or restart. A failed deletion needs attention.

### Wire and session boundaries

`hops.rs` generates a private request per hop. Digest allows one challenge
exchange per destination hop. GET and HEAD redirects are opt-in, limited
to five, and reject HTTPS downgrade. Protected exchanges, manual headers
and destination cookies prevent automatic cross-origin forwarding.
A new destination requires manual review when blocked. Each response
updates the owning jar before the next hop, including individual
Set-Cookie fields on challenges and redirects. A bypass omits the jar in
both directions. The in-memory limit is 512 cookies per collection and
4096 bytes per incoming cookie. The jar uses public suffix checks, path
matching and HTTPS-only Secure cookies. Cookie scope follows host and
domain rules across ports. Closing the last view retains the jar until
process exit.

Session publication derives metadata from the displayed result. Auth,
protected substitutions, cookie exchanges, likely login endpoints and
recognized credential markers suppress persisted headers and preview
content. Restored results carry an omission marker. Live results can still
show sensitive text. The classifier cannot identify arbitrary secrets.
The separate `no-responses` setting excludes responses at save time.
Clear uses the session writer lock and removes the manifest and managed
previews. It keeps active drafts, collection documents and vault entries.
The session remains plaintext. Explicit literal input is portable data.

### Direct dependencies

The locked additions are base64 for Basic and entry names, digest_auth for
challenge calculation, keyring for Windows Credential Manager, macOS
Keychain and Linux Secret Service, cookie_store for cookie matching and
expiry, psl for offline suffix rules and url for origin checks, redirect
joining and API key encoding. See [licenses](THIRD_PARTY_NOTICES.md) and
[validation](measurements/ACCESS.md). No runtime schema checker is linked.

## M2b normal sessions

The launch leader takes one snapshot on an argument-free startup after IPC
registration and before native window creation. Geometry is available for
the first window. Explicit launches keep their routing. Existing Global
and appearance stores remain authoritative for ordering and theme.

The private session directory contains UTF-8 `session.json` version 1
(maximum 16 MiB) and immutable `preview-<20 alphanumerics>` files.
The manifest holds layout, expanded paths, collapsed row indices, current
index and ordered tabs. Each tab is a temporary template, a settings path
or a saved link with a path, label, method, uniqueness flag and SHA-256
of the original JSON item. The digest uses the existing locked rustls
provider aws-lc-rs directly. A durable fingerprint needs a specified
algorithm across releases. This adds no package to the resolved graph.
A unique match at both ends can follow reordering. Even whitespace changes
within the item can require manual selection. Folder expansion is positional.

The initial pass skips malformed entries. Expanded collections and the active
link use Store loading jobs. Closed trees without an active link can remain
unparsed. A document indexes its own entries once. Inactive result references
stay metadata-only. The active tab reads its preview once per selection
through a blocking worker, under the transport's shared 8 MiB reservation.
Switching drops the restored buffer. Live exchanges retain their own previews
within the same budget. The body record carries the filename, received and
stored byte counts, timestamp, status, version, elapsed time, filtered headers
and interruption detail. Display uses the ordinary paged viewer. No restore
path constructs a send plan. A failed body read leaves the request editable.

Explicit tab close retains the save/discard flow. Normal window close resolves
dirty file edits, freezes a snapshot and serializes publication on a worker.
The main snapshot includes earlier auxiliary tabs. Other windows append to
the stored session. Directory windows contribute only unassigned drafts.
The process writer mutex orders closes in either sequence. This is not a
cross-process lock across independent OS login sessions.

New previews are synced and retained before atomic manifest replacement.
On failure the worker rolls back staged files and returns a user decision.
Only after success does it remove unused regular files matching the generated
name format. The cap is 512 MiB of referenced preview data with 512 KiB per
result. Replacement temporarily needs space for both generations. There is
no background autosave, encrypted vault or implicit request log. Unix creates
the session directory with mode 0700 and Windows uses the local profile ACL.
See [privacy and paths](README.md#sessions-and-privacy).

## M2b editor

Both split orientations draw the same tab, draft and transport job. Each has
a divider ratio. Settings reuse the tab strip and are unique by path within
a window. Search filters virtual rows and debounces a cancellable scan over
unopened files, one document at a time. Results contain bounded links.

The adapter retains raw JSON fragments for row metadata. Ordered query
rows preserve disabled entries, duplicate keys and absent versus empty values.
URL edits match exact occurrences before matching changed values by key.
Table edits escape structural delimiters while keeping existing percent
escapes. Structured edits patch known components and leave opaque fields
intact. Raw/component disagreement gates dispatch and URL writes until the
user chooses. A completed save refreshes the draft only if the submitted
revision still matches. Transport assembles a separate wire URL. Unresolved
templates and path variables block sending.

[Windows measurements and validation](measurements/SESSION.md)

## M2a collection editing

The editor passes a revision-relative child address to the Postman adapter.
A structural job holds immutable document handles and snapshots of touched
drafts. It patches dirty scalar ranges first. Rename changes a single name
or inserts a missing field. Array operations splice original JSON substrings
and adjacent delimiters. Transferred subtrees retain their opaque fields,
formatting and unresolved templates. The adapter parses the resulting JSON
and checks request counts before staging. The existing 32 MiB source and
96-level JSON limits apply. Structural preparation uses temporary strings,
range indexes and new revisions on a worker. It does not keep a cloned tree
in each window.

### Transaction boundaries

The shared store admits one structural operation at a time. It reserves
affected canonical paths in sorted order before yielding to a worker,
drains existing scalar writes and defers subsequent save requests.
Unrelated scalar saves and HTTP dispatch continue. Other structural commands
during a transaction are declined with a visible message. A reservation
covers the entire copy operation, though only its destination is written.

The worker compares exact bytes against loaded revisions, stages siblings
with permissions, flushes them and checks the staged bytes. A move installs
the destination first and verifies it before rechecking and replacing the
source. A failed second replacement triggers compensation only while both
revisions are known. The original source must still be intact and the
destination must still match the installed version. Compensation rechecks
both files and verifies restored bytes. Uncertain outcomes leave the
available copies in place and surface Move incomplete with both paths.
A crash can leave duplicates. Ordinary filesystems also leave a narrow race
between a final comparison and rename. No transaction database, permanent
journal or background recovery is introduced.

An operation returns a mapping from old request identities to new positions.
The store remaps current drafts, retaining edits made after the snapshot,
and queues per-window tab updates. Copies receive independent handles.
Deleting a subtree freezes its affected editor inputs during the write.
The tabs and running jobs remain alive until successful publication.
Shared abort handles let the store cancel deleted jobs without waiting for
a minimized window to redraw.
A failed deletion leaves the old tree and jobs in place and has no retry
entry. A failed ordinary single-file structural save can be retried explicitly.
Temporary first save converts the existing tab only after successful creation.

### External changes

The existing notify dependency watches parent directories on a worker,
filters file events and coalesces wakes. Focus changes also schedule checks.
Source protection is independent of notification delivery. Clean reloads
match a unique item ID or a unique folder trail, name, method and URL.
Unmatched or ambiguous tabs are closed to avoid transferring response data
to the wrong request. An invalid replacement leaves the usable revision
in memory. A conflict blocks automatic writes. Overwrite compares the exact
external bytes again. Recreate uses no-clobber publication. Save As creates
a separate collection and leaves the original and its conflict intact.

New Collection and Save As use rfd. The initiating window supplies its
project directory or file context, with Home as fallback. No new runtime
dependencies were added. Development measurements use the review-only
organization example and an independent Python reader for the emitted
subset. See [M2a evidence](measurements/EDITING.md).

## M1b workspace

The desktop event loop owns windows. Each software window has its own egui
context, input, texture atlas and surface. The source font definitions are
cached process-wide. Glow uses deferred native viewports. Each Desktop owns
a directory scan, expansion state and tabs. A tab has a unique widget ID,
selection and scrolling, a non-blocking script warning, response and cancellable
transport job. Only temporary tabs use a private draft.

Each reply reserves preview capacity as chunks arrive. The 8 MiB shared
budget and 512 KiB per-response ceiling keep retained body previews bounded.
Exhaustion preserves the available prefix, flags the limit and continues
draining the exchange. Dropping the reply returns its capacity.

The process store keys collections by canonical absolute path. Global and
Local entries are references. Sidebar expansion opens a document off-thread.
The tree stores a flat index of rows and paints the visible range. Collapsed
subtrees are filtered before clipping. Closing the last tab and collapsing
the last tree releases clean documents once saves drain. Context bindings
allow immediate repaint across windows on changes. Workers receive owned
snapshots or immutable document handles. They never hold the UI store lock.

Dispatch validates a snapshot before starting transport and queuing a
collection-wide save. Each document serializes writes, coalescing pending
explicit snapshots. After success the saved revision advances while newer
edits stay in the shared draft map. A conflict leaves the file untouched.
A close prompt tracks the collection generation and other views, checks
again before acting and waits for pending saves. A native close can be
vetoed. Discard resets only the chosen request to its last saved draft.

Global stores an ordered JSON vector of paths, names and format flags.
Startup checks paths on a worker and merges early opens. A revision counter
and writer lock serialize atomic index replacements. A corrupt index
disables persistence for that run. Settings replacement retries transient
Windows access errors for up to 160 ms on a worker. Source saves have their
own explicit retry path. Local membership never enters the index implicitly.

Serde derives cover launch messages, index and identifying fields.
serde_yaml_ng handles OpenAPI YAML without invoking any tools. Discovery
reads one bounded file at a time per scan and skips unneeded values without
building request drafts. It does read source bytes, up to 32 MiB per file.
Document parsing on expansion retains the existing M1 source and edit model.

### Launch coordination

The console launcher waits on a private readiness pipe from its sibling GUI.
An election file lock protects registration. A lifetime lock identifies the
resident process. Other invocations atomically deposit bounded commands in
a randomized session directory, wait for an individual acknowledgement and
exit. Only the secondary waits by polling. The resident uses notify for OS
filesystem events and a bounded wake channel. Registration and focus occur
on the event loop. Directory scans start asynchronously. No TCP listener or
shell command execution is involved.

Windows relies on the user's private LocalAppData permissions and session ID.
Two small windows-sys calls obtain the current session ID and allow the
resident to request foreground focus. These are the only unsafe exceptions
in the application code. Unix uses a mode 0700 session directory and a key
derived from session and display environment variables. This trusts the
same OS user. Hard links, nonstandard ACLs, network filesystems and unusual
Unix session environments need further validation. Crash remnants use a
different inbox from the next owner.

See [workspace measurements](measurements/WORKSPACE.md) for scope and evidence.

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
egui animation requests use a deadline. The review feature exercises empty editors and populated windows sharing a store.

See [M1a results](measurements/SOFTWARE_RENDERER.md) and the [vendored
rasterizer changes](vendor/egui_software_backend/README.md).

## Historical M0 and M1 baseline

DESIGN.md governs product behavior. One stable Rust package separates a desktop binary from a headless library.

* desktop owns a temporary GET and one open collection. A selected index refers into shared drafts. Eframe/egui 0.38.1 (MIT or Apache-2.0) provides native input, clipboard and scaling. Start with glow, default fonts, X11 and Wayland. Measure driver overhead before committing to a renderer. rfd (MIT) supplies native file selection.
* request validates editable templates and builds an owned, immutable outbound snapshot. Runtime data never enters the document.
* transport uses one two-worker Tokio runtime (1.54.2, MIT). Hyper 1.13.1 (MIT), hyper-util and http-body-util provide HTTP framing, Tokio IO and streamed frames. One active exchange and one bounded preview in this slice. Cancellation drops network work. Completion wakes the event loop.
* reqwest 0.13.5 (MIT or Apache-2.0) TlsInfo lacks the chain and group required by §2.27. Use tokio-rustls 0.26.6 over rustls 0.23.49 (MIT option) with aws-lc-rs for hybrid exchange and webpki-roots for trust. Inspect the serving stream before HTTP, allowing the same connector boundary for future WSS. No diagnostic replay. See M2d above for pooling, signature capture and failed-handshake evidence.
* document indexes JSON token ranges using serde and serde_json. Source bytes and immutable saved revision stay separate from the editable fields. Save snapshots go to blocking workers independently of HTTP. Stage validated patches with tempfile beside the source, compare source bytes again and atomically replace. Serialize writes and keep newer edits dirty. Session storage is separate. No background sync or script runtime.
* Tests use private copies and ephemeral loopback listeners. rcgen generates local TLS identities only in tests and review scenes.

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

## WebSocket review

The document worker projects version 1 connection rows into the shared
tree. It strips those private rows before writing and compares disk
revisions against the original physical bytes. Authentication scopes
use the combined child order. Only an explicit Connect takes an HTTP
upgrade snapshot. It uses the existing vault, collection cookie jar,
HTTP/1.1 driver, origin approval and TLS policy. Upgrade disables pool
reuse and redirects. Hyper transfers the connection to the per-tab
session after a validated 101. AWS-LC supplies random masks and the
RFC 6455 handshake digest. No extra library or script runtime is used.

A single read future survives intervening outbound commands. Each tab
has one retry loop, bounded command capacity and a stop channel. A
dropped sender also signals close. The timeline retains up to 1000
events and 4 MiB of payload per tab with 16 MiB shared payload permits.
Metadata and in-flight frames cost additional memory. Protocol events
and application payloads never enter the HTTP Logbook or saved session.

## OpenAPI adapter

The worker owns the physical contract and an editor projection. A source
patch updates only the versioned x-packetkite root value. The workspace
stores folder order, request differences and custom rows. Binding checks
method, path and operationId together. A lost binding invalidates the
saved view, leaves the contract available and prevents a destructive
resave. Local reference files are input only. Resolution is limited to
24 hops, 64 files and 8 MiB of additional input under the selected folder.
The YAML adapter accepts a conservative block-root subset and validates
the patched document by parsing it again and comparing the unowned data.

## Update checks

The shared Store owns a single coordinator. Its first rendered toolbar
starts a check only in builds with a release key. Manual and automatic
checks share a cancellable job. The client has a fixed origin, independent
Mozilla trust roots, no client identity, a five-second timeout and a
64 KiB metadata limit. The envelope contains the exact signed payload.
AWS-LC verifies Ed25519 before parsing release data. Signed HTTPS URLs
are available to copy only on explicit action. No installer is fetched.
See packaging/README.md for the deployment contract and rotation process.

## Collection projections and bounded views

A WebSocket connection can store a layout inline or reference a name in
the collection's `packetkite.layouts` map. The mixed adapter expands
references under a 32 MiB expansion budget. On save it collects definitions
before writing connection references. Copying a subtree carries definitions
with it. Conflicting definitions stop staging. The UI detaches a private
copy before mutation. The timeline paints at most 32 events with reusable
widget slots. Each row owns its byte page. Navigation anchors use monotonic
event IDs and do not keep evicted messages alive.

OpenAPI alternatives are transient template metadata. Operations use
precedence by operation, path and root. Encoding occurs before joining
parameter components. Variable expansion escapes URL and cookie parameter
data at dispatch. The extension stores changes against each template.
Unbound overrides are kept inside a blocked placeholder during projection.
Reassignment materializes the destination template on the structure worker
and clears prior response identity. Export reconstructs server variables,
selected requests and response examples without changing the source.

The response worker retains bounded context around the visible 16 KiB
window for highlighting. Byte offsets for selection and copying stay
relative to the original source. UTF-16 context uses complete code units.

## Live HTTP response views

Each tab keeps its request section with its editor controls so replacing
the surrounding panel during resize does not reset the selection. The
layout preference is independent of the current available width.

The transport snapshots the elapsed interval to the final headers. The
existing total includes receipt and processing of the response. The
Timing view computes the difference without inferring DNS or TCP phases.
Before header redaction, the worker extracts at most 64 Set-Cookie names
and Secure and HttpOnly flags, ignoring headers over 4 KiB and limiting
names to 128 characters. This summary excludes values. It belongs to the
live Reply, separate from the cookie jar. Previous, HAR and session
serialization do not receive those fields. Switching response views
reads the existing reply without scheduling another send.

## Beta.3 request and persistence boundaries

- Preparation requires HTTPS for explicit TLS versions or a non-automatic
  exchange preference. The transport repeats this check before connecting.
  Trust overrides and identities retain their separate origin checks.
- Only active request bodies enter the transport plan. The document index
  reads the disabled flag without decoding the lazy payload. Redirect hints
  and handshake validation use the same active-body rule.
- Failed WebSocket upgrades report the HTTP status only. Engine.IO CLOSE
  ends a Socket.IO session without invoking connection-loss recovery.
- Failed logbook appends truncate partial writes while holding the storage
  lock. Only bytes still present after rollback remain charged.
- The YAML writer recognizes its own complete inline JSON value before
  rejecting ambiguous comments. Shared layout insertion replaces only
  the indexed root object. Legacy socket positions follow all HTTP rows.
