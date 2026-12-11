#!/usr/bin/env bash
# Prints the release notes for a tag: that version's section of CHANGELOG.md.
#
#   packaging/release-notes.sh v0.2.0 > notes.md
#
# Fails, printing nothing, unless the tag is `v` plus a semantic version, the
# version equals the workspace version in Cargo.toml, and CHANGELOG.md has a
# non-empty section for it. A release candidate (`v0.2.0-rc.1`) is checked
# against, and takes its notes from, the version it is a candidate for.
set -euo pipefail

tag="${1:?usage: release-notes.sh <tag>}"
root="$(cd "$(dirname "$0")/.." && pwd)"

if [[ ! "$tag" =~ ^v([0-9]+\.[0-9]+\.[0-9]+)(-rc\.[0-9]+)?$ ]]; then
    echo "error: '$tag' is not vMAJOR.MINOR.PATCH or vMAJOR.MINOR.PATCH-rc.N" >&2
    exit 1
fi
version="${BASH_REMATCH[1]}"

cargo_version="$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml")"
if [[ "$cargo_version" != "$version" ]]; then
    echo "error: tag $tag names version $version, and Cargo.toml says '$cargo_version'" >&2
    exit 1
fi

notes="$(awk -v v="$version" '
    /^## \[/ { printing = (index($0, "## [" v "]") == 1); next }
    /^\[[^]]+\]: / { next }
    printing { print }
' "$root/CHANGELOG.md")"
if [[ -z "${notes//[[:space:]]/}" ]]; then
    echo "error: CHANGELOG.md has no section '## [$version]', or it is empty" >&2
    exit 1
fi
printf '%s\n' "$notes"
