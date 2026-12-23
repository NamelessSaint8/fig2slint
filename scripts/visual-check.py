#!/usr/bin/env python3
"""Compare a FigCraft screen and its Slint preview at three real layout sizes."""
import argparse
import json
import os
from pathlib import Path
import subprocess


ROOT = Path(__file__).resolve().parents[1]


def run(args):
    return subprocess.run([str(arg) for arg in args], text=True, capture_output=True, check=True).stdout


def check(options):
    out = options.output.resolve()
    out.mkdir(parents=True, exist_ok=True)
    project = out / "project"
    cli = options.fig2slint.resolve()
    figcraft = options.figcraft_cli
    fixture = ROOT / "fixtures/workspace.figcraft"
    exported = json.loads(run([cli, "--json", "export", fixture, "--output", project]))
    results = []
    for screen in exported["screens"]:
        base_w, base_h = screen["width"], screen["height"]
        for scale in (0.80, 1, 1.25):
            width, height = round(base_w * scale), round(base_h * scale)
            stem = f'{screen["label"].lower()}-{width}x{height}'
            if scale == 1:
                design = fixture
            else:
                source_id = int(screen["source"])
                script = out / f"{stem}-resize.json"
                script.write_text(json.dumps([{"command": "node.set", "params": {
                    "ids": [source_id], "props": {"width": width, "height": height},
                }}]))
                design = out / f"{stem}.figcraft"
                run([figcraft, "run", script, "--in", fixture, "--out", design, "--no-system-fonts"])
            reference = out / f"{stem}-figcraft.png"
            actual = out / f"{stem}-slint.png"
            run([figcraft, "export", "--no-system-fonts", "--node", screen["source"], "-o", reference, design])
            run([cli, "render", project / screen["file"], "--component", screen["preview"],
                 "--width", width, "--height", height, "-o", actual])
            comparison = json.loads(run([cli, "compare", reference, actual]))
            comparison["screen"] = screen["label"]
            results.append(comparison)
    (out / "report.json").write_text(json.dumps(results, indent=2) + "\n")
    for row in results:
        print(f'{row["screen"]:10} {row["width"]:4}×{row["height"]:<4} '
              f' mean error {row["mean_absolute_error"]:.3%}'
              f'  changed pixels {row["changed_fraction"]:.2%}')
    return results


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--figcraft-cli", default=os.environ.get("FIGCRAFT_CLI", "/Applications/FigCraft.app/Contents/MacOS/figcraft-cli"))
    parser.add_argument("--fig2slint", type=Path, default=ROOT / "target/debug/fig2slint")
    parser.add_argument("--max-mean-error", type=float, default=None,
                        help="fail if a capture exceeds this normalized error")
    parser.add_argument("output", type=Path)
    options = parser.parse_args()
    try:
        results = check(options)
    except subprocess.CalledProcessError as error:
        raise SystemExit(error.stderr + error.stdout)
    if options.max_mean_error is not None and any(r["mean_absolute_error"] > options.max_mean_error for r in results):
        raise SystemExit("A capture exceeded the configured mean error limit")
