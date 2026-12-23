"""Revision comparison using CLI findings and before/after scores."""
import json

from codescene_common import git_names, is_source, review, run, score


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
        original = next(entries)
        destination = next(entries) if status.startswith(("R", "C")) else original
        if destination in names and is_source(original):
            renamed[destination] = original
    return renamed


def check_unstaged(paths):
    unstaged = git_names("diff", "--name-only", "-z", "--")
    if set(unstaged).intersection(paths):
        raise ValueError("Stage the complete source changes before comparing scores")


def compare_scores(baseline, head, paths):
    if head is None:
        check_unstaged(paths)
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

