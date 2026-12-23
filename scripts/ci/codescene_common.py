"""File inventory and machine-readable CodeScene CLI contract."""
import json
import subprocess
from decimal import Decimal
from pathlib import PurePosixPath

MINIMUM = Decimal("9.75")
TARGET = Decimal("10.0")
VERSION = "1.0.67 (2901d618cbb00bcc500cf96f6106db9cfada3edd)"
SUPPORTED = set(
    "cls tgr trigger brs bs c h cs cc cpp ipp cxx hh hpp hxx clj cljs cljc "
    "dart ex exs erl go groovy sj java js mjs kt m mm php pl pm ps1 psm1 psd1 "
    "py pyi efx emx jsx tsx rb rs scala swift tcl ts vb vue".split()
)
GENERATED = {"examples/workspace/build.rs", "examples/workspace/src/main.rs"}


def run(*arguments, data=None):
    return subprocess.run(arguments, input=data, capture_output=True, check=True).stdout


def is_source(name):
    path = PurePosixPath(name)
    return (
        path.suffix[1:] in SUPPORTED
        and name not in GENERATED
        and not name.startswith("examples/workspace/ui/generated/")
    )


def git_names(*arguments):
    return run("git", *arguments).decode().split("\0")[:-1]


def source_changes(comparison):
    changes = {}
    entries = iter(git_names("diff", *comparison, "--name-status", "--find-renames", "--diff-filter=ACMRT", "-z", "--"))
    for status in entries:
        original = next(entries)
        destination = next(entries) if status.startswith(("R", "C")) else original
        changes[destination] = "" if status == "A" else original
    return {path: former for path, former in changes.items() if is_source(path)}


def earlier_sources(changes):
    return {path: former for path, former in changes.items() if is_source(former)}


def staged_changes():
    paths = source_changes(("--cached",))
    unstaged = git_names("diff", "--name-only", "-z", "--")
    if set(unstaged).intersection(paths):
        raise ValueError("Stage the complete source changes before comparing scores")
    return paths


def review(paths):
    if any(path.startswith("-") for path in paths):
        raise ValueError("CodeScene review paths cannot begin with an option")
    results = {}
    for index in range(0, len(paths), 32):
        batch = paths[index:index + 32]
        rows = review_batch(batch)
        check_review(batch, rows)
        results.update((row["path"], row) for row in rows)
    return results


def review_batch(batch):
    # CLI 1.0.67's single-file reviewer supports JSON and errors in JSONL mode.
    if len(batch) == 1:
        report = run("cs", "review", "--output-format", "json", *batch)
        return [json.loads(report, parse_float=Decimal)]
    report = run("cs", "review", "--output-format", "jsonl", *batch)
    return [json.loads(line, parse_float=Decimal) for line in report.splitlines()]


def check_review(paths, rows):
    actual = {row["path"] for row in rows}
    if actual != set(paths):
        raise ValueError(f"CodeScene review paths did not match: {set(paths) ^ actual}")
    if len(rows) != len(paths):
        raise ValueError("CodeScene review returned duplicate results")


def score(raw, name):
    if isinstance(raw, bool) or not isinstance(raw, (int, Decimal)):
        raise TypeError(f"CodeScene did not return a numeric score for {name}")
    if not (Decimal(1) <= raw <= TARGET):
        raise ValueError(f"CodeScene returned an invalid score for {name}: {raw}")
    return raw
