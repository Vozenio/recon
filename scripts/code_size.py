#!/usr/bin/env python3
"""Count Rust source lines, estimating test blocks separately from implementation."""

import argparse
import json
import re
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
CATEGORIES = ("total", "test", "snapshot", "implementation")


def count_source(path):
    lines = path.read_text(encoding="utf-8").splitlines()
    tests = set()
    if "tests" in path.relative_to(ROOT).parts or path.name == "tests.rs":
        tests.update(range(len(lines)))
    else:
        index = 0
        while index < len(lines):
            if re.match(r"^\s*#\[cfg\(test\)\]", lines[index]):
                start = index
                indent = len(lines[index]) - len(lines[index].lstrip())
                end = index + 1
                while end < len(lines) and (
                    lines[end].lstrip().startswith("#[") or not lines[end].strip()
                ):
                    end += 1
                while end < len(lines) and "{" not in lines[end] and not lines[end].rstrip().endswith(";"):
                    end += 1
                if end < len(lines) and "{" in lines[end]:
                    end += 1
                    while end < len(lines) and not re.match(r"^" + " " * indent + r"}[;,]?\s*$", lines[end]):
                        end += 1
                if end < len(lines):
                    tests.update(range(start, end + 1))
                    index = end
            index += 1
    snapshot = len(lines) if "dev" in path.relative_to(ROOT).parts else 0
    return dict(zip(CATEGORIES, (len(lines), len(tests), snapshot, len(lines) - len(tests) - snapshot)))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--save-baseline", type=Path)
    parser.add_argument("--baseline", type=Path)
    args = parser.parse_args()
    files = {str(path.relative_to(ROOT)): count_source(path) for path in sorted((ROOT / "src").rglob("*.rs"))}
    result = {"files": files, "totals": {key: sum(count[key] for count in files.values()) for key in CATEGORIES}}
    if args.save_baseline:
        args.save_baseline.parent.mkdir(parents=True, exist_ok=True)
        args.save_baseline.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print(f"Rust files: {len(files)}; test classification is an estimate based on rustfmt block indentation.")
    previous = json.loads(args.baseline.read_text(encoding="utf-8")) if args.baseline else None
    for key, value in result["totals"].items():
        delta = f" ({value - previous['totals'][key]:+d})" if previous else ""
        print(f"{key}: {value}{delta}")
    if previous:
        for path in sorted(files.keys() | previous["files"].keys()):
            before = previous["files"].get(path, {}).get("implementation", 0)
            after = files.get(path, {}).get("implementation", 0)
            if after != before:
                print(f"{after - before:+6d} implementation {path}")


if __name__ == "__main__":
    main()
