#!/usr/bin/env python3
"""Enforce whole-tree scores and compare CodeScene's results across revisions."""
import argparse
from decimal import Decimal
import json
import os
from pathlib import Path, PurePosixPath
import subprocess
import sys
import time
from urllib.request import Request, urlopen

MINIMUM = Decimal("9.75")
TARGET = Decimal("10.0")
VERSION = "1.0.67 (2901d618cbb00bcc500cf96f6106db9cfada3edd)"
SUPPORTED = set(
    "cls tgr trigger brs bs c h cs cc cpp ipp cxx hh hpp hxx clj cljs cljc "
    "dart ex exs erl go groovy sj java js mjs kt m mm php pl pm ps1 psm1 psd1 "
    "py pyi efx emx jsx tsx rb rs scala swift tcl ts vb vue".split()
)
GENERATED = {"examples/workspace/build.rs", "examples/workspace/src/main.rs"}
PROJECT_URL = "https://api.codescene.io/v2/projects/89645/analyses/latest"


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
    return run("git", *arguments).decode().rstrip("\0").split("\0")


def review(paths):
    if not paths:
        return {}
    if any("\n" in path or "\r" in path for path in paths):
        raise ValueError("CodeScene review cannot accept line breaks in file paths")
    data = ("\n".join(paths) + "\n").encode()
    report = run("cs", "review", "--fail-fast", "--output-format", "jsonl", "--file-list", "-", data=data)
    rows = [json.loads(line, parse_float=Decimal) for line in report.splitlines()]
    results = {row["path"]: row for row in rows}
    if len(rows) != len(paths) or set(results) != set(paths):
        raise ValueError(f"CodeScene review did not return exactly the requested files: {set(paths) ^ set(results)}")
    return results


def score(raw, name):
    if isinstance(raw, bool) or not isinstance(raw, (int, Decimal)):
        raise ValueError(f"CodeScene did not return a numeric score for {name}")
    if not (Decimal(1) <= raw <= TARGET):
        raise ValueError(f"CodeScene returned an invalid score for {name}: {raw}")
    return raw


def verify_files(rows):
    failures = []
    for path, row in rows.items():
        value = score(row["score"], path)
        if value > MINIMUM:
            continue
        findings = ", ".join(sorted({finding["category"] for finding in row["review"]}))
        failures.append(f"{path}: {value} ({findings})")
    return failures


def cloud_report(revision):
    deadline = time.monotonic() + 240
    request = Request(PROJECT_URL, headers={"Authorization": "Bearer " + os.environ["CS_ACCESS_TOKEN"]})
    while True:
        with urlopen(request, timeout=25) as response:
            report = json.load(response, parse_float=Decimal)
        revisions = {repository["revision"] for repository in report["analysis_repo_revisions"]}
        if revisions == {revision}:
            return report["high_level_metrics"]["code_health_weighted_average_current"]
        if time.monotonic() >= deadline:
            raise ValueError(f"CodeScene project analysis did not reach {revision}: {sorted(revisions)}")
        time.sleep(10)


def repository_minimum(rows):
    if not rows:
        raise ValueError("CodeScene found no first-party sources")
    return min(score(row["score"], path) for path, row in rows.items())


def absolute(revision):
    names = [path for path in git_names("ls-files", "-z") if is_source(path)]
    rows = review(names)
    failures = verify_files(rows)
    floor = repository_minimum(rows)
    print(f"Repository CodeScene score floor: {floor}; target {TARGET}; {len(rows)} scoreable files")
    if revision:
        current = score(cloud_report(revision), "repository CodeScene Cloud metric")
        print(f"CodeScene Cloud project average at {revision}: {current}")
        if current <= MINIMUM:
            failures.append(f"Repository CodeScene Cloud average {current} must exceed {MINIMUM}")
    if failures:
        raise ValueError("\n".join(failures))


def delta_metadata(document, expected):
    metadata = document["metadata"]
    actual = metadata["checked-file-count"]
    if actual != expected or metadata["code-health-eligible-file-count"] != actual:
        raise ValueError(f"CodeScene delta checked {actual} of {expected} expected files")
    allowed = {"no-issues-found"} if expected else {"no-issues-found", "no-files-modified"}
    if metadata["status"] not in allowed or document["results"]:
        raise ValueError(f"CodeScene delta reported {metadata['status']}: {document['results']}")


def changed_paths(baseline, head):
    args = ("--cached",) if head is None else (baseline, head)
    modified = git_names("diff", *args, "--name-only", "--no-renames", "--diff-filter=ACMRT", "-z", "--")
    return [path for path in modified if is_source(path)]


def earlier_paths(baseline, head, names):
    args = ("--cached",) if head is None else (baseline, head)
    entries = iter(git_names("diff", *args, "--name-status", "--find-renames", "--diff-filter=CMRT", "-z", "--"))
    renamed = {}
    for status in entries:
        if not status:
            continue
        original = next(entries)
        destination = next(entries) if status.startswith(("R", "C")) else original
        if destination in names and is_source(original):
            renamed[destination] = original
    return renamed


def compare_scores(baseline, head, paths):
    if head is None:
        unstaged = git_names("diff", "--name-only", "-z", "--")
        if set(unstaged) & set(paths):
            raise ValueError("Stage the complete source changes before comparing scores")
    earlier = earlier_paths(baseline, head, paths)
    prior = review(sorted({f"{baseline}:./{path}" for path in earlier.values()}))
    current_paths = {path: path if head is None else f"{head}:./{path}" for path in earlier}
    current = review(list(current_paths.values()))
    for path, original in earlier.items():
        previous = score(prior[f"{baseline}:./{original}"]["score"], original)
        after = score(current[current_paths[path]]["score"], path)
        if after < previous:
            raise ValueError(f"{path} regressed from {previous} to {after}")


def delta(baseline, head):
    paths = changed_paths(baseline, head)
    comparison = ("--staged",) if head is None else (baseline, head)
    if paths:
        filters = ("--file-list", "-", "--null")
        data = ("\0".join(paths) + "\0").encode()
    else:
        filters = ("--file", "__fig2slint_no_scorable_change__")
        data = None
    report = run("cs", "delta", "--error-on-warnings", "--output-format", "json", "--include-metadata",
                 *filters, *comparison, data=data)
    delta_metadata(json.loads(report), len(paths))
    compare_scores(baseline, head, paths)
    print(f"CodeScene delta verified {len(paths)} changed files")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    jobs = parser.add_subparsers(dest="job", required=True)
    thresholds = jobs.add_parser("absolute")
    thresholds.add_argument("--cloud-revision")
    change = jobs.add_parser("delta")
    change.add_argument("--base", default="HEAD")
    change.add_argument("--head")
    options = parser.parse_args()
    if VERSION not in run("cs", "version").decode():
        raise ValueError(f"Expected CodeScene {VERSION}")
    if options.job == "absolute":
        absolute(options.cloud_revision)
    else:
        delta(options.base, options.head)


if __name__ == "__main__":
    try:
        main()
    except subprocess.CalledProcessError as error:
        print(error.stdout.decode(errors="replace"), file=sys.stderr)
        print(error.stderr.decode(errors="replace"), file=sys.stderr)
        raise SystemExit(error.returncode) from error
