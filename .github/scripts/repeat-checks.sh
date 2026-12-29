#!/usr/bin/env bash
# Repeats the parts of pr.yml that depend on the release label.
# Needs GH_TOKEN, HEAD_SHA and READY ('true' if exactly one release label is set).
set -euo pipefail

runs="repos/$GITHUB_REPOSITORY/actions/workflows/pr.yml/runs?event=pull_request&head_sha=$HEAD_SHA"
for _ in {1..12}; do
  IFS=' ' read -r run status < <(gh api "$runs" --jq '.workflow_runs[0] | "\(.id // "") \(.status)"')
  [[ "$status" != "completed" ]] || break
  sleep 5
done
if [[ "$status" != "completed" ]]; then
  echo "The checks are still running and will look at the label themselves."
  exit 0
fi

jobs="$(gh api --paginate "repos/$GITHUB_REPOSITORY/actions/runs/$run/jobs?filter=latest&per_page=100" \
  --jq '.jobs[] | "\(.id)\t\(.name)\t\(.conclusion)"')"
# Empty if nothing was built. Jobs like Android may be skipped on purpose.
builds="$(awk -F'\t' '$2 ~ /^Build \// && $3 != "skipped" { result = (result == "failure" || $3 != "success") ? "failure" : "success" }
  END { print result }' <<< "$jobs")"
IFS=$'\t' read -r gate _ gate_result < <(grep -F $'\tAll builds green\t' <<< "$jobs")
if [[ "$READY" == "true" ]]; then wanted=success; else wanted=failure; fi

if [[ -z "$builds" && "$READY" == "true" ]]; then
  echo "Nothing was built yet, starting run $run again."
  gh api --method POST "repos/$GITHUB_REPOSITORY/actions/runs/$run/rerun"
elif [[ "$builds" == "success" && "$wanted" != "$gate_result" ]]; then
  echo "The builds are fine, only repeating the final check."
  gh api --method POST "repos/$GITHUB_REPOSITORY/actions/jobs/$gate/rerun"
else
  echo "Nothing to repeat."
fi
