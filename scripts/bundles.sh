#!/bin/bash
# Build source and NAS archives from allowlisted files only.
set -euo pipefail
cd "$(dirname "$0")/.."
version="$(cat VERSION)"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
grep -Fxq "version = \"$version\"" Server/Cargo.toml
mkdir -p release
work=$(mktemp -d "$PWD/.package.XXXXXX")
trap 'rm -rf "$work"' EXIT
shared=(README.md VERSION Dockerfile .dockerignore compose.yaml compose.build.yaml nginx.conf.example
        Server/Cargo.toml Server/Cargo.lock Server/src scripts/check-server.py)
for kind in NAS Source; do
    files=("${shared[@]}")
    if [[ "$kind" == Source ]]; then
        [[ -f Package.swift ]] || continue
        files+=(Package.swift Sources Resources Tests .gitignore .github/workflows scripts/release.sh scripts/bundles.sh)
    fi
    zipname="Chronometria-$kind-$version.zip"
    zip -q -r "$work/$zipname" "${files[@]}" -x '*.DS_Store' '*/__pycache__/*' '*.pyc'
    (cd "$work" && unzip -tq "$zipname" && shasum -a 256 "$zipname" > "$zipname.sha256")
    mv "$work/$zipname" "$work/$zipname.sha256" release/
done
