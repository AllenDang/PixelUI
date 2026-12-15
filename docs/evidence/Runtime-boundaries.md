# Runtime boundary fixes after the `deebe4d` and `a10fa82` reviews

## Layout and input

- Frame layout places a base sheet/dialog before its scrolled content, then uses that content to position dependent overlays. Input owners are checked after dependent geometry is arranged. Changes to a split request layout independently of pixel damage, including a divider with no currently visible pixels.
- Runtime layout registrations are checked against the outer measured layout and the other geometry owners before a frame applies placements. Removed content does not block an otherwise valid reflow. The diagnostic CPU host suspends input and presentation after a failed arrangement until a valid resize succeeds. An invalid scale or extent rejected before arrangement does not discard the live frame.
- Ordinary callbacks, AccessKit actions and frame preparation reconcile retained input owners. A revoked custom capture delivers `CaptureLost` without an extra input; stale built-in presses are cleared too. IME ownership is reconciled at each AX focus change and distinguishes a leave/return to the same node from continuous focus. Content-only table updates preserve a live resize gesture. The experimental X11 host delivers callbacks between a synthesized pointer move and its button/scroll event.

## Desktop transactions

- `TextClipboard::publish_text` distinguishes a synchronous success from a pending Wayland selection. A managed cut edits only after an acknowledgement, and only if the same field still owns focus at the same focus generation, revision and selection. A superseding clipboard command or window blur abandons the cut. A sync callback without a matching selection offer rejects the publication; a plain `write_text` success does not confirm an asynchronous publication.
- The ordinary Wayland host correlates guest keyboard/button events with host input and checks the seat, surface generation, focus and selection of that event. It does not read a newer offer or use a later serial when the original input cannot be attributed or Wayland has retired its offer. This is a fail-closed behavior, not a promise to retrieve text from an already retired offer. The guest queue preserves the transfer service on `WouldBlock`; a broken transport still tears down normally.
- A parented picker future lives with its window and is polled by the ordinary event loop. Other windows continue routing events. Completion is delivered once to the originating window; dropping the window drops its pending result. Play out file-drop delivery and enqueue the protocol completion before the picker starts. The private Linux shell chooser remains an experiment; this does not turn it into the ordinary asynchronous path.

## Verification scope

The review's three red cases are regressions in `src/desktop/layout_tests/regressions.rs` and `src/desktop/delivery/tests/capture.rs`. The AX/IME test drives the ordinary action handler without a platform window. The Linux socket peers use real Wayland client dispatch and file descriptors to check a mixed old/new offer batch, a confirmed selection and a rejected selection. The cross-window chooser test uses a manually delayed future. These are headless tests; they do not qualify a real compositor, IME, screen reader, or OS picker.

## Second-round fixes (`a10fa82` baseline)

- Linux and Windows run the ordinary parented picker on a worker holding the `Arc<Window>` and an owned display handle until the synchronous backend call returns. Removing a panel drops the receiver and suppresses late results; it does not pretend to cancel the platform chooser. AppKit still uses the main-thread async path. The lifetime test drops the receiver while a worker holds a parent sentinel; it does not run an OS picker.
- The ordinary Wayland host does not apply an acknowledged cut in a `window_event`. It pumps guest protocol events there, then settles ready cuts at the end of the host input batch. A later focus change, clipboard command, or editor revision/selection change can invalidate the deletion. Protocol tests require a matching selection echo and a live focused registration; queued publications settle by source without evicting the last confirmed source on failed writes. A real pipe verifies the confirmed source still supplies the original text. Pointer stamps enter the host event order at `wl_pointer.frame` (immediately only for protocol versions without frames); indistinguishable cross-seat button matches fail closed.
- Guest flush still treats `WouldBlock` as retryable. Before handing the shared display back to winit 0.30.13, the runner drains output with a writable poll and a 250 ms upper bound if blocked. The retry and timeout branches are tested with injected I/O outcomes. A persistent stall or broken connection remains an error; this does not qualify native latency under backpressure.
- Synchronous scroll and overlay operations use the same writer admission as frame reflow, before writing any geometry. Overlay descendants are arranged after their owning overlay, before placing any menu anchored to their new bounds. Regression tests check unchanged geometry and damage on rejected writes, and moving an anchored Popup while More and its focused row remain open. The diagnostic resize path retains window-focus notifications while layout is suspended and reconciles custom input owners once at frame completion. Tests cover focus gain, unchanged focus and blur during quarantine. Equal-geometry table-row replacement preserves the active column resize; a programmatic width override cancels it.

### Regression results

| Gate | Result |
|---|---|
| macOS arm64, locked all features, library/integration/examples | 319 passed (277 library, 24 Gallery); strict all-target Clippy passed |
| Linux x86-64, offline Rust 1.95 Docker, same suite | 327 passed (292 library, 24 Gallery, 13 Wayland unit/protocol tests included in library total) |
| MSVC x86-64 | Locked all-feature/all-target compile check; no execution |
| Ordinary and desktop-services-only configs | macOS and Linux compile; macOS Core Text Gallery/custom offscreen tests also passed |
| Independent API consumers | macOS and Linux locked checks/offscreen tests passed |
| `docs/api/pixelui.gbnf` | Unchanged: 98,034 bytes (270 bytes under 96 KiB); 879/902/842 compiler-derived entries; pinned validator accepted 13 and rejected 30; the same 13 accepted Rust sources lock-checked on macOS, Linux and MSVC, with authored compositions executed on macOS/Linux |
| Tooling | 38 Python tests; formatting and diff whitespace checks passed |

Logs: `target/round2-fixes/`. This round did not launch desktop windows, test a physical chooser or compositor, measure frame pacing, or qualify a native release.

### Focused independent review and Wayland follow-up

The independent reviewer passed shared layout-writer admission and diagnostic resize recovery and found a static counterexample in ordinary Wayland cut: seat A's cut was acknowledged, then A left before deletion. Seat B still focused the same window, so winit correctly did not emit a window blur. The historical receipt was still true when the cut settled. The same gap applied if the source was cancelled after acknowledgment.

The ordinary batch now checks the exact acknowledged source on the initiating seat at deletion time: the current registered surface generation, seat focus epoch, and echoed selection epoch must still match and the source must still be live. A historical success is deliberately not rewritten into a failure. The receipt check and editor focus/revision/selection checks all precede the edit.

`confirmed_cut_rechecks_the_initiating_seat_and_source_before_deleting` uses a two-seat socket peer and a real retained editor. It checks post-fence leave, leave/re-enter, source cancellation, selection clearing, and surface re-registration: all preserve text and revision. The unchanged-source control deletes once and undoes normally. Intentionally skipping the commit check makes the leave case delete text (`cut-focus-red.log`); the production path passes (`cut-focus-green.log` and `followup-linux-tests.log`).

Follow-up gates in `target/round2-fixes/followup-*.log`: Linux 328 tests (293 library), macOS 319 tests and strict Clippy, Windows MSVC compile-only; the three public API inventories and all 13 locked grammar consumers still pass. No native window, compositor, or physical qualification was run.
