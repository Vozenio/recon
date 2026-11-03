#!/usr/bin/env python3
"""Deterministic design-rule lint for feature views.

Mechanically enforces the hard rules from AGENTS.md so an agent (or a
person) cannot silently drift away from the design system: colours, cursors, radii and
font sizes in `src/app/` must come from theme and typography tokens, never raw values.

This is a guard, not a formatter: it only flags high-confidence raw-value patterns, so it
has no false positives on legitimate token-derived code (e.g. making a theme colour opaque
with `Rgba { a: 1.0, ..theme.grouped() }`). A documented exception annotates its own line
with `// design-lint: allow <reason>`; nothing is allow-listed by path.

Scope: `src/app/**` excluding `src/app/tests/`, and the test module at the foot of each
file (everything after the first `#[cfg(test)]`), which is not product UI.
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
APP = ROOT / "src/app"

ALLOW = "design-lint: allow"

# (rule, compiled pattern, message). Each pattern is a raw-value construction the design
# system forbids in feature views; the fix is named in the message.
RULES = [
    (
        "raw-colour",
        re.compile(r"\brgba?\(0x"),
        "raw colour literal — use a `theme.*` token, not rgb(0x…)/rgba(0x…)",
    ),
    (
        "raw-cursor",
        re.compile(r"\.cursor\(\s*(?:gpui_kit::)?CursorStyle::"),
        "hardcoded cursor — use `ui::action_cursor(enabled)` (or the text/resize/grab helpers)",
    ),
    (
        "raw-radius",
        re.compile(r"\.rounded[a-z_]*\(\s*px\("),
        "raw corner radius — use a `theme.radius_*` token, not rounded(px(…))",
    ),
    (
        "raw-font-size",
        re.compile(r"\btext_size\(\s*px\("),
        "raw font size — scale from `typography.*`, not text_size(px(…))",
    ),
]


def violations():
    for source in sorted(APP.rglob("*.rs")):
        if "/tests/" in source.as_posix():
            continue
        lines = source.read_text(encoding="utf-8").splitlines()
        previous = ""
        for number, line in enumerate(lines, start=1):
            # The test module at the foot of the file is not product UI.
            if "#[cfg(test)]" in line:
                break
            code = line.strip()
            if code.startswith("//"):
                previous = line
                continue
            suppressed = ALLOW in line or ALLOW in previous
            for rule, pattern, message in RULES:
                if pattern.search(line) and not suppressed:
                    yield f"{source.relative_to(ROOT)}:{number}: {rule}: {message}"
            previous = line


def main():
    found = sorted(violations())
    if found:
        print("\n".join(found), file=sys.stderr)
        print(
            f"\n{len(found)} design-rule violation(s). "
            f"Fix them, or annotate a documented exception with `// {ALLOW} <reason>`.",
            file=sys.stderr,
        )
        return 1
    scanned = sum(1 for _ in APP.rglob("*.rs") if "/tests/" not in _.as_posix())
    print(f"Checked {scanned} feature-view files; colours, cursors, radii and font sizes use tokens.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
