"""Revision comparison using CLI findings and before/after scores."""
import json

from codescene_common import earlier_sources, staged_changes, source_changes, review, run, score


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


def compare_scores(baseline, head, earlier):
    prior_paths = {path: f"{baseline}:./{former}" for path, former in earlier.items()}
    current_paths = {path: f"{head}:./{path}" if head else path for path in earlier}
    paths = sorted(set(prior_paths.values()) | set(current_paths.values()))
    rows = review(paths)
    for path, original in earlier.items():
        previous = score(rows[prior_paths[path]]["score"], original)
        after = score(rows[current_paths[path]]["score"], path)
        if after < previous:
            raise ValueError(f"{path} regressed from {previous} to {after}")


def delta(baseline, head):
    if head is None:
        baseline = "HEAD"
        comparison = ("--staged",)
        paths = staged_changes()
    else:
        comparison = (baseline, head)
        paths = source_changes(comparison)
    if paths:
        filters = ("--file-list", "-", "--null")
        data = ("\0".join(paths) + "\0").encode()
    else:
        filters = ("--file", "__fig2slint_no_scorable_change__")
        data = None
    report = run("cs", "delta", "--error-on-warnings", "--output-format", "json", "--include-metadata",
                 *filters, *comparison, data=data)
    delta_metadata(json.loads(report), len(paths))
    compare_scores(baseline, head, earlier_sources(paths))
    print(f"CodeScene delta verified {len(paths)} changed files")
