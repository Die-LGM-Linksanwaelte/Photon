#!/usr/bin/env bash
# release-label.sh <pull request>
# Prints patch, minor, major or none. Fails unless exactly one release label is set.
# Asks GitHub, because the labels in the event are outdated when a run is repeated.
set -euo pipefail

labels="$(gh api "repos/$GITHUB_REPOSITORY/issues/$1/labels?per_page=100" --jq '.[].name')"
mapfile -t found < <(sed -nE 's/^release:(patch|minor|major|none)$/\1/p' <<< "$labels")

if [[ "${#found[@]}" -ne 1 ]]; then
  echo "::error::Set exactly one label: release:patch, release:minor, release:major or release:none (found ${#found[@]})." >&2
  exit 1
fi
echo "${found[0]}"
