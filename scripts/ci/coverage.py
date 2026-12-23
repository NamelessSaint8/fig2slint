#!/usr/bin/env python3
"""Assert at least 90% instrumented line coverage in the Rust conversion crates."""
import json
import sys
from pathlib import Path

CRATES = ("core", "figcraft", "codegen", "assets")


def is_conversion_source(path):
    return any(path.is_relative_to(Path.cwd() / "crates" / crate / "src") for crate in CRATES)


def conversion_files():
    return {
        path
        for crate in CRATES
        for path in (Path.cwd() / "crates" / crate / "src").rglob("*.rs")
    }


def verified_lines(report):
    source = {Path(file["filename"]).resolve(): file["summary"]["lines"] for file in report["data"][0]["files"]}
    missing = conversion_files() - source.keys()
    if missing:
        raise SystemExit(f"Missing LLVM coverage results: {sorted(map(str, missing))}")
    return [value for path, value in source.items() if is_conversion_source(path)]


def verify(report):
    lines = verified_lines(report)
    total = sum(item["count"] for item in lines)
    covered = sum(item["covered"] for item in lines)
    if total == 0:
        raise SystemExit("No instrumented conversion lines")
    print(f"Conversion line coverage: {covered}/{total} ({covered / total:.2%}); required: 90%")
    if covered * 10 < total * 9:
        raise SystemExit("Rust conversion coverage is below 90%")


if __name__ == "__main__":
    verify(json.loads(Path(sys.argv[1]).read_text()))
