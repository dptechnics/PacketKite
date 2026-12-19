# PacketKite · Desktop API client design

**packetkite.dev · A fast, lightweight HTTP & API client**  
**Specification 1.0 · 18 December 2026 · Product and engineering specification**

**Status** · All 36 product decisions recorded. This is the implementation baseline, not a report of shipped features. Proposed technical choices and numeric targets are starting points to verify. Section 8 contains the first Codex task.

| Find a decision | Sections |
| --- | --- |
| Workspace, windows, sharing and saving | §2.1–2.9 |
| Names, ordering, moves, deletion and external changes | §2.10–2.17 |
| Session, logbook, layout, variables and authentication | §2.18–2.26 |
| TLS, binary formats and response inspection | §2.27–2.30 |
| WebSockets, Socket.IO and custom binary protocols | §2.31–2.33 |
| OpenAPI, license, distribution and updates | §2.34–2.36 |
| File adapters, transport, Rust design and performance | §§3–6 |
| Milestones, Codex handoff and technical references | §§7–9 |

## 1. Product promise

**Confirmed design priorities.** Keep PacketKite simple, fast and economical with RAM. Prefer one shared implementation for equivalent actions. Measure improvements against §6 before adding background workers, caches or persistent state.

A developer should be able to open a colleague’s Postman collection from a Git checkout, find a request, edit a header, send it to localhost and commit a diff containing only that edit. The same application should let them explore an OpenAPI document and keep a WebSocket connected while testing HTTP calls. Everything is available through the GUI.

**First launch** without a file or directory argument opens one empty temporary GET tab with the URL focused. No account, project setup, server process or runtime download is required. The window is usable before the background release check in §2.36. The app works with the internet disconnected, including against loopback and LAN services.

**Native application.** Ship a compiled Rust desktop executable with its own window, system file pickers, clipboard, keyboard conventions and HiDPI support. Custom drawn controls are acceptable within the editor. All file selection and Save As dialogs must use the native system picker. Do not embed or require a browser engine, WebView, local web server or JavaScript runtime. Target Windows x64, Linux x64 and ARM64 (Wayland and X11) and macOS on Apple silicon and Intel. License PacketKite under GPLv3 as described in §2.35.

**Scope.** The product requirements are local operation, low memory use, Rust, the three desktop platforms, grouped HTTP(S) requests, Postman and OpenAPI files, and WebSockets. The toolkit, budgets and sequence of engineering milestones are proposals. Platform and protocol support are specified in §2. Record changes to these assumptions in the repository.

## 2. Product decisions

### 2.1 Collection sidebar · Confirmed decision 01

PacketKite has one persistent **Global** list and an optional temporary **Local Directory** tab. Both appear in the left sidebar, above the tree of collections, folders and requests. Switching tabs changes which files the sidebar lists. Users can have multiple collections open at once without creating, naming or switching between managed workspaces.

| Action | Expected result |
| --- | --- |
| Open PacketKite normally | Show Global. Its entries can point to files anywhere on disk. Remember the list between launches. |
| Name a collection | Each Postman collection lives in one JSON file. OpenAPI collections may also use YAML under §2.34. Both `vcu.json` and `vcu.postman_collection.json` work. Never require or append the extra `.postman_collection` segment. |
| Run `kite .` | Resolve the directory relative to the invoking shell. Scan JSON and YML files in that directory. Show recognized collections and API definitions in Local Directory. Keep Global available alongside it. |
| Choose Add to Global on a local collection | Keep a persistent reference to the existing file at its current path. The file remains visible in Local Directory. |
| End the temporary session | Drop temporary membership. Only explicitly added files survive in Global. Leave the source files untouched. |
| A Global file is missing | Keep the entry in place, grey it out and show an exclamation mark. Retain the saved path so the user can identify the missing file. |

**Proposed implementation.** Keep a compact local index of paths and last known display names. Global and Local Directory share the document across all windows as specified in §2.3. Show each file once per list. Allow different files with the same name and show the full path on hover. Removing a reference should leave the file on disk. Offer Locate, Retry and Remove for a missing entry.

**Proposed scan policy.** Inspect the top directory only. Include `.yaml` alongside `.yml` and `.json`, ignoring case. Identify supported formats by their contents and skip unrelated files such as `package.json`. Discover files in the background. Populate sidebar entries without opening request tabs or eagerly decoding every body. Scanning must never modify the directory, run scripts or issue requests.

**Acceptance scenario.** Start with a Global collection on another drive. Run `kite .` in a directory containing `vcu.json`, `devices.yml` and an unrelated JSON config. The two API documents appear in Local Directory. Add `vcu.json` to Global twice. Verify one Global entry, one file on disk and the same edits from both views. Restart normally. The temporary list is gone. Move `vcu.json` away and reopen PacketKite. Its Global entry stays visible, greyed out with an exclamation mark.

### 2.2 Native windows and the kite command · Confirmed decision 02

One long-running Rust process owns all PacketKite windows in the user's desktop session. Every window shows the same Global collection list. Each window has its own request tabs, responses, active connections and at most one temporary Local Directory. Opening another directory leaves the original window and its work intact.

| Command | Required behavior |
| --- | --- |
| `kite` | Open PacketKite. No directory scan is implied. |
| `kite .` | Open the invoking shell's current directory. |
| `kite ./api` | Resolve the directory relative to the invoking shell and open it. |
| `kite collection.json` | Open the specified collection directly without scanning its siblings. |
| `kite --new-window` | Always create a fresh native window in the same application process. It starts with Global and no local directory. |

For a directory command, create a window when the directory is new. If that directory already has a window, restore it if minimized and bring it to the foreground. Preserve its selected request, scroll position, unsaved edits and connections. Match directories by their resolved identity, so equivalent paths such as `.` and the absolute path select the same window. Two directories with the same basename remain distinct.

**Proposed launch mechanics.** A short-lived invocation forwards the command and resolved target to the running GUI through a per-user local IPC endpoint, then exits after acknowledgement. Coordinate simultaneous first launches so only one GUI instance starts. Handle directory lookup and window registration as one operation before starting the background scan. Ignore stale registrations after a window closes. Report invalid paths to the shell without disrupting existing windows.

**Acceptance scenario.** Run `kite .` from BlueCherry. Edit a request without saving and connect a WebSocket. Run `kite .` from Walter. Verify two windows and one resident GUI process. Add a Walter collection to Global and verify it appears in both windows. Run `kite` with the absolute BlueCherry path. The original window returns to the foreground with its edit and connection intact. Run `kite --new-window` and verify a third window in that same process. Separately test a direct file argument and a directory name containing spaces.

### 2.3 Shared editing across windows · Confirmed decision 03

PacketKite holds one editable document per open collection file across the entire process. Every view of a given request uses the same unsaved draft, whether opened from Global or Local Directory. Changes appear in all views immediately, before saving or switching focus. A second window cannot create a competing revision of the same request. No merge dialog is needed between PacketKite windows.

| State | Scope |
| --- | --- |
| Request template, including URL, header rows, body, auth configuration and unsaved changes | Shared across all views of that request. A newly opened view immediately sees pending edits. |
| Collection variables and authentication settings | Shared across views of the same collection. Resolving a request never writes expanded values back into its template. |
| Focus, cursor, selection, scroll position and latest response | Local to each view. Editing elsewhere must leave the displayed response intact. |
| In-flight requests and open sockets | Owned by their initiating tabs. Editing a template does not resend a request or reconnect a socket. |

**Implementation proposal.** Maintain a process-wide registry keyed by resolved file identity. Use stable document and request handles for UI bindings. Apply edits once to the shared model and notify dependent views. Share dirty indicators and undo history. Closing a view must never silently discard shared edits. See §2.6. Serialize saves per document. Mark only the revisions actually written as saved, so edits made while a write is in progress remain pending.

**External changes.** A Git checkout or another editor can still replace the file on disk. Apply §2.17 and keep the revision check in §3.1. Never silently overwrite external changes or discard pending edits.

**Acceptance scenario.** Open the same collection from Global in window A and from Local Directory in window B. Set the collection variable `base_url` to a loopback server and use it in the request URL. Send a request from A and hold its response. Edit the body in B without saving. A must immediately show the new body while the pending call still carries the old one. Send from B and check the server receives the new body. Release A's response and confirm each view displays its own result. Verify both views reflect the revision automatically saved by Send without a conflict prompt. Repeat with an external edit before saving and verify the external change is protected.

### 2.4 Collection saves and automatic saving on Send · Confirmed decision 04

The collection file is the unit of persistence. Save (Ctrl+S or Cmd+S) writes all pending changes in the active collection, including requests edited in another window and structural changes such as moving folders. Other collections are untouched. Preserve unchanged parts of the source file under §3.1.

Every explicit Send for a request in a file-backed collection invokes the same collection save as manual Save. This applies to the button and keyboard shortcut. A clean collection needs no disk write. Save only the unresolved templates and collection definitions. Expanded request values, runtime credentials, responses and socket traffic stay outside this write. Sending one request never sends other requests in the collection.

There is no periodic autosave, draft journal or crash recovery service. Changes after the last successful disk write can be lost on a crash, even if a request succeeded. Atomic file replacement still protects the previous on-disk revision during a write.

**Dispatch.** Capture the active request and collection revision at Send. Dispatch the request independently of the collection write, as specified in §2.5. Reuse unchanged source slices and perform disk I/O off the UI thread. Keep later edits dirty. A network failure leaves the successful save intact. For a temporary request with no file, send without creating a file or opening a Save As dialog. For an OpenAPI operation, apply §2.34.

**Acceptance scenario.** Modify three requests in one collection across two windows. Leave a second collection modified. Send one request from the first collection to a loopback endpoint. Confirm all three edits persist, only the selected request is sent, and the second file is untouched. Repeat Send without edits and verify the collection has no write or timestamp change. Edit a request header and use manual Save to verify the same persistence rules. Close and reopen the saved file to verify the resulting structure.

### 2.5 Send proceeds when saving fails · Confirmed decision 05

Dispatch a valid request from the current in-memory template immediately. A slow disk, disconnected drive, permission error or external edit must never delay or cancel dispatch. Keep all unsaved edits in the shared document. Never silently fall back to the last saved request. An automatic save must not open a blocking dialog. A validation failure or cancelled credential prompt occurs before dispatch and is distinct from a save failure.

**Visible failure.** Show a persistent warning icon and the text **Not saved** next to the collection in Global and Local Directory, wherever listed. Repeat the status in the active request header so it remains visible with the sidebar collapsed. All windows viewing this collection show the same state. Keep the HTTP response status and the save status independent. A successful response, tab switch or dismissed notification must not clear the warning. Show the cause and affected path on demand. A color change or a temporary toast alone is insufficient.

**Proposed actions.** Offer Retry Save and Save As. Retry Save writes the collection only. It must never replay the HTTP request. The next explicit Send makes a fresh save attempt using the usual revision check. Preserve any externally changed file until the user resolves the conflict. Clear the failure after a successful write, retaining a modified indicator if newer edits are pending. Avoid background retry loops.

**Acceptance scenario.** Open one collection in two windows, edit a POST body and deliberately hold the save operation pending in a test. Verify the loopback server receives the edited body before releasing the write. Return HTTP 200 and fail the write. Verify both windows show Not saved, including with the sidebar hidden, and the original file is intact. Restore write access and retry saving. Confirm the warning clears, the file contains the edit and the server received exactly one POST.

### 2.6 Closing a modified request tab · Confirmed decision 06

For direct tab closes, prompt before closing any request tab with unsaved edits, whether the user clicks the close button, presses Ctrl+W or Cmd+W, or uses a menu. This applies even when the collection remains in the sidebar or the same request is visible in another window. Check the request's own changes against the last successful save. If only a different request is modified, close the clean tab without a save prompt.

**Close behavior.** Use §2.7 for existing collection requests and §2.8 for temporary requests. **Cancel** or Escape leaves the tab and all edits intact. If saving fails, keep the tab open and show the persistent warning from §2.5. Saving on close never sends a request.

**Acceptance scenario.** Modify two requests in one collection. Open the first in another window. Close the first tab and verify that the prompt appears despite the second view. Cancel and verify neither request changed. Close again and choose Save Collection. Verify that both requests were saved, the initiating tab closed and the other view stayed open. Closing a clean tab while another request has unsaved edits must not trigger the prompt.

### 2.7 Save the collection or discard one request · Confirmed decision 07

Name the request in the dialog title and the collection file in the explanation. Use explicit action labels even when only one request has changed. For example, with three modified requests and a second view of the current request, show the following dialog.

> **Close “Get devices” with unsaved changes?**
>
> **Save Collection** saves all changes in **BlueCherry.json**, including edits to 2 other requests.
>
> **Discard Request Changes** restores only “Get devices” to its last saved version. Your other edits stay unsaved.
>
> “Get devices” is open in another window. Discarding also restores the saved version there.
>
> **Save Collection** · **Discard Request Changes** · **Cancel**

- Count other modified requests once per request, across all windows. Use singular or plural as appropriate. Omit the count when zero. Save always includes any pending folder or collection changes. Show the cross-window sentence only when applicable. Distinguish duplicate request names with the folder path.
- **Save Collection** writes the complete set of pending edits in the named collection using §2.4. Close only the initiating tab after a successful save. If the request has newer pending edits, keep the tab open.
- **Discard Request Changes** restores only the targeted request from the last successfully saved collection revision. Apply the result to all views of that request. Close only the initiating tab. Do not write to disk or revert unrelated requests, folder changes or collection settings. Keep the collection marked modified if any unsaved change remains. Never fall back to discarding the whole collection.
- **Cancel** or Escape leaves all tabs and edits intact. Do not offer a generic “Don't Save” button. If a pending save or another window changes the affected revision while the prompt is visible, re-evaluate the prompt before applying a destructive action.

**Acceptance scenario.** Rename a folder, wait for the automatic save, then modify three existing requests. Open one of those requests in a second window. Close it in the first window and check that the dialog counts two other requests and mentions the second window. Discard. Verify the second view shows the saved request, the two other edits remain pending, and the file still matches the revision saved after the folder rename. Save the collection and verify that the discarded value does not reappear. Repeat with one other changed request and with none to check the wording.

### 2.8 Creating requests · Confirmed decision 08

The command used to create a request determines whether it belongs to a collection. The current sidebar selection alone never assigns a destination.

| Entry point | Result |
| --- | --- |
| First launch without arguments, Ctrl+N on Windows/Linux, Cmd+N on macOS, or the + beside the request tabs | Open an untitled temporary GET request with the URL field focused. |
| Collection context menu → New Request | Insert a request at the root of that collection. |
| Folder context menu → New Request | Insert a request in that folder. |

**Temporary requests.** Send as many times as needed without a save dialog, collection file or sidebar entry. Sending never saves edits in another collection. Close an untouched tab silently. Closing an edited temporary tab offers **Save Request**, **Discard Request** and **Cancel**, even after a successful Send. Discard removes only the temporary draft. Cancel leaves it open. Quitting with the temporary tab still open preserves it for the next session under §2.18.

**First explicit save.** Ctrl+S or Cmd+S on a temporary request lets the user choose a request name, destination collection and optional folder inside the collection. Save Request on close uses the same flow. Creating a collection always uses the native file dialog in §2.9. Cancel leaves the temporary request intact. On success, the request belongs to that collection and follows §§2.3–2.7. A first save must not resend the request.

**Collection and folder commands.** Show the new item immediately in the sidebar under its chosen parent, with **New Request** selected for inline renaming. It belongs to the collection from creation. Committing creation triggers the immediate collection save in §2.14. Subsequent request content edits follow §2.4.

**Acceptance scenario.** Select a folder in a modified collection, press the tab-strip + and send a temporary GET twice to a loopback endpoint. Verify no file changed and no collection item appeared. Cancel the first save dialog and check the URL remains intact. Save into another collection's nested folder, then modify and send again. Verify the destination now has one updated request, the original collection remains untouched and the server received exactly three calls. Separately test both context menus, the blank-tab close and the edited temporary tab close prompt.

### 2.9 New collection location and native Save As · Confirmed decision 09

Collections live alongside the projects they describe. Ask the user where to save each new collection. Never automatically create a PacketKite directory in Home, Documents or the project. Suggesting a starting directory must have no filesystem side effects. The user can choose any destination.

Use the operating system's native Save As dialog for New Collection, Save As and creation from a temporary request. Delegate folder navigation, filename entry and overwrite confirmation to the system. On Linux use the desktop's native file chooser or its portal. Do not implement a file browser in the Rust UI. Choosing a request name or a folder inside an existing collection is distinct from choosing a filesystem path.

| Context of the initiating window | Suggested starting directory |
| --- | --- |
| Opened via `kite .` | The directory from which the user invoked the command. |
| Opened via `kite ./api` or an absolute directory path | The resolved target directory. |
| No useful project or file context, or the suggested directory is unavailable | The user's existing home directory. |

**Proposed file context.** If the window has no local directory but was opened with a collection file, suggest its parent directory. For Save As on an existing collection, suggest the source file's parent. Keep suggestions local to the initiating window so opening one project cannot change the path suggested for another.

**First save.** When no collections exist, offer New Collection directly in the request save flow. Keep the temporary request intact if the user cancels or the write fails. Add the collection to the sidebar only after successful creation. A later manual or automatic save uses that same file without prompting for a path again. Sending an unassigned temporary request never opens a file chooser.

**Acceptance scenario.** Open two project directories in separate windows and start New Collection in each. Check the native dialog suggests the correct directory in each window. Cancel and verify no file, default folder or sidebar entry appeared. In a fresh window without project context, verify Home is suggested. Save a temporary request as part of a new collection in a different project directory and confirm only the chosen JSON file is created there. Verify the native dialog on Windows, macOS and Linux.

### 2.10 Collection names and filenames · Confirmed decision 10

**New collections.** Open the native Save As dialog immediately. Derive the initial Postman `info.name` from the chosen filename by removing the final extension. Preserve case, spaces and internal dots. For example, `bluecherry.json` becomes `bluecherry` and `walter.v2.json` becomes `walter.v2`. After successful creation, select the name in the sidebar for optional inline renaming. Escape keeps the initial name. No separate naming dialog is required.

**Existing Postman collections.** Display the stored `info.name` in the sidebar. If the name is missing, display the filename without its final extension. This fallback is for display only. Opening a file must never insert or repair a missing name on disk. Show the full file path on hover.

**Renaming.** After creation, the stored name and path are independent. A Postman rename changes only `info.name`. OpenAPI uses the display name in `x-packetkite`, falling back to `info.title` and then the filename. Never rename an API contract title through the sidebar. Committing the rename immediately saves the entire collection under §2.14. Every open view reflects the edit. The file stays at the same path. Reopening a file that has been renamed outside PacketKite still uses its stored name. Never use a display name as a document identifier.

**Acceptance scenario.** Create `bluecherry.json` and confirm that the selected sidebar name is `bluecherry`. Rename it to “BlueCherry REST API” and wait for the automatic save. Verify the only content change is the value of `info.name`, the file path is unchanged, and the tooltip shows that path. Close the file, rename it externally to `api.json` and open it directly. Verify the sidebar still shows “BlueCherry REST API”. Open a recognizable collection with no name and verify the fallback without a write.

### 2.11 Duplicate collection names · Confirmed decision 11

Different collection files may share a display name. When a name is ambiguous in a sidebar list, show a muted inline hint beside each affected name. Use the shortest distinguishing directory suffix. Start with the immediate parent and include additional ancestors only as needed. Keep the full file path available on hover for every collection. Remove the hints automatically when a rename or removal makes a name unique again.

Hints belong to the UI only. Never change the collection name or file contents to disambiguate entries. Each distinct file remains independently editable.

**Proposed edge cases.** When two files in the same directory have the same display name, use their filenames as hints. Include parent directories as needed if those filenames also occur elsewhere. Compute hints per sidebar tab before applying search filters, so typing does not change the labels. Recompute affected groups only when membership, a path or a display name changes.

**Acceptance scenario.** Open `BlueCherry/api.json` and `Walter/api.json`, both named “REST API”. Verify the hints “BlueCherry” and “Walter” appear. A unique collection has no hint. Repeat with `BlueCherry/docs/api.json` and `Walter/docs/api.json` to verify that the common parent “docs” alone is insufficient. Remove one of the two entries and verify the remaining hint disappears without writing to disk.

### 2.12 Manual sidebar ordering · Confirmed decision 12

Users control the order of collections, folders and requests by dragging rows in the left sidebar. Never sort automatically or offer pinning. Opening, sending, saving, renaming or filtering must preserve the order. Neither request tabs nor the Global and Local Directory tabs support drag reordering.

| Drag target | Effect | Persistence |
| --- | --- | --- |
| Collection in Global | Move the reference before or after another collection. Reflect the order in all windows. | Store the ordered list of paths in local preferences. Never edit or move collection files. |
| Collection in Local Directory | Rearrange the temporary sidebar list independently of Global. | Proposed for the lifetime of that directory window only. |
| Request or folder within its collection | Reorder siblings, move between folders or move to the collection root. Preserve the relative order of unaffected entries. | Edit the ordered item arrays in the shared collection. Immediately save the collection on a successful drop under §2.14. |

**Proposed interaction.** Append newly added collections to the end of the relevant list. Initial directory discovery uses discovery order. On refresh keep existing positions and append newly discovered items. Use an insertion line for before or after, and highlight a folder when dropping inside it. Permit requests and folders to be interleaved. Reject moves into the dragged folder or its descendants. Escape cancels a drag without changes.

**Acceptance scenario.** Drag Walter above BlueCherry in Global, rename Walter in the sidebar and verify it stays first. Restart and verify the chosen Global order survives. Check that the reorder alone changed no collection file. Inside one editable collection, drag a request above a folder and move another request into that folder. Reopen after the automatic writes without using manual Save. Verify the exact tree order and unchanged request contents. Confirm a tab drag never changes the tab strip.

### 2.13 Moving and copying requests and folders · Confirmed decision 13

A normal drag moves the item, including between collections. Holding Ctrl at drop copies it instead. A folder travels with its entire subtree, preserving nested folders, requests, sibling order and item metadata. The drop position determines the new parent and insertion point. Copy leaves the source untouched. Never silently turn a failed move into a copy.

| Gesture | Within one collection | Between two editable collections |
| --- | --- | --- |
| Drag | Move the item under §2.12. | Move the item and coordinate both file updates. Roll back the move if either operation fails. |
| Ctrl + drag | Insert an independent duplicate. | Insert an independent copy. Only the destination changes. |

**Proposed interaction.** Show Move or Copy beside the pointer and update it when Ctrl changes. Reject invalid destinations before modifying either tree. A second view of the same file counts as the same collection. Use fresh internal handles for copies. Preserve the item's own data and unresolved variable references. Do not copy runtime values, live connections or responses.

**Proposed write sequence for a move between files.** Use the existing save path with a short-lived operation covering both documents. Start the paired write on drop under §2.14.

1. Serialize writes to both documents in stable file order, including automatic saves. Retain the pre-move revisions and pending edits. Check both source files against their expected on-disk revisions. Abort on a mismatch.
2. Stage and validate both resulting files in their respective directories. Keep the original destination bytes available for rollback. If preparation fails, remove the staged changes and leave both files and drafts as they were.
3. Replace the destination first. Verify the destination now contains the transferred item before removing it from the source. If destination replacement fails, leave the source untouched. Recheck the source revision before replacing it.
4. If the source update fails before replacement, restore the previous destination byte-for-byte, provided it still matches the revision written by this operation. Restore the original tree positions and pending edits in every window. Never discard unrelated changes or overwrite an external edit. If the outcome of a write is uncertain, verify both files before compensating. Never remove the only confirmed copy.
5. On success, update both saved revisions and notify all views. Avoid a full in-memory clone of either collection. Keep later edits pending and respect §2.5 for concurrent requests.

**Failure boundary.** Two independent replacements can be interrupted between writes. If restoration fails or cannot be verified, preserve the available copies and show a persistent “Move incomplete” message with both paths and their known states. Never report a successful rollback until verified. A crash or detached drive may leave a duplicate. This design adds no background recovery service.

**Acceptance scenario.** Move a folder containing a nested folder and two requests between different collections. Verify the subtree appears once at the target position and is removed from the source. Repeat with Ctrl and verify that the source is byte-identical. Inject failures during staging, destination replacement and source replacement. After successful rollback, compare both files with their pre-move bytes and verify the original unsaved edits and tree positions remain. Force a rollback failure and verify the warning and preservation of the source. Repeat with a single request.

### 2.14 Immediate persistence of structural changes · Confirmed decision 14

Every completed structural change immediately triggers a save of each affected collection. Include all pending edits in those collections across all windows, even edits to unrelated requests. Preserve unchanged source bytes under §3.1. A structural save never sends a request.

| Completed action | Scope of immediate save |
| --- | --- |
| Rename a collection, folder or request | Entire containing collection |
| Create, duplicate or delete a folder or request | Entire containing collection |
| Reorder or move items within a collection | Entire containing collection |
| Move a request or folder between collections | Both entire collections, with paired rollback under §2.13 |
| Copy a request or folder to another collection | Entire destination only. Leave source edits pending. |
| Reorder top-level collections in the sidebar | No collection write. Follow §2.12. |

Editing a URL, header, body or auth setting alone does not trigger a write. These edits are included in the next manual Save, Send or structural save for that collection. Only a completed action counts. Typing a name, hovering over a drop target, cancelling a drag or committing an unchanged name must not trigger a save.

**Proposed implementation.** Treat creation and the initial inline name as one action. Queue the save on completion and keep file I/O off the UI thread. Serialize writes per document and preserve edits made after the saved revision. If a single-file save fails, retain pending changes with the visible Not saved warning and retry action in §2.5. For a failed cross-file move, follow the rollback rules in §2.13. For a failed deletion, roll back the deletion under §2.16 and never queue it for automatic retry.

**Acceptance scenario.** Modify a request body in one window and rename a different folder in the same collection in another window. Verify both edits reach disk without Save or Send and no network call occurs. Repeat with a cancelled rename and confirm the body remains pending. With unsaved edits in both source and destination, verify that a cross-file copy saves only the destination while a move saves both. Inject a failed second write and verify both original files and unrelated drafts survive rollback.

### 2.15 Confirm deletion and removal · Confirmed decision 15

Ask for confirmation as soon as the user invokes Delete or Remove, including via a keyboard shortcut. Wait for explicit confirmation before modifying the shared document, sidebar membership or file. Cancel, Escape or closing the dialog leaves everything unchanged.

| Action | Suggested confirmation text | Effect after confirmation |
| --- | --- | --- |
| Delete Request | Delete “Get devices” from “BlueCherry API”? | Delete the named request and immediately save the collection under §2.14. |
| Delete Folder | Delete “Authentication” and its contents from “BlueCherry API”? This includes 3 subfolders and 17 requests. | Delete the entire subtree and immediately save the collection. |
| Remove from Global | Remove “BlueCherry API” from Global? The collection file will remain on disk. | Remove only the shared Global reference. Keep the file and any Local Directory entry intact. |

**Dialog details.** Focus Cancel by default. Label the action Delete Request, Delete Folder or Remove from Global. Count all descendants of the selected folder, including those hidden by search or collapsed branches. Use the distinguishing path hint when names collide. Mention other pending edits that will be saved by the deletion. If the affected items change while confirmation is open, refresh the description and require fresh confirmation. PacketKite offers no command to delete a collection file from disk.

**Acceptance scenario.** Cancel each operation and verify that the sidebar, draft and disk contents are unchanged. Confirm deletion of a filtered folder and verify that the displayed counts match the removed subtree, including hidden descendants. Confirm removal of a collection visible in both tabs. Verify it disappears from Global in every window, remains available in Local Directory and retains identical file contents. Repeat removal with a missing Global entry.

### 2.16 Deleting items open in other tabs and windows · Confirmed decision 16

Use one confirmation dialog for the entire deletion, including all affected tabs across all windows. Extend the dialog in §2.15 with the impact on open requests, unsaved edits and active connections. Never follow it with separate close prompts for individual tabs. Count a shared request once when reporting lost edits, even if it appears in multiple windows. Count every tab that will close.

> **Delete “Authentication” from “BlueCherry API”?**
>
> This folder contains 2 subfolders and 12 requests.
>
> 4 tabs will close across 2 windows. Unsaved changes to 1 request will be lost.
>
> 1 running request will be cancelled and 1 WebSocket will disconnect.
>
> Other pending changes in this collection will be saved.
>
> **Cancel** · **Delete Folder**

Omit irrelevant lines and use singular or plural as appropriate. If the affected set changes before confirmation, update the same dialog before accepting the action.

1. **Cancel** leaves the collection, tabs, pending edits and connections untouched.
2. **Confirm** stages the deletion and immediately saves the entire collection, including unrelated pending edits. Keep the affected tabs, drafts and connections intact until the write succeeds.
3. **On success**, close all views of the deleted items, cancel their outstanding HTTP jobs and disconnect their WebSockets. Ignore late responses for closed tabs. Other tabs and connections remain active. Cancelling a local job cannot undo a request already processed by a server.
4. **On failure**, restore the items in their original positions with all pre-existing edits. Preserve the tabs and leave their jobs and sockets alone. Show the save error and make clear that the deletion was rolled back. A later automatic save must never silently repeat the deletion.

**Remove from Global** only removes the reference after its own confirmation. Existing tabs, unsaved edits, running requests and connections stay available until explicitly closed. The underlying file remains untouched.

**Acceptance scenario.** Open a request in two windows, edit it and start a delayed HTTP call and a WebSocket under the same folder. Verify the dialog counts the shared edit once and includes both views. Force a write failure after confirmation. Verify the subtree, edits, tabs and connections survive, and a later save retains the subtree. Repeat with a successful write and verify exactly one confirmation, no premature tab closes and no unrelated cancellations. Separately verify Remove from Global leaves all tabs open.

### 2.17 External changes to open collection files · Confirmed decision 17

Use one shared file state across all windows. Never merge external edits automatically. A file change cannot trigger a request, reconnect a socket or alter a request that has already been dispatched.

| Detected state | Behavior |
| --- | --- |
| Valid changed file, no unsaved local edits | Automatically reload the collection in every view. Preserve tabs and their responses wherever the same request can be identified. |
| Changed file with unsaved local edits | Keep the local draft intact. Display a persistent “File changed on disk” warning in all views, with the three actions below. Block automatic writes to the original until resolved. |
| File removed while open | Grey out its entry and show an exclamation mark. Retain the loaded collection and pending edits in memory. Offer **Save As** and **Recreate Original File**. Never recreate the path automatically. |

**Conflict actions.** Explain which version each action retains. Dismissing the details leaves the warning and protection in place.

- **Reload from Disk** replaces the shared draft with the validated disk version. Warn that this discards unsaved edits across all windows.
- **Overwrite File** explicitly replaces the external version with the entire in-memory collection. Recheck the version before replacement. If it changed again, leave the newer file untouched and refresh the warning.
- **Save As** uses the native file chooser to write a separate copy of the local version. Leave the external version untouched.

**Sending remains available.** Send uses the current in-memory request. If the file changed or disappeared before the automatic save, skip the write and surface the warning without delaying transmission. Manual Save, Retry Save, structural edits and transfers must respect the same protection. A user must explicitly choose Overwrite File or Recreate Original File before replacing an external revision or recreating a missing path.

**Proposed implementation.** Check open files on filesystem change notifications and when the window regains focus. Keep the pre-write revision check independent of notification delivery. Ignore notifications for PacketKite's own successful write by comparing revisions. Validate an incoming document off the UI thread and recheck for newer local edits before swapping it in. If the on-disk file is incomplete, invalid or temporarily unreadable, keep the last usable document, show the error and offer Retry. Never associate an old response with a different request based only on row position or a duplicate name. If a missing file reappears, check its revision before permitting a write.

**Acceptance scenario.** Replace an open file externally and verify an unmodified collection reloads with the same request tab and response. Edit the request locally, replace the file again, and press Send before a file notification arrives. Verify the loopback server receives the local draft exactly once and the external bytes remain intact. Test each conflict action independently, including a second external change during overwrite. Delete a loaded file and verify Send still works without recreating it. Test explicit recreation and Save As separately.

### 2.18 Session restoration · Confirmed decision 18

After a normal shutdown, launching PacketKite without arguments restores the previous main session. A first launch or an empty session opens an empty temporary GET tab. A directory invocation opens the requested directory in its own fresh window, or focuses its existing window under §2.2. Do not reopen temporary directory workspaces on ordinary startup. A temporary request held only in a directory window must not be silently lost. Restore it as an unassigned tab in the main session on application quit, or prompt on explicit tab close.

| State | Behavior after normal shutdown |
| --- | --- |
| Global sidebar | Restore collection references in manual order, expanded collections and folders. |
| Editor | Restore saved request tabs, temporary request tabs, tab order and the active tab. Temporary requests retain their editable contents and remain unassigned to a collection. |
| HTTP responses | Restore only the latest response for each open HTTP tab by default. Label restored responses as previous results. Never send a request to reconstruct a response. |
| Layout | Restore window size and position, sidebar width and pane proportions. |
| Logbook | Start empty with Keep log off. The latest tab response is restored independently under §2.19. |
| Collection cookies | Start with empty jars. Never restore login cookies from saved responses. |
| Live network activity | Do not resume HTTP jobs, reconnect WebSockets or replay messages. |
| Unsaved edits in existing collections | Prompt before quitting. Resolve the edits by saving or discarding, or cancel the quit. Never use session storage to overwrite collection files. |

**Close versus quit.** Explicitly closing a modified temporary tab still prompts under §2.8. A discarded tab must not reappear. Leaving a temporary request open when quitting preserves it without requiring a collection or a Save As dialog. Normal session restoration does not introduce periodic draft journaling or a crash recovery service.

**Storage and startup.** Keep session state in user-local application storage, separate from project files and portable collections. Restore tab references and layout first. Load collection contents, temporary request bodies and response bodies on demand. Retain the request template with variable placeholders and keep runtime secret resolution separate. Never reassign a response to a different request if a file changed while the application was closed. If a response is missing, show that it is unavailable and keep the tab usable.

**Acceptance scenario.** Open a saved request, a temporary POST and a WebSocket. Send both HTTP requests to a loopback service, edit the temporary request again without sending, and quit normally. Stop the service and reopen PacketKite. Verify the saved and temporary tabs, the latest unsent draft and the previous responses are visible without replaying network traffic to any API. The independent update check follows §2.36. Verify the socket stays disconnected and no temporary collection file appeared. Discard the temporary tab, quit and relaunch. Verify that tab stays closed. Confirm inactive response bodies are not read into memory at launch.

### 2.19 Latest response and Keep log · Confirmed decision 19

**Keep log** is off by default. Each HTTP tab retains its most recent response for display and normal session restoration. Repeated sends replace that response. Do not accumulate a request history in the background. The same rule applies to temporary and collection requests.

Turning on **Keep log** starts a chronological request logbook. Record requests sent while enabled. Do not retroactively add earlier sends. Turning the switch off stops recording new entries. The latest response in each tab continues to update regardless of the switch. Keep logbook data out of collection files. WebSocket message timelines remain governed by §4.

**Proposed implementation.** Capture the recording switch at dispatch time, so toggling the switch during a slow request has predictable results. Show the method, URL, timestamp, status or error, and elapsed time. Let users inspect the corresponding request and response without sending anything or modifying the active draft. Redact credentials and keep large bodies on disk. Reuse an existing response body when both the tab and the logbook reference it. Release unreferenced bodies. Load entries on demand and avoid holding the entire logbook in RAM. See §2.20 for the recording scope and lifetime.

**Acceptance scenario.** With Keep log off, send five requests from one tab. Verify only the fifth response is restored on restart. Enable Keep log and send two further requests. Verify exactly those two appear in order. Disable it and send another request. Verify the current response updates without adding a log entry. Confirm no request history is written to the collection.

### 2.20 Window logbook and HAR export · Confirmed decision 20

Each window has its own collapsible **Logbook** panel at the bottom. Its **Keep log** switch applies to HTTP requests across all tabs in that window, including temporary requests. One window cannot enable recording in another. Collapsing the panel does not change the switch.

| Action | Result |
| --- | --- |
| Turn Keep log off | Stop recording new requests. Keep existing entries available for inspection and export. |
| Turn Keep log on again | Append new entries to the existing list. |
| Select an entry | Inspect the captured request and response without modifying the current request or sending it again. |
| Clear log | Empty this window's logbook and release its temporary data. Leave the recording switch and the latest response in each tab unchanged. |
| Export | Open the native Save As dialog and export the current window's captured entries as a HAR file. Cancelling leaves the log intact. |
| Close the window or quit PacketKite | Discard that window's logbook. On restart, all logbooks are empty and recording is off. User-exported HAR files remain untouched. |

Show one row per recorded request with time, method, URL, status or error, duration and size. Keep response bodies in private temporary files and load them on demand. A tab and a log entry may share a stored body. Clearing or closing the log must never remove the last response needed by a tab. Session restoration retains only the latest tab responses under §2.18. Never save the logbook index as session data.

**Proposed safeguards.** Apply credential redaction to exported headers and URL parameters. Identify truncated or unavailable bodies in the export. Clearing the log while a request is running must prevent its completion from repopulating the cleared list.

**Acceptance scenario.** Enable recording in window A only. Send requests from two tabs in A and one in B. Confirm only A records its two requests. Turn off recording, send again and inspect both earlier entries. Export and verify the HAR contains only those two entries in order. Clear the log and verify each tab retains its latest response. Record another request, quit and restart. Verify the last tab response is restored, the logbook is empty, Keep log is off and the exported HAR is intact.

### 2.21 Application layout and collection settings · Confirmed decision 21

Use a compact desktop interface. The menu bar contains File, Edit, View, Tools and Help. A collapsible left sidebar holds the collection tree and search. The main tab bar contains request tabs, collection settings tabs and the + button for temporary requests. Keep the Logbook collapsible at the bottom, with a compact status bar for connection and application state. Avoid a welcome dashboard and a permanent right sidebar.

**HTTP editor.** Put the method, URL, Send and Save in a toolbar above the editor. Offer Parameters, Authorization, Headers, Body and Settings for the request, and Body, Headers, Cookies, Timing and TLS information for the response. Default to the stacked layout with the request above the response. Also support side by side with the request on the left. Let users drag the divider and remember the proportions. Switching layouts preserves active work and results.

**Collection Settings.** Open a collection's settings as a peer of the request tabs in the same tab strip. Allow the user to switch directly between settings and open requests. Include **Variables** for collection defaults and **Authentication** for the credentials or auth template inherited by requests. These settings belong to the shared collection and use its existing save rules.

**Proposed interaction.** Offer Collection Settings in the collection context menu. Show the collection name and a settings icon on the tab. Reopening settings focuses the existing tab for that collection in the current window. Use the same distinguishing hints as §2.11 where needed. Hide the request toolbar and response pane while editing settings. Switching back restores the previous request and response. Never send a request merely because a setting changed.

**Acceptance scenario.** Open a GET and a POST with a collection settings tab between them. Set a collection variable named `base_url` and configure inherited bearer authentication using `{{token}}`. Verify both requests use the defaults, while a request with explicit no-auth omits the header. Check that the source retains placeholders after Send. Change the split direction and size, reopen the main session and verify the layout is restored.

### 2.22 Collection variables only · Confirmed decision 22

Keep one set of variables per collection. Edit variables and inherited authentication in the collection's settings tab. Do not implement environments, a profile selector, separate variable-set files or per-window variable overrides. The same collection uses the same variable definitions in every window.

At Send, resolve placeholders such as `{{base_url}}/devices` against the owning collection. Display missing values before dispatch. Preserve the request template in the collection file. No unrelated collection or active sidebar selection may supply a missing value.

**Acceptance scenario.** Open two collections with different `base_url` values and send the same URL template from each. Verify each request goes to its own host. Open the first collection in a second window, change its variable and confirm the next request in either window uses the new value. The second collection remains unchanged. Verify that a missing value cannot fall through to the other collection.

### 2.23 Ask on use · Confirmed decision 23

Keep ordinary variable names and values in collection JSON. Add an **Ask on use** checkbox per variable in Collection Settings → Variables. The collection carries the variable definition and prompt instruction. The proposed Postman representation is an empty variable value and a collection-level `packetkite.askOnUse` list of variable names under extension version 1. In OpenAPI use the mapping in §2.34. An unresolved prompt never becomes an empty credential silently in PacketKite.

**First use.** Opening, scanning, restoring or editing a collection never triggers a prompt. When the user initiates a request that needs an enabled Ask on use variable, check for a remembered answer for this collection and variable. If none exists, prompt before transmitting. Unused variables and disabled fields never trigger a prompt. Reuse an answer across requests, tabs and windows for the lifetime of the running PacketKite process. Another collection with the same variable name must never inherit the answer.

**Suggested dialog.** Identify the collection and variable, show a masked input with a reveal control, and present two mutually exclusive choices.

| Choice | Behavior |
| --- | --- |
| Remember until PacketKite quits (default) | Keep the answer in process memory only. Closing a tab or window does not end its lifetime while the process remains open. Ask again on first use after restart. |
| Always remember on this device | Store the answer in the OS credential manager under §2.24 for future launches. Keep the Ask on use instruction available to other users of the collection. |

**Proposed controls.** Use Continue and Cancel. Cancel aborts the pending operation without sending or storing the new answer. Combine multiple missing values into one dialog with a separate lifetime choice per value. Coalesce simultaneous prompts for the same variable. Offer Forget remembered value in Collection Settings to clear either kind of answer and prompt on next use.

**Persistence boundary.** Substitute answers into the outbound operation only. Preserve template references in saved requests. Never serialize prompted answers in preferences, session snapshots, request logs, HAR exports or temporary request files. Redact substituted fields before producing those artifacts. A server may echo a value in a response. Avoid spooling or retaining unredacted echoes of prompted values, and explicitly mark omitted content. Do not treat arbitrary server output as guaranteed free of sensitive data.

**Acceptance scenario.** Mark `api_token` as Ask on use. Open the collection in two windows and send a public request. Verify no prompt appears. Send an authenticated request, cancel, and verify zero transmissions. Repeat with a synthetic token and accept the default. Verify a second authenticated request from the other window reuses it. Confirm the value is absent from collection JSON, restored drafts, logbook exports and application-managed storage. Restart and verify a new prompt on first use. Repeat with local persistence selected and verify reuse after restart. Verify a separate collection defining `api_token` still asks independently.

### 2.24 Permanent storage of prompted values · Confirmed decision 24

Use the operating system credential manager exclusively for **Ask on use** answers that the user explicitly chooses to remember permanently. Ordinary collection values stay in the collection JSON. **Remember until PacketKite quits** remains selected by default and never writes an answer to the credential manager.

| Platform | Credential backend |
| --- | --- |
| Windows | Windows Credential Manager |
| macOS | Keychain |
| Linux | Secret Service |

If the credential manager is unavailable, disable **Always remember on this device** and explain why beside the option. Keep the RAM-only choice available. Never fall back to plaintext preferences, project files or session data. If a permanent write fails, report it and let the user retry or explicitly continue for this session. Never indicate that an unsuccessful write will survive a restart.

**Proposed implementation.** Use a small credential adapter with lookup, store and delete operations. Look up a stored answer only when the variable is needed. Scope entries to the local user, the collection file and the variable. Use the same resolved file identity across views. Never trust a display name or an imported collection ID alone to select a credential. A separate copy of the collection must not silently acquire the original's remembered value. Keep OS prompts and storage calls off the UI thread. Forget remembered value removes the cached answer and the corresponding credential. Report a failed deletion rather than claiming success.

**Acceptance scenario.** Verify that an ordinary variable requires no credential service and that the default prompt choice causes no persistent write. Explicitly remember a test token, restart and verify the same collection can use it without prompting. Verify a separate file with the same collection name and variable prompts independently. Forget the value and confirm the next use prompts again. Simulate an unavailable backend and a failed write. Check that the session-only flow remains usable and no fallback file contains the token.

### 2.25 Authentication and collection cookies · Confirmed decision 25

The first release provides the following choices in Authentication. Collection Settings supplies the defaults. Requests and folders default to Inherit from parent.

| Mode | Behavior |
| --- | --- |
| Inherit from parent | Search the immediate folder, then each enclosing folder, then the collection. Display the source name and folder path. |
| No Auth | Stop inheritance and generate no authentication credentials. |
| Basic Auth | Username and password. |
| Bearer Token | Token, including a token supplied manually by the user. |
| API Key | Key name, value and location in a header or query parameter. |
| Digest Auth | Username and password. Handle the server challenge in the transport. |

An explicit request setting wins over any inherited setting. With no applicable setting, use No Auth. Resolve collection variables and Ask on use values in all credential fields only after selecting the effective mode. Never prompt for unused inherited credentials. Preview effective authentication with sensitive values masked. Preserve unsupported Postman definitions as specified in §3.1. Defer OAuth 1.0, OAuth 2.0 flows, AWS Signature, NTLM and Hawk from the first release.

**Collection cookie jar.** Enable a separate cookie jar by default for each HTTP collection. A login response can establish a session for subsequent requests in any folder of that collection. Use the same jar for the same open collection across windows. Never share cookies between unrelated collections, even if they target the same host. Temporary requests must not borrow a jar from the selected sidebar row.

Process each Set-Cookie header independently, including on intermediate redirects. Before each outbound request, select eligible cookies for the actual destination, respecting host and domain scope, path, Secure, replacement, expiry and deletion. Re-evaluate the destination on every redirect. Keep cookie state independent of generated auth. A request using No Auth can still rely on its session cookie. Never insert runtime cookies into collection JSON, saved request headers or copied items. Restoring a response or inspecting a log entry must never replay Set-Cookie.

**Proposed controls.** Show the active jar under Collection Settings → Cookies. Include a collection switch, Clear Cookies and individual removal. Mask values by default. Allow an individual request to bypass sending and receiving jar cookies without clearing the collection session. Keep explicit Cookie header handling visible and avoid duplicate credentials. Redact Cookie and Set-Cookie values in logs, exported HAR and restored response metadata.

**Acceptance scenario.** Log in to a local fixture with a POST that returns two cookies. From a different window, send a No Auth GET in another folder of the same collection. Verify the eligible cookie arrives and the path-restricted cookie stays out. Send the same GET from a different collection targeting the same host and verify no cookie arrives. Verify logout by expiry, Secure filtering and redirect scope. Reload a previously saved response and verify the session is not recreated. Exercise each supported mode against the fixture, including an inherited setting overridden by a nested folder and explicit No Auth.

### 2.26 Cookie lifetime · Confirmed decision 26

Keep each collection's cookie jar in RAM only. Honor expiry and deletion while PacketKite is running. Discard every jar when the process exits, including cookies with a future Expires or Max-Age. Opening or closing another view of the same collection must not clear a jar still in use by another window. There is no cookie persistence setting.

Never serialize jar contents to collection files, application preferences, credential stores or session snapshots. Redact runtime Cookie and Set-Cookie values before storing request or response metadata, including in the Logbook and HAR exports. The latest response may be restored for inspection under §2.18, but it cannot populate a new jar. This rule concerns runtime cookies. Preserve any explicit headers the user authored in a collection.

**Acceptance scenario.** Log in to a loopback service that issues one session cookie and one cookie valid for a week. Verify both are sent to an eligible endpoint in a second window. Close the first window and verify the second still has its session. Quit the application, restart and restore the tabs. Verify the first outgoing request carries neither cookie, even after inspecting the previous login response. Verify neither runtime cookie value appears in the saved metadata or HAR export.

### 2.27 TLS controls and diagnostics · Confirmed decision 27

Provide **Collection Settings → TLS** and per-request overrides for HTTPS and WSS. Default to inheritance. Show the effective settings and their source. Keep authentication settings separate from TLS client identity.

| Setting | Default and behavior |
| --- | --- |
| Verify server certificate | On. Validate the server's certificate path and validity. |
| Verify hostname | On. Check the target against the certificate identities. |
| Custom CA | None. Select a local PEM or DER certificate to trust for the configured scope. |
| Client certificate and private key | None. Select local files for mutual TLS. Support PEM and DER certificates. Report missing, expired or mismatched identities clearly. |
| Private key password | Optional. Use Ask on use with RAM as the default under §§2.23–2.24. |
| Protocol range | Minimum TLS 1.2, maximum automatic. Reject inconsistent or unsupported bounds. |

Use native file pickers. Keep local path references in per-user settings. Never embed private keys, key passwords or machine-specific file paths in the portable collection. Show a persistent warning naming any disabled check beside Send or Connect and in the result. A successful response under relaxed verification must never display a verified identity. Never weaken TLS automatically after failure.

**Proposed transport constraints.** Scope client identities and trust exceptions to the intended destination. Re-evaluate the TLS configuration on redirects. Separate connection pools and resumption caches by effective TLS policy and client identity. A changed policy cannot reuse a connection established under the previous policy. For already open sockets, show which settings applied at connection time. Never silently reconnect to apply an edit.

#### TLS information tab

Show the actual connection used for the HTTP exchange or WebSocket handshake. Make diagnostics available on failed handshakes even without an HTTP response. Distinguish an unavailable field from a failed check. For redirects associate the result with its hop. Preserve the observed information as historical when restoring a response.

- Show target host and port, SNI where available, TLS version, cipher suite, ALPN, negotiated key exchange group, handshake time, full or resumed handshake and connection reuse. Do not report a new handshake duration for a reused connection.
- Show verification results separately for the trust path and hostname. For mTLS distinguish a configured identity from one actually presented. Show the failure stage and the underlying TLS error when available.
- List the peer-supplied certificate chain in order. Label any separately established trust anchor. For each certificate show issuer, subject, SANs, serial, validity in UTC, public key algorithm, certificate signature algorithm, SHA-256 fingerprint and encoded size. Show total presented certificate bytes for embedded debugging. Do not equate this size to total network traffic.
- Parse certificate details on demand. Associate immutable metadata with the connection, sharing it across pooled or multiplexed requests. Never open a second diagnostic connection or replay a request to fill missing data.

#### Post-quantum indicators

Report the observed session in separate rows. A single handshake does not determine every algorithm supported by the server.

| Evidence | Display rule |
| --- | --- |
| Negotiated key exchange | Show the exact group. Classify known groups as Classical, Hybrid post-quantum or Post-quantum. Example: X25519MLKEM768 is hybrid. An absent or unrecognized group is Unknown. |
| Server handshake signature | Report the verified signature scheme used for server authentication where observable. Distinguish classical, hybrid and post-quantum schemes. On resumption label the absence of a fresh signature. Never infer the handshake signature from the issuer's signature. |
| Certificate authentication | Show the leaf key and certification evidence separately. A verified classical signing step must remain visible. Missing verification evidence is Unknown. Use Unverified if verification was bypassed. |
| Certificate format | Distinguish ordinary X.509, X.509 with an MTC proof, and unknown. MTC format alone establishes no post-quantum security property. |

Example summary: **Hybrid key exchange · Classical server authentication** for X25519MLKEM768 with a verified ECDSA server signature. Never infer PQ support from TLS 1.3, the symmetric cipher, advertised groups or an MTC marker. Report “not negotiated” rather than “server unsupported” for a classical result. Do not show an overall PQ-ready checkmark when any required evidence is absent.

**Transport feasibility gate.** In M0, prototype the rustls connection metadata path, including a hybrid-capable provider such as aws-lc-rs. The standard reqwest TlsInfo surface alone does not provide the required group or complete chain. Use an instrumented connector with per-connection metadata for HTTP and WSS. If necessary use a lower-level HTTP adapter over rustls. Where the signature scheme requires a verifier hook, preserve all normal verifier checks and report Unknown if unavailable. Avoid a custom cryptographic implementation.

#### Provisional Merkle Tree Certificate support

Target inspection first. Pin fixtures and parser expectations to [draft-ietf-plants-merkle-tree-certs-09](https://datatracker.ietf.org/doc/html/draft-ietf-plants-merkle-tree-certs-09), an evolving Internet-Draft. This is a versioned experimental feature.

1. Inspect certificates from local PEM/DER files and from the actual handshake when available, including failed validation where the backend exposes the certificate. Recognize the draft's `id-alg-mtcProof` OID `1.3.6.1.5.5.7.6.67` in both signature algorithm fields with absent parameters. Distinguish malformed or unsupported evidence from an ordinary signature.
2. Provide an **MTC · Experimental** detail view with proof type, log or trust anchor identifier, proof size and available landmark or cosignature metadata where decoded. Bound all parsing. Show **Detected · verification unavailable** until the verifier can validate the proof. A normal Certificate Transparency entry or SCT is insufficient to identify an MTC.
3. Keep MTC verification and negotiation behind a separate backend capability. Do not advertise trust anchors the client cannot validate. Enable trusted live operation only when a maintained backend supports the relevant draft, authenticated trust material, inclusion proofs, applicable cosigner or landmark policy and ordinary endpoint identity checks. Never bypass verification or trust staging roots by default. Offline inspection must remain usable independently. Do not claim that a server lacks MTC support because it presented a conventional certificate.
4. Use pinned offline fixtures for ordinary X.509, the supported MTC draft, a mismatched algorithm, truncated proof and unknown draft. When available, use a test-only Let's Encrypt staging fixture. No live CA dependency in CI or on startup.

**Acceptance scenario.** Exercise local HTTPS and WSS endpoints for a trusted private CA, wrong hostname, expired certificate, missing or mismatched client identity, successful mTLS, TLS version mismatch and verification warnings. Compare classical X25519 and hybrid X25519MLKEM768 with the same ECDSA identity. Only the key exchange indicator should change. Verify reuse, resumption, disabled verification, failed handshakes, and different TLS settings for the same host. Confirm MTC detection cannot change an untrusted connection into a trusted one.

### 2.28 Request bodies and CBOR inspection · Confirmed decision 28

Support all eight body modes through the GUI. Provide syntax highlighting, line numbers, formatting, validation and variable substitution where applicable. Show the effective Content-Type and encoded size. Preserve a manually chosen Content-Type. Never execute a JavaScript body.

| Mode | Editor and wire behavior |
| --- | --- |
| None | Send no request body. |
| Form-data | Multipart rows with text fields and streamed file attachments. Generate a matching multipart boundary. |
| x-www-form-urlencoded | Ordered key/value rows with enabled flags, duplicates and blank values. Encode once. |
| Raw | Text, JSON, XML, HTML or JavaScript. Offer JSON formatting and validation without rewriting on open. |
| Binary | Native file picker. Stream the original bytes. |
| Hex | Accept hexadecimal pairs separated by optional whitespace. Report odd digits and invalid characters at their positions. Send decoded bytes. |
| GraphQL | Separate query and JSON variables editors. Preserve operation name when present. |
| CBOR | Compose, inspect and send encoded CBOR bytes. Default to application/cbor. Use the same viewer for the outbound preview and response. |

#### Proposed CBOR viewer and editor

Use a typed representation based on [RFC 8949](https://www.rfc-editor.org/rfc/rfc8949.html). Avoid JSON as the intermediate representation. Default to the CBOR viewer for application/cbor and allow a manual override for binary payloads with incorrect or missing media types. Support [CBOR sequences](https://www.rfc-editor.org/rfc/rfc8742.html) as individually indexed items for application/cbor-seq. Flag trailing bytes in single-item mode.

- **Tree.** Expand and collapse maps, arrays and tags. Show the typed key or array index, value, type, zero-based byte offset and encoded length. Search keys and values. Keep integer keys distinct from text keys. Preserve order and display duplicate entries with an invalid-map warning. Show byte strings as hex with byte count and optional Base64. Leave text strings as UTF-8.
- **Diagnostic.** Render CBOR diagnostic notation for human-readable inspection, including non-text keys, byte strings and tags. Allow composing a request in diagnostic notation with live encoded byte count. Provide explicit formatting and validation. If JSON conversion loses information, explain why and keep the typed original available.
- **Hex.** Display offsets, hexadecimal bytes and an ASCII gutter. Selecting a tree item highlights its exact encoded byte span, including its type and length bytes. Selecting a byte locates the innermost matching item. Support copying selected bytes as hex or saving the original binary through the native picker.
- **Wire fidelity.** Treat the original bytes as authoritative until explicitly edited. Preserve integer widths, float16/32/64, negative zero, infinities, NaN payloads, indefinite-length items, simple values and unknown tags when inspecting or resending. Distinguish null from undefined. Show tag numbers even if also displaying a friendly interpretation. Do not silently normalize, sort or re-encode on view changes. In Hex mode allow deliberate transmission of malformed CBOR for device testing.
- **Errors and limits.** Show the first failing offset, the reason and any decodable prefix. Keep the raw bytes accessible. Distinguish a truncated preview from a malformed payload. Check lengths before allocation, bound depth and decoded nodes, and lazily expand large containers. Index byte ranges into the existing body storage. Avoid building three full copies for Tree, Diagnostic and Hex. Reuse this inspector for binary WebSocket messages through an explicit View as CBOR action.

**Acceptance fixture.** A loopback server must receive and return exactly these 14 bytes for the diagnostic expression `{1: 3300, 2: 22.5_1, 3: h'00ff80'}` when encoded using shortest integer widths and the specified half-precision float.

```text
A3 01 19 0C E4 02 F9 4D A0 03 43 00 FF 80
```

Selecting the value at integer key 2 highlights bytes 6–8 (`F9 4D A0`). Selecting key 3's value highlights bytes 10–13 including the byte-string length marker. Verify that switching views leaves the original payload byte-identical. Drop the last byte and verify a precise truncation error with hex still available. Also exercise a map containing both 1 and "1", duplicate keys, an unknown tag, indefinite lengths, integer extremes, non-finite floats, a multi-item sequence and an oversized declared length. Verify that a missing Content-Type can be overridden manually.

### 2.29 Portable Hex and CBOR request bodies · Confirmed decision 29

Offer **Embed in collection** and **Reference file** for Hex and CBOR. Default to embedded Base64 for bodies composed in PacketKite. Keep large files such as firmware external and stream them. Never create an external payload file silently or apply PacketKite metadata to ordinary requests. Preserve existing Postman file references when opening or saving a collection.

**Proposed encoding.** Keep Postman v2.1 as the outer format. Put the extension only in the affected request's `body.options.packetkite` object. The standard file field is unselected, preventing a text fallback from confusing Base64 with the intended binary body. Keep Content-Type in the usual request headers. The following body contains the exact §2.28 fixture.

```json
{
  "mode": "file",
  "file": { "src": null },
  "options": {
    "packetkite": {
      "version": 1,
      "format": "cbor",
      "base64": "owEZDOQC+U2gA0MA/4A="
    }
  }
}
```

- Accept `hex` and `cbor` as editor hints. Decode standard padded Base64 to the original bytes for transmission. Do not send the text or re-encode CBOR on inspection. Decode lazily and enforce size limits.
- A nonempty file reference and embedded bytes together are ambiguous. Require explicit selection before sending. Preserve unsupported extension versions, reject malformed Base64 and keep other requests usable. Never silently send an empty body when decoding fails.
- **Reference file** uses a standard Postman file body and the native file chooser. Do not embed file data or read a path supplied by another user without the authorization described in §4.
- **Export for Postman** writes a separate collection copy plus one binary file per embedded payload in a user-selected destination. Generate unique safe filenames, decode byte-for-byte, replace only the embedded bodies with standard file references and remove only the corresponding PacketKite metadata. Preserve unrelated options and requests. Leave the working collection untouched. Explain that recipients must have the payload files and may need to select them in Postman.

**Compatibility boundary.** Schema validation does not establish that another client understands, preserves or transmits embedded bytes. Clearly label embedded requests in PacketKite and advise using Export for Postman before sharing them with Postman users. Never rely on a Postman re-export retaining unknown options.

**Acceptance scenario.** Validate a mixed collection containing ordinary GET and raw JSON requests, Hex, CBOR and a firmware file against the official Postman v2.1 Draft 7 schema. Validate the extracted export too. Confirm that the ordinary items are unchanged, embedded bytes match their exported files, and the original source is untouched. Before release, import both variants into Postman, verify unaffected requests against a loopback server and compare the exported binary bodies on the wire after linking their files. Document any lost options on re-export.

### 2.30 Lightweight response viewer · Confirmed decision 30

Select the initial view from Content-Type and let the user override it, including when a device sends an incorrect or missing media type. Switching views uses the received bytes, preserves the original body and never resends the request. Keep the status, HTTP version, elapsed time and response size visible alongside separate Body, Headers, Cookies, Timing and TLS tabs.

| Body view | Behavior |
| --- | --- |
| Pretty | Format supported structured text and highlight syntax. Show HTML as highlighted source. |
| Raw | Display unformatted response text with optional wrapping. |
| Tree | Expand and collapse JSON objects and arrays or inspect typed CBOR nodes. Copy a selected value or its JSONPath where applicable. |
| Hex | Show offsets, original bytes and an ASCII gutter. |
| Preview | Display PNG, JPEG, GIF, WebP and SVG through native image decoders. |
| CBOR | Use the linked diagnostic, tree and hex inspector in §2.28. |

**No embedded browser.** Never render HTML in the application or execute scripts. Provide an explicit **Save and Open in Browser** action for HTML. Use the native Save As dialog and open the saved file in the user's default external browser only after saving succeeds. Do not navigate to the original endpoint or forward request credentials. Cancelling leaves the response open. Render SVG as a static image with external resources and scripting disabled.

**Inspection tools.** Ctrl+F or Cmd+F opens search with optional regular expressions. Support copying a selection, a structured value, a JSONPath or the complete response. Save Body writes the original bytes regardless of the active view. Clearly identify partial content. Never silently copy or save a truncated preview as a complete response.

**Proposed memory controls.** Share a single body source across views and reuse the preview and disk-spooling limits in §§4 and 6. Only prepare the active view. Page large text and hex content, virtualize tree rows and make long searches cancellable. Bound decoded pixel count, frame memory and SVG rendering work before allocating full image buffers. Release unused image textures. If a body exceeds a viewer limit, explain the limit and keep the original bytes available for inspection or saving.

**Acceptance scenario.** Return HTML containing script and remote asset references from a loopback fixture. Verify that inspecting it displays source, executes nothing and issues no additional requests. Test cancellation and successful external opening separately. Exercise all five image formats and an oversized image. Switch a mislabeled CBOR response from Raw to CBOR, inspect a value and save the original bytes. Verify a JSONPath copy, regex search and a 100 MiB binary response under the §6 memory budget. Check that release packages have no browser engine dependency.

### 2.31 Mixed HTTP and WebSocket collections · Confirmed decision 31

Keep HTTP requests and WebSocket connections in the same JSON collection and folder tree. Offer New HTTP Request, New WebSocket Request and New Folder on both collection and folder menus. Distinguish WS and WSS from HTTP methods. Reuse the same move, copy, rename, delete and immediate structural save rules. A connection definition is shared across windows. Each tab owns its live connection and message timeline.

Share collection variables, authentication inheritance, TLS settings and the RAM-only cookie jar. A successful HTTP login can authorize the WebSocket upgrade. Match eligible cookies against the corresponding HTTP or HTTPS handshake URL. Never replay a login, open a socket or send a saved message on launch. Display failed upgrade status and any available diagnostic response. Distinguish the HTTP handshake, WebSocket control traffic and application messages.

Each connection stores a URL template, headers, authentication settings, subprotocols, TLS override references and named, reusable outbound messages in Text, JSON, Hex or CBOR. Selecting a message loads it into the composer. Send it manually or opt into the triggers in §2.33. Never persist live session IDs, cookie jar contents or message history in the collection.

**Proposed Postman mapping.** Store a versioned `packetkite` object on the owning collection or folder, with WebSocket entries and their zero-based positions in the combined sidebar list. The standard `item` array retains its HTTP requests and folders in relative order. Never synthesize executable HTTP requests for sockets. Export for Postman omits the extension from the copy and lists excluded connections. Preserve the mixed original. The following minimal collection illustrates the mapping. Compatibility with the schema alone cannot guarantee extension preservation by Postman.

```json
{
  "info": {
    "name": "Gateway",
    "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"
  },
  "item": [{
    "name": "Login",
    "request": {"method": "POST", "url": "https://{{host}}/login"}
  }],
  "packetkite": {
    "version": 1,
    "websockets": [{
      "position": 1,
      "name": "Device events",
      "url": "wss://{{host}}/events",
      "messages": [{"name": "Read devices", "kind": "hex", "data": "02 FF 00 07 64 65 76 69 63 65 73 00 03 6A 77 74 00 7B 7D"}]
    }]
  }
}
```

**Acceptance scenario.** Log in over HTTPS to a local fixture that sets a cookie valid for the upgrade path. Connect to WSS in another folder of the same collection and verify the cookie is used. Verify a separate collection does not inherit it. Send a named binary message, reorder it with HTTP entries at the connection level and reopen. Check that the exact payload and tree order survive, the socket stays disconnected and no credentials or message history were saved.

### 2.32 WebSocket protocol selection and graphical designer · Confirmed decision 32

Ship three selectable modes in the first release. Save the choice with each connection in the collection extension. All modes share the underlying WS/WSS transport, cookie and TLS settings, connection controls, message timeline and raw inspection. The protocol selector is independent of the WebSocket subprotocol field. See §4 for runtime behavior and the gateway fixture.

| Mode | User workflow |
| --- | --- |
| Raw WebSocket | Compose and inspect ordinary text and binary messages, including JSON, Hex and CBOR. |
| Socket.IO | Configure the server path, namespace and auth. Emit named events and inspect arguments, acknowledgements and binary attachments. The adapter handles the Engine.IO handshake and heartbeat. Initial support covers Socket.IO v3 and v4 servers accepting direct WebSocket connections. |
| Custom Binary | Define the message layout visually once. Use it to generate a send form and decode incoming records without scripting. |

**Graphical designer.** Provide ordered field rows with editable names, types, byte order, enum labels, constants, length relationships and payload interpretation. Compute encoded lengths and show them read-only beside editable fields. Preview the actual bytes before sending. Save named messages as reusable field values. On receipt, display decoded fields, payload and original bytes. Allow filtering by any defined field. Invalid input must identify the offending field and retain the original bytes for inspection. Keep the designer declarative and independent of JavaScript or plugin runtimes.

**Acceptance scenarios.**

- Recreate the gateway format in §4 entirely through the GUI. Select Read, enter the topic devices, use jwt and an empty JSON object. Compare the exact 19-byte result with §2.31. Reload the collection, decode the same record, filter by method and topic, and verify that changing the topic updates its length without manual edits.
- Connect to a local Socket.IO fixture via direct WebSocket transport. Verify namespace success and rejection, heartbeat handling, an event with an acknowledgement and one with a binary attachment. Show a clear error for unsupported transports. Verify that raw mode never injects Engine.IO or Socket.IO traffic.
- Open one connection in each mode concurrently. A malformed record in Custom Binary must leave its raw bytes inspectable and the other connections responsive.

### 2.33 WebSocket reconnection and message triggers · Confirmed decision 33

Apply the following defaults to all three WebSocket modes, including existing definitions that omit these options. Store the options with the connection definition. Each open tab manages its own live retry state.

| Setting | Default |
| --- | --- |
| Automatically reconnect after unexpected disconnect | On |
| Retry interval | 1,000 ms |
| Maximum attempts | Unlimited |
| Send on connect | Off for each saved message |
| Send on reconnect | Off for each saved message |
| Show protocol control messages | Off |
| Automatically scroll to the latest message | On |

**Connection lifecycle.** A user must first choose Connect. Opening a file or restoring tabs never connects. After an unexpected loss, wait the configured interval before each retry. Permit only one pending timer or connection attempt per tab. Reset the retry count on success. Stop when a configured limit is reached. Manual Disconnect, closing the tab or quitting cancels timers and in-flight attempts. Ignore late completions from a stopped session. On authentication rejection, pause retries, show the reason and allow the user to retry after restoring credentials. Never automatically repeat a login request.

**Saved message triggers.** Give every named message two independent checkboxes. Send on connect applies once when a user-initiated connection becomes ready. Send on reconnect applies once after each successful automatic recovery. If both are checked, send once per successful connection. Wait until the protocol is ready, including namespace acceptance for Socket.IO. Send eligible templates in their saved order. Never replay arbitrary traffic, failed writes or unsent drafts. Keep protocol-required handshake and heartbeat traffic independent of application message triggers.

**Timeline.** Show timestamped connection, loss, retry, pause, recovery and manual disconnect events. Include available close codes, the reason, attempt number and elapsed downtime on recovery. Hiding protocol control packets does not hide connection events or disable heartbeat responses.

**Acceptance scenario.** Enable both triggers on Subscribe, only Send on connect on Hello and neither on Update. Establish a connection, force two failed retries and allow recovery. Verify initial delivery of Subscribe and Hello, one Subscribe after recovery, and no Update. Check the default interval with a simulated clock. Disconnect during the next retry delay and verify no later attempt occurs. Test rejection of expired credentials, finite attempt limits, reconnect disabled and application restart with restored tabs. Verify zero unsolicited connections after restart.

### 2.34 Native, writable OpenAPI collections · Confirmed decision 34

Open, run, edit and save Postman v2.1 JSON and OpenAPI 3.0.x, 3.1.x and 3.2.x JSON or YAML in place. Users do not need to convert a file or maintain a companion file. Keep Postman JSON as the default for new collections. When creating an OpenAPI document, start with a valid minimal contract and use the native file chooser for JSON or YAML.

**Ownership boundary.** PacketKite owns one top-level `x-packetkite` object. Keep all PacketKite-specific data inside it. Standard fields such as `info`, `servers`, `paths`, `components`, tags, security schemes and examples remain the source of the API contract. Never modify them automatically. Preserve third-party extensions, comments, formatting and references. No general-purpose contract editor is required in the first release.

**Editing and saving.** Show the operations as editable requests with the documentation and parameters in §3.2. Save test values, headers, body overrides and named variants as differences from the operation. Store collection variables, authentication templates, folder layout, manual order, custom requests, WebSocket definitions, named messages and binary layouts in the same extension. Apply the same prompt, session and credential boundaries as for Postman. A sidebar rename changes the PacketKite display name only. Removing an operation from the PacketKite view must never delete its API path.

Opening or sending an unchanged operation does not insert an extension. Manual Save, Send with changes and completed structural edits follow §§2.4–2.5 and §2.14. Write only the extension and the minimal enclosing syntax needed for insertion. Apply §2.17 to external edits. If the file cannot be safely patched, keep the draft, explain why and offer Save As. Never silently reformat the contract or write into a referenced document.

**Export and conversion.** Export Clean OpenAPI creates a separate copy without the root `x-packetkite` field. Preserve every other extension and all standard content. Convert to Collection generates a Postman v2.1 file through the native picker. Map tags to folders, server URLs to variables and supported authentication, descriptions and examples to their equivalents. Report unsupported mappings before export. Allow copying an individual operation to an editable collection without removing it from the contract. Neither export modifies the source.

**Proposed extension v1 example.** The version number tracks the PacketKite data format independently of the OpenAPI version.

```yaml
openapi: 3.1.2
info:
  title: BlueCherry API
  version: 1.0.0
paths:
  /devices:
    get:
      operationId: listDevices
      responses:
        '200':
          description: OK
x-packetkite:
  version: 1
  variables:
    base_url: https://api.bluecherry.io
    token:
      askOnUse: true
  authentication:
    type: bearer
    token: "{{token}}"
  requests:
    - name: List devices
      operationId: listDevices
  websockets:
    - name: Live telemetry
      url: wss://api.bluecherry.io/events
      protocol: raw
```

**Adapter requirements.** Locate the root extension with source ranges from a syntax-aware parser. Preserve original bytes outside edited areas. Handle JSON object separators and YAML document end markers explicitly. Do not blindly append text after a YAML end marker. Preserve unknown extension members. An unsupported extension version, duplicate extension key or ambiguous alias must not trigger destructive replacement. Allow inspection and safe export when in-place writes are unavailable. Other tools may discard extensions when regenerating a contract.

**Acceptance scenarios.** Check all supported versions in JSON and YAML, including a commented YAML file with another vendor's extension. Open, send unchanged and compare bytes. Add a request variant and verify only the root extension and its necessary delimiters changed. Save a second time without edits and expect no write. Reopen, execute the variant, export clean and verify the original API definition, comments and other extensions survive. Convert to Postman and compare the resulting request on a loopback server. Simulate an externally removed operation and verify that no saved override is silently applied to the wrong endpoint.

### 2.35 Open-source license · Confirmed decision 35

Release PacketKite under the GNU General Public License, version 3. Use the SPDX identifier `GPL-3.0-only` for the application, interpreting the selection as version 3 without an automatic grant for later versions.

- Include the complete, unmodified GPLv3 text in the repository's LICENSE file from M0. Set `license = "GPL-3.0-only"` in Cargo.toml and use consistent notices in the README and About dialog.
- Preserve third-party license notices. Check the compatibility of Rust dependencies, native libraries and bundled assets before including them in release packages.
- For each downloadable binary release, make the corresponding source available alongside it, including the matching Cargo.lock and required build and packaging scripts. Provide an offline copy of the license with each package.

**Release check.** Verify that the license identifier agrees across the project and that a release can be built from the corresponding source archive with the documented toolchain.

### 2.36 Distribution and startup updates · Confirmed decision 36

Publish the source in a public GitHub repository. Build release artifacts with CI/CD and distribute them through GitHub Releases and the official packetkite.dev website. Publish SHA-256 checksums for every downloadable artifact and sign release binaries where signing certificates are available. Follow §2.35 for license notices and corresponding source. Publishing is a separate release operation from writing and testing code.

| Operating system | Architecture | Required packages |
| --- | --- | --- |
| Windows | x86-64 | MSI installer and portable ZIP |
| Linux | x86-64 | DEB, RPM and AppImage |
| Linux | ARM64 | DEB and compressed archive |
| macOS | Intel and Apple silicon | Universal DMG |

**Installation.** Installed distributions expose `kite` on PATH. Portable builds run without an installer or automatic system changes. Document how to use the portable launcher or add it to PATH manually. Offer optional association with `.postman_collection.json` where supported. Never take ownership of generic JSON or YAML files or change a user's existing associations without consent. Accept supported files dropped on a window. End all tasks when the process quits. Install no resident update agent, scheduled task or background service.

**Automatic update check.** Check for a newer stable release at every application startup. Run the check in the background once the main event loop can accept input. The first launch, directory launch and file launch all count when they create the primary process. A CLI forwarding invocation, another window, session restore within that process or a newly opened collection never initiates an additional automatic check. Keep Help → Check for updates available for a manual refresh. Share an in-flight check between both entry points.

**User experience.** If a newer verified release is available, show one dismissible notice with the installed version, available version, release notes and a user-initiated download link. Highlight a published security fix. Checking does not authorize downloading an installer, installing it or restarting the application. No automatic check may delay startup, steal focus, interrupt a request, change a document or block closing. When offline or unable to verify metadata, skip the startup notice. A manual check distinguishes “Up to date” from “Unable to check”. Keep normal operation independent of server availability.

**Proposed implementation contract.**

1. On the first interactive frame, asynchronously retrieve a small static manifest from a fixed official HTTPS origin. A proposed path is `https://packetkite.dev/releases/stable.json`. Treat this as a deployment contract, not an existing endpoint. Use injected local fixtures for development and tests. Do not query an unconfigured endpoint from an unfinished build.
2. Bound the total operation to 5 seconds and the manifest to 64 KiB. No startup retry loop. Cancel on quit. Use a separate client with certificate and hostname verification enforced. No collection settings, custom CAs, client keys, cookies, tokens, request bodies, workspace paths, stable device identifier or analytics. Select the compatible artifact locally. Keep this check out of user request history and the Logbook.
3. Before showing any link, verify signed metadata using a maintained verifier and a release public key bundled with the app. Cover the version, release time, expiry, security flag, authoritative release notes URL and per-target URLs, sizes and SHA-256 digests. Reject invalid or expired signatures, stale versions, untrusted destinations and malformed records. Keep private signing material outside the repository. Plan key rotation before public rollout. A checksum alone does not authenticate metadata.
4. Compare versions using SemVer precedence. Ignore prereleases on the stable channel. Only suggest a newer version. Link to the official release for that platform or indicate the correct package manager. Follow no untrusted redirects. Reuse shared notification state across windows.
5. The distribution milestone must verify the live official release feed before packaging public builds. Earlier tests must use an isolated test key and a fake transport. Never accept unsigned metadata as a fallback.

**Acceptance matrix.** Count exactly one automatic lookup on a fresh process. Start two directory windows and forward another launch, then verify the count remains one. Simulate a slow endpoint and complete a loopback request before the lookup finishes. Test offline startup, invalid TLS, invalid signature, expired metadata, an oversized response, a security release, an older version, the current version and a prerelease. Verify 1.10.0 is newer than 1.9.9. Check manual refresh, clean shutdown in flight, no unsolicited download and absence of collection data in the request. Repeat native installation, launch, file drop and uninstall checks for each distribution target.

### Shared editor interaction details

| Area | Behavior |
| --- | --- |
| Left sidebar | Open, New, filter and a tree of collections, nested folders and requests. Show method as text and color. Keep the active item visible. Allow rename, duplicate, move and reorder. Confirm deletion and removal under §§2.15–2.16. Filter by name, method or URL without losing the expanded state. |
| Main tabs | Interleave request and collection settings tabs. Show dirty markers and support closing and reopening tabs. Use §2.6 for direct closes and §2.16 for deletion. A tab switch keeps drafts, in-flight operations and live sockets intact. Apply the reload and conflict rules in §2.17. |
| HTTP editor | Method selector, URL, Send or Cancel. Tabs for Params, Headers, Auth and Body. Show enabled checkboxes, duplicate rows, inherited values and masked secrets. Avoid forcing users to edit JSON for ordinary requests. |
| Response | Resizable lower or right pane. Keep status, elapsed time and byte count visible. Provide the views and actions in §2.30. Distinguish an empty response, cancellation, transport failure and HTTP error status. |
| WebSocket editor | URL, Connect or Disconnect, handshake headers, subprotocols, message timeline and composer. Show direction, time, type, size and connection state. |
| Request preview | Reveal the resolved target host before Send. Preview effective headers and values with secrets masked. |

Use the platform shortcut modifier (Ctrl on Windows/Linux, Cmd on macOS) with O to open, N for a new temporary request, S to save the active collection or choose a destination for a temporary request, Enter to send, W to close a tab and P to find a request. Escape dismisses a popup before cancelling a request. Support keyboard navigation, visible focus, screen scaling, light and dark themes. At 1024 × 700 the method, URL, Send and status must remain usable with the tree collapsed. Avoid a dashboard or walkthrough.

**Workflow test.** Open a collection, choose a nested POST, disable one header, supply an Ask on use token at first use, send and inspect JSON without pressing Save. Reopen offline. The header change persists. The token and response are absent from the source file. Repeat with a WebSocket streaming in another tab.

## 3. Files are the source of truth

| File | Open and run | What Save does |
| --- | --- | --- |
| Postman Collection v2.1 JSON | Open directly, browse nested items and run supported requests. New HTTP collections default to this format. | Write the same file with minimal edits. Save As creates a new copy. No export cycle. |
| OpenAPI 3.0.x, 3.1.x and 3.2.x JSON or YAML | Open the document directly and generate editable request drafts from operations. | Save variants and collection metadata in the root x-packetkite extension. Export Clean OpenAPI or convert to Postman as separate actions. |
| WebSocket definitions | Browse WebSocket connections and named messages alongside HTTP requests. | Use the Postman mapping in §2.31 or the OpenAPI extension in §2.34. |

File content determines the adapter. Show a clear unsupported-version message for Postman v1, v2.0, v3 YAML, Swagger 2 and unknown schemas. Permit inspection of unsupported content without implicit conversion. Never label an arbitrary JSON file as a collection based on its extension alone.

### 3.1 Postman compatibility contract

- Retain the original bytes and index the spans of objects, arrays, keys and values. Keep a lightweight tree of node handles, names, methods and source ranges. Decode bodies and examples when opened. Generate temporary IDs for items that lack them. Never inject IDs to support UI state.
- A clean Save performs no write. A scalar edit changes only that scalar’s byte range. Insertions, moves and deletes may adjust delimiters and indentation in the affected containers. Reuse unchanged subtrees verbatim. Keep unknown fields, key order, line endings, Unicode escapes, numbers, descriptions, examples, disabled entries and scripts intact. Reject ambiguous duplicate JSON object keys for editing. Repeated headers and query entries are valid array elements.
- Support string and structured request URLs. Preserve the existing representation when possible. In structured URLs, synchronize the raw and component forms **only on URL edits**. Preserve disabled query entries, duplicates, blank values, variable placeholders, path variables and encoded delimiters. Flag an inconsistent URL before sending and let the user choose the intended representation. Do not repair files on open.
- Inherit auth from the nearest explicit request, folder or collection setting. Respect explicit no-auth. Resolve enabled variables from the owning collection only, prompting under §2.23 where needed. Apply replacements to the outbound copy only. Identify unresolved names and cycles before sending. Bound expansion depth and output size.
- Preserve pre-request scripts and tests without executing them. Warn when inherited or local scripts are present. Require an explicit decision to send without a pre-request script. Never report skipped tests as passed. Block unsupported auth until the user supplies a supported override.
- Saving starts with a hash comparison against the loaded revision. On an automatic save conflict, leave the file untouched and show the persistent warning in §2.5. Offer Reload from Disk, Overwrite File and Save As under §2.17. Require manual review before any broad rewrite. Build a sibling temporary file, validate the result, flush it, recheck the original and use platform-safe atomic replacement. Respect permissions and read-only files. Handle symlinks explicitly. On any failure keep the original and the dirty draft. Refresh spans after successful writes. Never silently fall back to rewriting the entire document.

**Release fixture.** A nested collection with a disabled header, two query parameters of the same name, a raw URL, auth inheritance, an unknown field, a saved example and a script must survive an open/save byte-for-byte. Change one header value and verify that the diff contains only the changed value. Verify new and modified conforming fixtures against a pinned local copy of the official schema. Validate independently with a Postman-compatible reader in development. Ship neither Node nor a schema download requirement.

### 3.2 OpenAPI operations and extension binding

Open the original spec without importing it into a workspace. Group by first tag, with Untagged as the fallback. Index all tags for search. Within a document identify operations by path and method. Display summary, then operationId, then method and path as fallbacks. Initial coverage is outbound HTTP operations under paths. Show a diagnostic for unsupported operations, callbacks or serialization styles.

1. Choose servers in operation, path, document order. Let the user supply a base URL when a local spec gives a relative server. Substitute server variables, preserving any base path.
2. Merge path and operation parameters by name and location, letting the operation override. Present required values, enums, examples, defaults, location, content type and description. Keep optional fields disabled until selected. Encode exactly once according to the supported style and explode settings. Cover simple path and header parameters and form query and cookie parameters first.
3. Build request bodies from user-selected media types and examples. Prefer an explicit example to a generated value. Show missing required fields, avoid fabricating credentials, and keep the raw body editable. Respect operation-level security overrides and display alternative auth schemes explicitly.
4. Resolve internal JSON Pointers and relative files under the selected root. Check canonical paths, cycles, depth and aggregate bytes. Never fetch remote references automatically. Reject unsafe YAML tags and bound alias expansion. A broken reference should disable only affected operations.
5. Bind a stored variant to a unique operationId when available, otherwise to method and path. Validate the reference against the current contract on reload. Mark missing or ambiguous bindings for manual reassignment. Save the unresolved template and chosen overrides in the root extension under §2.34. Never include resolved credentials.

**Example.** A server ending in /v1 and a GET operation at /devices/{id} with id set to A/B and query tag set to two values with form and explode enabled must send /v1/devices/A%2FB?tag=a&tag=b. All source bytes outside the extension and necessary insertion delimiters must remain identical, including YAML comments.

## 4. Transport behavior

### HTTP and HTTPS

- Support HTTP/1.1 and HTTP/2 over TLS by negotiation, standard verbs and valid custom methods. Show the negotiated version. Represent headers and query parameters as ordered entries with an enabled flag. Allow repeated values. Report any protocol normalization. Reject invalid names, control characters and conflicting framing headers.
- Implement all eight modes in §2.28, including Hex, GraphQL and CBOR. For file references from an opened collection, require an explicit local file selection before transmission. Apply the authentication and per-collection cookie rules in §§2.25–2.26. Support manual headers. Show collisions between manual and generated auth.
- Apply §2.27 to certificate checks, custom CAs, mTLS and HTTPS/WSS diagnostics. Use direct connections by default. Ignore system proxy variables unless explicitly enabled. No automatic retries of unsafe requests. Show 3xx responses by default. Optional following stops after five hops, blocks HTTPS downgrade and pauses on a change of origin before transmitting credentials or a body.
- Start with a 10 s connection limit and 30 s overall HTTP timeout, configurable per request. Cancel drops the active stream, stops writes and updates the UI promptly. Preserve status and partial byte counts on failure. Distinguish invalid inputs, DNS, connect, TLS, timeout and body errors. An HTTP 500 is a completed response.
- Stream response chunks. Keep a bounded preview and spool larger bodies to a private per-session file. Limit automatic spooling to 256 MiB per body and 512 MiB per session. Mark a cutoff explicitly and never label a partial download complete. Offer Send and Save to stream larger downloads directly to a user-selected file. Never silently resend a POST.

### WebSockets

Support RFC 6455 over ws and wss, HTTP/1.1 upgrade, custom headers, auth and offered subprotocols. Show the handshake status, negotiated protocol, failure details and peer close code and reason. Generate protocol-managed headers internally. Handle fragmentation and ping/pong in the transport. Implement all three modes under §2.32. Apply §2.33 to reconnection and message triggers.

Use Disconnected, Connecting, Open, Waiting to retry, Paused, Closing and Failed states. A tab owns its session. Closing the tab requests a clean close, then cancels after two seconds. Disconnect cancels a pending handshake. A recovered session sends only explicitly enabled application templates under §2.33.

Compose text, JSON with optional validation, and binary from hex or a file. Show received and sent messages separately with text, hex and formatted JSON views. Pause scrolling without pausing reads. Clear, copy and resend selected messages explicitly. Retain at most 1,000 entries or 4 MiB per connection, whichever is reached first. Enforce an aggregate 16 MiB history budget and display eviction counts. Cap individual messages at 4 MiB initially. Apply limits before allocation, including reassembled messages.

#### Application protocols · Implementation of decision 32

Keep the native WebSocket transport shared. Select the application protocol explicitly for each connection. This choice is separate from the Sec-WebSocket-Protocol header. Preserve original message bytes for inspection, even if higher-level decoding fails. No JavaScript engine, downloaded code or arbitrary scripts are needed.

| Choice | Editor | Runtime behavior |
| --- | --- | --- |
| Raw WebSocket | Text, JSON, Hex, CBOR and file composer | Send and inspect WebSocket messages directly. |
| Custom binary layout | Ordered field rows, type choices, enum labels, computed lengths, constants and remainder payload | Encode and decode a complete binary message with the same bounded layout. No background exchanges. |
| Socket.IO | Server path, namespace, optional auth, event name, arguments, binary attachments and acknowledgement controls | A dedicated Rust adapter handles Engine.IO and Socket.IO state. |

**Socket.IO initial scope.** Target Socket.IO v3/v4 servers using Socket.IO protocol revision 5, Engine.IO revision 4 and the standard parser. Start directly over WebSocket with EIO=4 and transport=websocket, default path /socket.io/. Distinguish this path from the namespace. Parse the Engine.IO OPEN packet, handle its ping/pong packets and negotiated timers separately from RFC 6455 ping/pong, then exchange namespace CONNECT before enabling event sends. Surface CONNECT_ERROR. Track ACK IDs and bounded binary attachment sets. Keep raw packet inspection alongside decoded events. Start with one namespace per tab. Explicitly exclude polling-only endpoints, transport upgrades from polling, legacy protocol revisions and custom parsers. Test against a local Socket.IO server. Never infer Socket.IO merely from JSON or a URL.

**Binary layout example from the supplied gateway JavaScript.** One reassembled binary WebSocket message contains one application record. Build this layout with a GUI, store the layout once in the collection extension and reference it from the connection. Named messages store logical field values. Show the derived hex bytes before sending. Keep the layout generic and the gateway example editable.

| Field | Encoding | Meaning |
| --- | --- | --- |
| Method | u8 enum | 01 Create, 02 Read, 03 Update, 04 Delete |
| Status | u8 enum | FF Request, 00 OK, 01 Fail |
| Topic length | u16 big-endian | Computed number of topic bytes |
| Topic | Bytes of the preceding length | Display as text using the configured encoding |
| Auth length | u16 big-endian | Computed number of auth bytes |
| Auth | Bytes of the preceding length | The supplied sender uses the literal string jwt. It is not a bearer token. |
| Separator | Fixed byte 00 | Emitted by the sender. The supplied decoder skips one byte without checking it. Preserve mismatches in the raw view. |
| Payload | Remainder | Compact JSON on send, JSON with text fallback on receive. Keep raw bytes accessible. |

For Read, topic devices, auth jwt and payload {}, the expected 19 bytes appear in §2.31. The sender writes the low byte of each JavaScript UTF-16 code unit. Use an explicit single-byte compatibility setting for the example and warn on lossy characters. Never assume UTF-8 for this existing gateway. For UTF-8 layouts compute lengths after encoding. Reject overflow beyond 65535 bytes and truncated fields. Preserve unknown enum values numerically. Filter received records by method, status and topic. Repeated topics can be unsolicited events, so never claim a unique reply correlation without a protocol identifier.

**Fixture note.** The supplied decoder starts the auth slice at its length prefix. Read it from position + 2 through position + 2 + authLength (exclusive). Advance by 2 + authLength and then skip the separator. Verify the fixture yields jwt and {}. Test empty auth, variable topic lengths, non-JSON responses, unknown method, length overrun, missing separator and split WebSocket frames. Do not copy the sender's automatic reconnect behavior into the message layout. Reconnection is a separate policy and must not silently replay writes.

## 5. Rust architecture

Start with one Cargo package containing a library and thin desktop binary. Keep UI, file handling and networking separate so integration tests run without a display. Commit Cargo.lock. Use stable Rust and document the tested toolchain. Pin dependencies after verifying actual APIs and feature flags.

| Module | Owns | Rules |
| --- | --- | --- |
| desktop | Process-wide window registry, command routing, Global list and per-window UI state | Prototype with egui and eframe using the glow backend. Measure on all platforms before committing to the renderer. Virtualize lists and repaint only on input or events. |
| document | Original bytes, source revision, node handles, edit operations, undo and save | Separate Postman, OpenAPI and socket adapters. Use validated JSON token ranges for precise patches. serde_json RawValue can defer decoding, but reserializing a typed struct cannot guarantee minimal diffs. |
| request | Drafts, variable resolution, auth and immutable send plans | Pure transformations. Keep the source template separate from secrets and expanded values. Return field-specific diagnostics. |
| transport | HTTP client pool, RAM-only collection cookie jars, WS sessions, cancellation and timeouts | Tokio, rustls and tokio-tungstenite. Retain reqwest only if the §2.27 metadata prototype succeeds. Stream data off the UI thread. Bound concurrent requests and socket count. |
| storage | OS preferences, local session state, opt-in OS credential storage and temporary bodies | Restore session state lazily under §2.18, including temporary requests and the latest response per HTTP tab. Keep temporary directory membership out of Global. No database or file conversion required to open a collection. |
| updates | One launch check per process, shared manual refresh and release notices | Work asynchronously after first interaction is possible. Keep transport and verification independent of collection TLS and credentials. See §2.36. |
| test_support | Loopback HTTP, TLS and WebSocket servers and generated fixtures | Development only. Tests require no public endpoints or credentials. |

**Document identity and disk writes.** Keep the process-wide document handle stable across atomic file replacement. Track the on-disk revision separately from that handle and from the in-memory edit generation. For save-on-send, dispatch the request snapshot even when the file is temporarily unavailable. For cross-file moves and deletion use the rollback behavior in §§2.13 and 2.16. Never overwrite an external revision based on a stale save completion. Apply UI changes to the revision they belong to. Keep file operations serial per document while requests remain independent.

**Data flow.** Opening produces a revision and a lightweight index. Selecting a collection request attaches the view to its shared draft, creating it on first use. Send freezes a snapshot, resolves runtime values and creates a job identified by tab and generation. For file-backed requests, Send schedules the collection save independently under §2.4 and §2.5. Route save results to the shared document even if the initiating tab closes. Discard stale events after cancellation, resending or closing a tab. Do not retain the resolved request for undo.

Use one shared runtime, initially two workers. Use bounded command and event channels with a byte budget. Coalesce progress events to at most 20 per second and wake the UI when data arrives. Never enqueue full response bodies for rendering. Use preview handles and virtualized rows. Cap active HTTP jobs at eight and sockets at four initially. Show queued jobs. Preserve completion/error messages under load. Keep parsing, large diffs, file operations and JSON formatting off the GUI thread.

**Local data.** The release check in §2.36 is the only automatic application-originated internet request on startup. No telemetry, connectivity probes, remote fonts or accounts. Treat imported files as untrusted data. Do not execute scripts, render active HTML, load external images, or read arbitrary local files from request templates. Apply §§2.23–2.24 to prompted answers. Persist them only through the OS credential manager after explicit opt-in. Redact credentials in logs, crash reports, queries and authorization headers. Apply §§2.25–2.26 to Cookie and Set-Cookie. Do not silently remove literals already present in a source document. Preserve session data referenced by §2.18. Clean up unreferenced temporary files safely after closing or replacing the session.

## 6. Performance targets and measurement

These proposed budgets need validation on real hardware. Record a baseline with a working text editor and file dialog before investing in UI polish. Investigate missed targets and document the cause before revising a budget.

| Release build scenario | Target |
| --- | --- |
| Empty app, 10 seconds after first paint | Aim for ≤ 30 MiB private memory, investigate above 50 MiB. Under 0.5% of one CPU core averaged over 60 idle seconds. |
| Warm launch to first editable URL | Median ≤ 300 ms and p95 ≤ 600 ms over 20 launches. Report cold launch separately. |
| 1,000 requests in 50 folders, 2 MiB fixture | Searchable within 500 ms and ≤ 15 MiB additional steady memory over idle. |
| 100 MiB uncompressed loopback download | ≤ 16 MiB additional peak private memory over the ready tab. Saved body hash matches the server’s fixture. |
| 100 WebSocket messages/s of 1 KiB for 10 minutes | Enforce history caps. After warm-up, growth from minute 2 to minute 10 ≤ 5 MiB. No unreported dropped messages. |
| Cancel or switch tabs under load | Visible response within 100 ms at p95. No synchronous wait for network shutdown. |

Record commit, CPU, OS, GPU/driver, display scale, renderer and fixture size. Use a fixed 1280 × 800 window. Compare like-for-like per OS. Report Windows private working set, Linux private clean plus private dirty from smaps_rollup and macOS physical footprint with their actual labels. Also capture RSS or working set and any helper processes. These metrics differ across systems. Track regressions against the same machine and retain raw samples. Use release builds outside a debugger. Do not extrapolate one platform’s figures to another.

Keep at most 512 KiB per HTTP preview with a shared 8 MiB preview cache. Format small JSON on demand, with an output limit. Page large content from disk. Avoid eagerly allocating strings per line or cloning the source document per tab. Bound undo by bytes and operations. Profile the renderer, fonts, TLS setup and file parser separately before optimizing.

## 7. Build order and exit criteria

Each milestone ends with a runnable desktop build, relevant automated tests, a short manual check and a record of what was actually measured. Deliver the first two milestones before adding scope outside the requested protocols.

| Milestone | Deliverable | Evidence required to move on |
| --- | --- | --- |
| M0 · Native shell | Open to GET, edit URL, Send, Cancel, show status, time and bounded body. | Exercise a local success, a 404 and a delayed response. Measure first paint, idle memory and CPU. Verify clipboard, keyboard and scaling. Demonstrate the TLS metadata path in §2.27. |
| M1 · The file test | Open a real v2.1 file, browse nested folders, edit an existing header and automatically save the collection in place on Send. | No-op and single-edit byte comparisons pass, scripts survive, external edits with a dirty draft cause a conflict, a failed save preserves the original and shows Not saved, and the edited request reaches the server even while saving stalls. |
| M1b · Sidebar and windows | Implement Global, local discovery, Add to Global, missing-file handling and all five launch commands. | Pass the scenarios in §2.1 through §2.7, including simultaneous directory launches, shared edits and modified tab prompts. |
| M2 · Everyday HTTP | Create and organize requests, collection settings tabs, both editor layouts, all body modes, the native response viewer, CBOR and Postman binary export, variables, auth, collection cookies, mTLS, TLS diagnostics, PQ indicators, experimental MTC inspection, streaming, Logbook and HAR export. | Pass §§2.8–2.30 and round-trip new collections through an independent reader. Test repeated parameters, uploads, certificate rejection, redaction, redirects, cancellation and 100 MiB streaming. |
| M3 · WebSockets | Implement §§2.31–2.33 reconnection, message triggers, mixed collections, cookie-authenticated upgrades, reusable messages, Raw WebSocket, Socket.IO and the Custom Binary designer. | Pass §§2.32–2.33 scenarios plus WS and WSS echo, ping, fragmentation, failed handshake, oversized message and soak tests. HTTP remains usable concurrently. |
| M4 · OpenAPI | Read and write JSON and YAML under §2.34. Resolve local references, run operations, save variants, export clean and convert to Postman. | Match equivalent 3.0, 3.1 and 3.2 fixtures on the wire. Test cycles, blocked remote references, path encoding, auth, isolated extension edits and preservation of contract bytes. |
| M5 · Distribution | Build every artifact in §2.36 and add the automatic and manual update checks. | Verify each target natively, complete the §2.36 update matrix and show offline usability. Deliver the memory report, license inventory, corresponding source per §2.35, checksums and compatibility matrix. Sign where credentials are available. |

**Implementation sequence within M2.** Keep each increment runnable and measurable. M2 is the largest milestone. Build and verify it in the following slices before integrating the WebSocket and OpenAPI adapters.

| Slice | User outcome | Key evidence |
| --- | --- | --- |
| M2a | Organize files, folders and request drafts across windows | Rollback on a failed move, deletion or external conflict. Test both initial save paths and name hints. |
| M2b | Restore the session and work with the main editor | Cold and warm measurements, offline restore and bounded lazy response memory. |
| M2c | Send authenticated requests, manage variables and cookies | Ask on use, credential service unavailable, no cross-file cookie leakage, clean restart. |
| M2d | Debug TLS and mTLS with real handshake metadata | Compare full, resumed and pooled connections, PQ indicators and local MTC recognition. Show unsupported evidence explicitly. |
| M2e | Work with all body modes, streamed data and native previews | Byte-exact CBOR and Hex, file export, incorrect MIME type, bounded download and native HTML handling. |
| M2f | Inspect and export a recorded session | Window-specific logging, redaction, clear while pending, HAR export and empty logs after restart. |

Run smoke checks for newly supported features on every available desktop platform as each milestone lands. Cross-feature scenarios are due when their dependencies are implemented. For example, M1b uses HTTP to verify an uninterrupted window switch, then M3 adds the active socket case. Do not mark an unrun platform or a future cross-feature case as passed.

**Release boundary.** Defer a JavaScript sandbox, collection runner, cloud sync, collaboration, AI, plugins, embedded Git, OAuth 1.0 and 2.0 flows, AWS Signature, NTLM, Hawk, gRPC and load testing. Preserve unsupported data. Clearly document any request behavior the app cannot reproduce. The principal release risk is accidental corruption of users’ collections.

## 8. First Codex task

Open the project root in VS Code. This prompt starts the first implementation session. The handoff bundle also includes it as CODEX_START.md.

```text
Build PacketKite, an open-source native Rust desktop client for HTTP and WebSockets.
Read DESIGN.md and any repository instructions first. Inspect existing work and preserve it.
Implement M0 and M1 as a working end-to-end slice, then stop for review.
Include the complete GPLv3 text in LICENSE and set license = "GPL-3.0-only"
in Cargo.toml as specified in §2.35. Preserve third-party notices.

Start with a runnable graphical GET client, a cancellable loopback test server and
a bounded response preview. Measure a release build as soon as the GUI is usable.
Then open Postman Collection v2.1 JSON directly, show nested folders, select a GET,
edit a header and auto-save the entire collection on Send. Reuse the manual Save path.
Dispatch independently of disk I/O. Show a persistent Not saved warning on failure.
Test that retrying a save never resends a request.
Skip clean writes and omit draft recovery. Include dirty state,
a conflict check and a clear message when an unsupported feature prevents sending.
Prototype retrieval of TLS metadata from the connection that actually served the
request. Record any limits in the HTTP adapter. Do not build the full TLS viewer yet.
Use a temporary copy of fixtures/postman/roundtrip.json if supplied. Keep the
fixture intact. Otherwise provide a fixture with unknown fields, scripts, disabled
entries and a saved example. Use a loopback server and a synthetic header value.
Prove a no-op save is byte-identical and a one-value edit changes only that token.
Do not implement persistence by serializing a simplified request model over the source.
Keep the UI responsive. No browser runtime or external test endpoints. The production
update check belongs to M5. Use fake transports in tests and no live feed in M0 or M1.

Run cargo fmt --all -- --check, cargo clippy --all-targets -- -D warnings,
cargo test --locked and cargo build --release --locked. Include Cargo.lock in the
project files. Add build and run instructions, test fixtures and a manual smoke checklist.
Report what works, commands run, results, untested platforms, unmeasured targets and
open issues. Stop after M1.
Do not start M1b, publish a release or provision external services.
```

## 9. Engineering references

- [Postman collection export](https://learning.postman.com/docs/getting-started/importing-and-exporting/exporting-data) and [v2.1 JSON schema](https://schema.postman.com/collection/json/v2.1.0/draft-07/collection.json). These define the initial interchange target.
- [Postman WebSocket saving](https://learning.postman.com/docs/use/send-requests/protocols/websocket/save-websocket-requests) and [RFC 6455](https://www.rfc-editor.org/rfc/rfc6455.html). The mixed collection extension is a PacketKite design choice.
- OpenAPI [3.0.4](https://spec.openapis.org/oas/v3.0.4.html), [3.1.2](https://spec.openapis.org/oas/v3.1.2.html) and [current specification](https://spec.openapis.org/oas/latest.html). Record feature coverage per version.
- [eframe renderers](https://docs.rs/eframe/latest/eframe/), [egui virtualized scrolling](https://docs.rs/egui/latest/egui/containers/scroll_area/struct.ScrollArea.html), [serde_json RawValue](https://docs.rs/serde_json/latest/serde_json/value/struct.RawValue.html), [reqwest streaming](https://docs.rs/reqwest/latest/reqwest/struct.Response.html) and [WebSocket limits](https://docs.rs/tungstenite/latest/tungstenite/protocol/struct.WebSocketConfig.html).
- TLS diagnostics references checked 18 December 2026: [rustls ClientConnection](https://docs.rs/rustls/latest/rustls/client/struct.ClientConnection.html), [rustls hybrid groups](https://docs.rs/rustls/latest/rustls/manual/_05_defaults/index.html), [reqwest TlsInfo](https://docs.rs/reqwest/latest/reqwest/tls/struct.TlsInfo.html) and [RFC 8446](https://www.rfc-editor.org/rfc/rfc8446.html).
- MTC implementation status: [rustls issue 3079](https://github.com/rustls/rustls/issues/3079), [IETF draft status](https://datatracker.ietf.org/doc/draft-ietf-plants-merkle-tree-certs/) and [Let's Encrypt staging](https://community.letsencrypt.org/t/merkle-tree-certificates-in-staging/254759). Recheck the draft and backend at implementation time.
- [Socket.IO protocol](https://socket.io/docs/v4/socket-io-protocol/) and [Engine.IO protocol](https://socket.io/docs/v4/engine-io-protocol/) for the WebSocket-only Socket.IO adapter.
- [GNU GPL version 3](https://www.gnu.org/licenses/gpl-3.0.html) and [SPDX GPL-3.0-only](https://spdx.org/licenses/GPL-3.0-only.html) for application licensing and distribution.
- Update design references: [Semantic Versioning 2.0.0](https://semver.org/spec/v2.0.0.html) for comparison and [The Update Framework](https://theupdateframework.github.io/specification/latest/) for metadata verification and rollback threat modelling. No TUF implementation is assumed.
