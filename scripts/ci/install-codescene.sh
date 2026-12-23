#!/bin/sh
set -eu
destination=${1:?Pass an installation directory}
archive=$(mktemp)
trap 'rm -f "$archive"' EXIT
revision=2901d618cbb00bcc500cf96f6106db9cfada3edd
url="https://downloads.codescene.io/enterprise/cli/cs-linux-amd64-$revision.zip"
curl --fail --silent --show-error --location --retry 3 --output "$archive" "$url"
printf '%s  %s\n' 398b4aa36dca8e79712e6191da53c8c4ffbc421dcc2658d65dbe7b5e00fa7224 "$archive" | sha256sum -c -
mkdir -p "$destination"
unzip -q "$archive" -d "$destination"
chmod +x "$destination/cs"
"$destination/cs" version
