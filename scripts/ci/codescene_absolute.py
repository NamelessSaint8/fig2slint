"""Absolute file and repository Code Health policy."""
import json
import os
import time
from decimal import Decimal
from urllib.request import Request, urlopen

from codescene_common import MINIMUM, TARGET, git_names, is_source, review, score

PROJECT_URL = "https://api.codescene.io/v2/projects/89645/analyses/latest"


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


