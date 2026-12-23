#!/usr/bin/env python3
"""Build a portable ZIP and write its SHA-256 sidecar."""
import argparse
import hashlib
import zipfile
from pathlib import Path


def bundle(archive, files):
    archive.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(archive, mode="x", compression=zipfile.ZIP_DEFLATED) as output:
        for source, destination in files:
            output.write(source, Path(archive.stem) / destination)
    checksum = archive.with_name(archive.name + ".sha256")
    with archive.open("rb") as stream:
        checksum.write_text(f"{hashlib.file_digest(stream, 'sha256').hexdigest()}  {archive.name}\n")


def payload_files(options):
    files = [(Path("docs/distribution.md"), "INSTALL.md"), (options.sbom, "fig2slint.cdx.json")]
    if options.binary:
        files.append((options.binary, options.binary.name))
    else:
        files.extend(plugin_files(options.plugin))
    return files


def plugin_files(directory):
    fixed = [(directory / name, name) for name in ("figcraft-plugin.json", "fig2slint_plugin.wasm")]
    resources = sorted((directory / "assets").rglob("*"))
    return fixed + [(file, file.relative_to(directory)) for file in resources if file.is_file()]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    payload = parser.add_mutually_exclusive_group(required=True)
    payload.add_argument("--binary", type=Path)
    payload.add_argument("--plugin", type=Path)
    parser.add_argument("--sbom", type=Path, required=True)
    options = parser.parse_args()
    files = payload_files(options)
    bundle(options.archive, files)


if __name__ == "__main__":
    main()
