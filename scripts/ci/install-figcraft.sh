#!/bin/sh
set -eu
destination=${1:?Pass an installation directory}
archive=$(mktemp)
trap 'rm -f "$archive"' EXIT
name=figcraft-0.21.0-linux-x86_64.tar.gz
url="https://github.com/storytold/figcraft/releases/download/v0.21.0/$name"
curl --fail --silent --show-error --location --retry 3 --output "$archive" "$url"
printf '%s  %s\n' 89efe1ee3cfdd1db99afe319428045041509a1dec1e64addcdd3e06662e567b7 "$archive" | sha256sum -c -
mkdir -p "$destination"
tar -xzf "$archive" -C "$destination"
cli="$destination/figcraft-0.21.0-linux-x86_64/bin/figcraft-cli"
test -x "$cli"
"$cli" --version
printf 'FIGCRAFT_CLI=%s\n' "$cli" >> "${GITHUB_ENV:?Requires a GitHub Actions runner}"
