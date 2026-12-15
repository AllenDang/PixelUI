# Runtime boundary fixes after the `deebe4d` review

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
