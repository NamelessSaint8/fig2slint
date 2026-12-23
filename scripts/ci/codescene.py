#!/usr/bin/env python3
"""Enforce whole-tree Code Health and compare scores across revisions."""
import argparse
import subprocess
import sys

from codescene_absolute import absolute
from codescene_common import VERSION, run
from codescene_delta import delta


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
