#!/usr/bin/env python3
"""Check registered Rust files and maintained documentation/design references."""

import re
import sys
from pathlib import Path
from urllib.parse import unquote, urlsplit


ROOT = Path(__file__).resolve().parents[1]
SOURCE_REFERENCE = re.compile(r"(?<![\w/])(src/[A-Za-z0-9_/.-]+\.rs)\b")
MARKDOWN_LINK = re.compile(r"!?\[[^\]]*\]\(([^)]+)\)")
MODULE = re.compile(
    r'^((?:#\[[^\n]*\]\s*)*)(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;',
    re.MULTILINE,
)


def registered_sources(errors):
    pending = [ROOT / "src/main.rs"]
    visited = set()
    while pending:
        source = pending.pop()
        if source in visited:
            continue
        visited.add(source)
        for attributes, name in MODULE.findall(source.read_text(encoding="utf-8")):
            explicit = re.search(r'#\[path\s*=\s*"([^"]+)"\]', attributes)
            if explicit:
                candidates = [source.parent / explicit.group(1)]
            else:
                base = source.parent if source.name in {"main.rs", "mod.rs"} else source.with_suffix("")
                candidates = [base / f"{name}.rs", base / name / "mod.rs"]
            found = [path for path in candidates if path.is_file()]
            if len(found) != 1:
                errors.add(f"{source.relative_to(ROOT)}: module {name} has {len(found)} file entries")
            else:
                pending.append(found[0])
    for source in sorted((ROOT / "src").rglob("*.rs")):
        if source not in visited:
            errors.add(f"{source.relative_to(ROOT)}: unregistered source file")
    return len(visited)


def check_link(document, reference, errors):
    reference = reference.strip()
    if reference.startswith("<") and reference.endswith(">"):
        reference = reference[1:-1]
    parsed = urlsplit(reference)
    if parsed.scheme or parsed.netloc or not parsed.path:
        return
    target = unquote(parsed.path)
    resolved = ROOT / target.lstrip("/") if target.startswith("/") else document.parent / target
    if not resolved.exists():
        errors.add(f"{document.relative_to(ROOT)}: missing link {reference}")


def main():
    errors = set()
    sources = registered_sources(errors)
    documents = [ROOT / name for name in ("README.md", "AGENTS.md", "CHANGELOG.md")]
    for document in documents:
        text = document.read_text(encoding="utf-8")
        for reference in SOURCE_REFERENCE.findall(text):
            if not (ROOT / reference).is_file():
                errors.add(f"{document.relative_to(ROOT)}: missing source {reference}")
        for reference in MARKDOWN_LINK.findall(text):
            check_link(document, reference, errors)
    if errors:
        print("\n".join(sorted(errors)), file=sys.stderr)
        return 1
    print(f"Checked {sources} registered Rust files and {len(documents)} documents; all references resolve.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
