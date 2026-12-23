"""Revision comparison using CLI findings and before/after scores."""
import json

from codescene_common import git_names, is_source, review, run, score


def finding_regressions(results):
    improvements = {"fixed", "improved", "unchanged"}
    findings = ((item["name"], finding) for item in results for finding in item["findings"])
    for path, finding in findings:
        decisions = {change["change-type"] for change in [finding, *finding["change-details"]]}
        if decisions - improvements:
            yield f"{path}: {finding['category']}"


def check_findings(status, results, expected):
    supported = {
        ("no-files-modified", False, False),
        ("no-issues-found", False, False),
        ("no-issues-found", False, True),
        ("issues-found", True, True),
    }
    if (status, bool(results), bool(expected)) not in supported:
        raise ValueError(f"CodeScene delta status disagrees with its findings: {status}")
    regressions = list(finding_regressions(results))
    if regressions:
        raise ValueError(f"CodeScene delta reported regressions: {', '.join(regressions)}")


def delta_metadata(document, expected):
    metadata = document["metadata"]
    counts = (metadata["checked-file-count"], metadata["code-health-eligible-file-count"])
    if counts != (expected, expected):
        raise ValueError(f"CodeScene delta counts {counts} did not cover {expected} files")
    results = document["results"]
    if not isinstance(results, list):
        raise ValueError("CodeScene delta results must be a list")
    check_findings(metadata["status"], results, expected)


def source_changes(comparison):
    changes = {}
    entries = iter(git_names("diff", *comparison, "--name-status", "--find-renames", "--diff-filter=ACMRT", "-z", "--"))
    for status in entries:
        original = next(entries)
        destination = next(entries) if status.startswith(("R", "C")) else original
        changes[destination] = None if status == "A" else original
    return {path: former for path, former in changes.items() if is_source(path)}


def earlier_sources(changes):
    return {path: former for path, former in changes.items() if former is not None and is_source(former)}


def check_unstaged(paths):
    unstaged = git_names("diff", "--name-only", "-z", "--")
    if set(unstaged).intersection(paths):
        raise ValueError("Stage the complete source changes before comparing scores")


def compare_scores(baseline, head, earlier):
    prior = review(sorted({f"{baseline}:./{path}" for path in earlier.values()}))
    current_paths = {path: f"{head}:./{path}" if head else path for path in earlier}
    current = review(list(current_paths.values()))
    for path, original in earlier.items():
        previous = score(prior[f"{baseline}:./{original}"]["score"], original)
        after = score(current[current_paths[path]]["score"], path)
        if after < previous:
            raise ValueError(f"{path} regressed from {previous} to {after}")


def delta(baseline, head):
    git_comparison = (baseline, head) if head else ("--cached", baseline)
    cs_comparison = (baseline, head) if head else ("--staged",)
    paths = source_changes(git_comparison)
    if head is None:
        check_unstaged(paths)
    if paths:
        filters = ("--file-list", "-", "--null")
        data = ("\0".join(paths) + "\0").encode()
    else:
        filters = ("--file", "__fig2slint_no_scorable_change__")
        data = None
    report = run("cs", "delta", "--error-on-warnings", "--output-format", "json", "--include-metadata",
                 *filters, *cs_comparison, data=data)
    delta_metadata(json.loads(report), len(paths))
    compare_scores(baseline, head, earlier_sources(paths))
    print(f"CodeScene delta verified {len(paths)} changed files")
