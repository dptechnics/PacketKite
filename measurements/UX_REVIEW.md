# PacketKite desktop usability review

Windows x64, 30 December 2026. Local release build on an isolated desktop.
The review covers the everyday HTTP workflow and adjacent collection,
WebSocket, Logbook and session controls. It builds on the
[decision review](DESIGN_REVIEW.md) and the [earlier desktop checks](DESKTOP_VALIDATION.md).

## Findings and changes

| Workflow | Finding | Change |
| --- | --- | --- |
| Compose | Getting back to a long URL required pointer selection. | Ctrl+L selects the URL. Help lists keyboard shortcuts and menus show the associated keys. |
| Save | Saving a collection and downloading a response were easy to confuse. | Save explains its scope on hover. Send and download response prompts for a destination before sending. Save original explains that it saves received bytes. |
| Configure | Cookie and redirect settings were under Authorization. The body checkbox used a negative label. | Request Settings groups redirect, cookie and TLS controls. Use collection cookies and Send body express what the checked state does. |
| Resize | The selected request section reset when changing the split direction. Long collection paths could hide the request name. | The tab owns its section. Narrow panes use a section menu. The breadcrumb reserves space for the request name. The preferred split returns when space permits. |
| Inspect | Cookies and timing were missing from the response controls in §§2.21 and 2.30. | Separate views show the final response cookie metadata and two measured intervals. A restored preview reports the available total time. |
| Record | An unavailable HAR export gave no explanation. | Hover help explains when recording or a completed exchange is required. Clear log is disabled for an empty history. |
| Connect | Off was ambiguous beside a WebSocket header. Connection triggers were terse. | On includes the header. Hover help distinguishes first connection and recovery. The control-frame switch explains ping and pong. |

## Native validation

The temporary collection contained a scripted GET to a loopback listener.
The listener returned two Set-Cookie headers and a two-byte response.
The driver selected Cookies, request Settings and Timing, changed to
side by side, resized the window and opened the compact menu. One GET
reached the listener. The original source was byte-identical on exit.

- [Stacked at 1280 × 800](ux/cookies.png) shows cookie names and flags.
- [Side by side at 1014 × 681](ux/compact.png) shows the section menu and Timing.
- The narrower 824 × 561 trial used a stacked fallback. The full-width
  capture run measured 203.8 ms to a visible window, 10.066 MiB private
  working set at ready and 0.0 CPU seconds over two idle seconds. One
  launch is not a startup distribution.
- One to five windows measured 10,592,256, 15,556,608, 21,540,864,
  26,374,144 and 31,854,592 private working set bytes at each window
  creation. Launch forwarding elected one process. One window remained
  after closing the additional windows.
- WebSocket smoke sent the 19-byte fixture, answered ping, closed with
  code 1000 and made no unsolicited connection during the 1.5 s restart
  check. HTTP smoke returned 200/79 bytes, 404/82 bytes, 200/104857600
  bytes and the expected two-second timeout.

## Regression and privacy checks

Formatting, all-target Clippy with warnings denied and the locked software
release build passed. Software passed 167 tests and Glow passed 166, with
seven opt-in cases skipped per backend. Six production files passed the
offline checker. Regression tests exercise actual UI input, section
retention, URL replacement, query refresh, cookie value exclusion, timing
bounds and response identity across view changes.

Cookie names may be sensitive. Values are excluded from the new summary,
which is transient and bounded. The view describes headers received,
not storage decisions. Timing includes connection, redirects and processing
where applicable. It does not estimate separate DNS or TCP measurements.

This pass did not test a screen reader, physical high-DPI or multi-monitor
setups, other operating systems, external Postman or Socket.IO applications,
installation or live updates. The script warning follows the owner's
later direction on non-blocking Send. The design file remains unchanged.
