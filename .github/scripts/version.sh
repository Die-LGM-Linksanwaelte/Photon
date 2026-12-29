#!/usr/bin/env bash
# Reads and sets the PHOTON version.
#
#   version.sh current [commit]           print the version in common/Cargo.toml
#   version.sh next patch|minor|major     print the version after the highest vX.Y.Z tag
#   version.sh set X.Y.Z                  write the version into every crate
set -euo pipefail

case "${1:-}" in
  current)
    if [[ -n "${2:-}" ]]; then git show "$2:common/Cargo.toml"; else cat common/Cargo.toml; fi \
      | sed -n 's/^version = "\([^"]*\)".*/\1/p' | sed -n 1p
    ;;
  next)
    latest="$(git tag --list 'v*' | sed -nE 's/^v([0-9]+\.[0-9]+\.[0-9]+)$/\1/p' | sort -t. -k1,1n -k2,2n -k3,3n | tail -n 1)"
    IFS=. read -r major minor patch <<< "${latest:-0.0.0}"
    case "${2:-}" in
      patch) echo "$major.$minor.$((patch + 1))" ;;
      minor) echo "$major.$((minor + 1)).0" ;;
      major) echo "$((major + 1)).0.0" ;;
      *) echo "Usage: $0 next patch|minor|major" >&2; exit 2 ;;
    esac
    ;;
  set)
    [[ "${2:-}" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Invalid version: ${2:-}" >&2; exit 2; }
    for crate in common gui interface kernel launcher; do
      sed -i "0,/^version = \".*\"/s//version = \"$2\"/" "$crate/Cargo.toml"
    done
    ;;
  *)
    echo "Usage: $0 current [commit] | next patch|minor|major | set X.Y.Z" >&2
    exit 2
    ;;
esac
