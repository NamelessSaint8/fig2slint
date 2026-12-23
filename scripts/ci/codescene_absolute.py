"""Absolute file and repository Code Health policy."""
import json
import os
import time
from decimal import Decimal
from urllib.request import Request, urlopen

from codescene_common import MINIMUM, TARGET, git_names, is_source, review, score

PROJECT_URL = "https://api.codescene.io/v2/projects/89645"


def threshold_failures(rows):
    failures = []
    for path, row in rows.items():
        try:
            value = score(row["score"], path)
        except (KeyError, ValueError, TypeError) as error:
            failures.append(f"{path}: score unavailable ({error})")
            continue
        if value <= MINIMUM:
            failures.append(f"{path}: {value} ({findings_summary(row['review'])})")
    return failures


def findings_summary(findings):
    groups = []
    for finding in findings:
        titles = ", ".join(item["title"] for item in finding.get("functions", []))
        groups.append(f"{finding['category']} [{titles}]" if titles else finding["category"])
    return "; ".join(groups)


def cloud_request(path, method="GET"):
    headers = {"Authorization": "Bearer " + os.environ["CS_ACCESS_TOKEN"]}
    request = Request(PROJECT_URL + path, headers=headers, method=method)
    with urlopen(request, timeout=25) as response:
        return json.load(response, parse_float=Decimal)


def project_revisions(report):
    return {repository["revision"] for repository in report["analysis_repo_revisions"]}


def wait_for_cloud_revision(revision):
    trigger = cloud_request("/run-analysis", "POST")
    if trigger["ok"] != "analysis-scheduled":
        raise ValueError("CodeScene Cloud rejected the project analysis request")
    print("CodeScene Cloud queued a project analysis", flush=True)
    deadline = time.monotonic() + 240
    while True:
        report = cloud_request("/analyses/latest")
        revisions = project_revisions(report)
        if revisions == {revision}:
            return report
        if time.monotonic() >= deadline:
            raise ValueError(f"CodeScene project analysis did not reach {revision}: {sorted(revisions)}")
        time.sleep(10)


def cloud_report(revision):
    report = cloud_request("/analyses/latest")
    if project_revisions(report) != {revision}:
        report = wait_for_cloud_revision(revision)
    return report["high_level_metrics"]["code_health_weighted_average_current"]


def repository_minimum(rows):
    if not rows:
        raise ValueError("CodeScene found no first-party sources")
    return min(score(row["score"], path) for path, row in rows.items())


def absolute(revision):
    names = [path for path in git_names("ls-files", "-z") if is_source(path)]
    rows = review(names)
    failures = threshold_failures(rows)
    for reason in failures:
        print(reason, flush=True)
    floor = repository_minimum(rows)
    print(f"Repository CodeScene score floor: {floor}; target {TARGET}; {len(rows)} scoreable files", flush=True)
    if revision:
        current = score(cloud_report(revision), "repository CodeScene Cloud metric")
        print(f"CodeScene Cloud project average at {revision}: {current}")
        if current <= MINIMUM:
            failures.append(f"Repository CodeScene Cloud average {current} must exceed {MINIMUM}")
    if failures:
        raise ValueError(f"{len(failures)} Code Health thresholds failed")
