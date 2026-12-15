#!/usr/bin/env python3
"""Exercise actual AppKit accessibility objects under LLDB, never Rust test hooks."""

import re
import subprocess

from example_probes import PROBE_MANIFEST, ROOT

EXE = ROOT / "target/debug/widget_controls"


def main():
    subprocess.run(
        [
            "cargo",
            "build",
            "--locked",
            "--manifest-path",
            PROBE_MANIFEST,
            "--target-dir",
            ROOT / "target",
            "--features",
            "widgets,accessibility",
            "--bin",
            "widget_controls",
        ],
        cwd=ROOT,
        check=True,
    )
    desktop = (ROOT / "src/desktop.rs").read_text()
    line = next(
        i
        for i, s in enumerate(desktop.splitlines(), 1)
        if "let mut buffer = surface" in s
    )
    commands = [
        "settings set target.disable-aslr false",
        "b pixelui::desktop::Panel::present",
        "run",
        "expr -l objc++ -- @import AppKit",
        "expr -l objc++ -O -- NSWindow* $win = (NSWindow*)[[[NSApplication sharedApplication] windows] objectAtIndex:0]; [$win title]",
        "expr -l objc++ -- (void)[[NSApplication sharedApplication] activateIgnoringOtherApps:(BOOL)1]; (void)[$win makeKeyAndOrderFront:nil]",
        "expr -l objc++ -O -- NSView* $axview = (NSView*)[$win contentView]; [$axview accessibilityChildren]",
        "breakpoint disable 1",
        'breakpoint set -r "Widgets.*ax_project::h[0-9a-f]+$"',
        "continue",
        "breakpoint disable 2",
        f"b desktop.rs:{line}",
        # A single source line can resolve to several instructions. The first hit
        # is after update_if_active; use a temporary breakpoint for each frame.
        "breakpoint modify --one-shot true 3",
        "continue",
        'expr -l objc++ -O -- NSArray* $ax = (NSArray*)[[[$axview accessibilityChildren] objectAtIndex:0] accessibilityChildren]; [$ax valueForKey:@"accessibilityRole"]',
        'expr -l objc++ -O -- [$ax valueForKey:@"accessibilityTitle"]',
        'expr -l objc++ -O -- id $button = [$ax objectAtIndex:1]; id $check = [$ax objectAtIndex:2]; [NSString stringWithFormat:@"BEFORE=%@", (id)[$check accessibilityValue]]',
        "expr -l objc++ -- (BOOL)[$button accessibilityPerformPress]",
        "expr -l objc++ -- (BOOL)[$check accessibilityPerformPress]",
        "expr -l objc++ -- (void)[$button setAccessibilityFocused:(BOOL)1]",
        # The first stop was at this line's first instruction; skip its other
        # locations until the next frame, using the presentation entry first.
        "breakpoint set --one-shot true --name pixelui::desktop::Panel::present",
        "continue",
        f"breakpoint set -o true -f desktop.rs -l {line}",
        "continue",
        'expr -l objc++ -O -- [NSString stringWithFormat:@"AFTER=%@ FOCUSED=%d KEY=%d", (id)[$check accessibilityValue], (BOOL)[$button isAccessibilityFocused], (BOOL)[$win isKeyWindow]]',
        "frame variable self->model.scene.focus",
        "process kill",
    ]
    args = ["lldb", "-b"]
    for command in commands:
        args.extend(["-o", command])
    result = subprocess.run(
        [*args, "--", str(EXE)], cwd=ROOT, capture_output=True, text=True, timeout=35
    )
    output = result.stdout + result.stderr
    checks = [
        r"(?m)^pixelui — Widgets$",
        r"(?m)^AXButton,$",
        r"(?m)^AXCheckBox,$",
        r"(?m)^Action,$",
        r"(?m)^显示网格,$",
        r"(?m)^BEFORE=0$",
        r"(?m)^Activated$",
        r"(?m)^Checked\(true\)$",
        r"(?m)^AFTER=1 FOCUSED=([01]) KEY=\1$",
        # The Action button is the third inserted node in this single-window example.
        r"(?ms)^\(core::option::Option<pixelui::scene::NodeId>\) self->model\.scene\.focus = \{(?:(?!^\(lldb\)).)*__0 = \(__0 = 3\)",
    ]
    (ROOT / "target/appkit-accessibility.log").write_text(output, encoding="utf-8")
    if result.returncode or any(not re.search(check, output) for check in checks):
        raise SystemExit(output)
    print(
        "AppKit AX objects: named button invoked, check state changed 0→1, focus obeys native key status."
    )


if __name__ == "__main__":
    main()
