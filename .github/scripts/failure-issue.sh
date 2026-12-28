#!/usr/bin/env bash
# Keeps one GitHub issue per failing pull request or release.
#
#   failure-issue.sh open  "<title>"   create the issue, or comment on it if it is already open
#   failure-issue.sh close "<title>"   close it once everything is green again
#
# Needs GH_TOKEN, GH_REPO, RUN_ID, RUN_ATTEMPT, RUN_URL, PR_NUMBER and NOTIFY (a GitHub login).
set -euo pipefail

action="$1"
title="$2"
label="build-failure"

issue="$(gh issue list --state open --label "$label" --limit 200 --json number,title \
  | jq -r --arg title "$title" '[.[] | select(.title == $title)][0].number // empty')"

if [[ "$action" == "close" ]]; then
  if [[ -n "$issue" ]]; then
    gh issue close "$issue" --comment "Green again: $RUN_URL"
  fi
  exit 0
fi

body="$(mktemp)"
log="$(mktemp)"
{
  echo "Pull request: #$PR_NUMBER"
  echo "Run: $RUN_URL (attempt $RUN_ATTEMPT)"
  echo "cc @$NOTIFY"
} > "$body"

# The gate job only repeats the result of the builds.
gh api --paginate "repos/$GH_REPO/actions/runs/$RUN_ID/attempts/$RUN_ATTEMPT/jobs?per_page=100" \
  --jq '.jobs[] | select((.conclusion | IN("failure", "cancelled", "timed_out")) and .name != "All builds green")
        | [.id, .name, .html_url, ([.steps[] | select(.conclusion == "failure") | .name] | join(", "))] | join("\u001f")' |
while IFS=$'\x1f' read -r id name url steps; do
  {
    echo
    echo "## $name"
    if [[ -n "$steps" ]]; then
      echo "Failed step: **$steps** ([full log]($url))"
    else
      echo "No step failed: the job was cancelled, timed out or GitHub found no runner ([details]($url))."
    fi
    echo
  } >> "$body"
  [[ -n "$steps" ]] || continue

  if gh api "repos/$GH_REPO/actions/jobs/$id/logs" > "$log" < /dev/null; then
    {
      echo '~~~~text'
      # The 40 lines up to the first error, without timestamps and colours.
      sed -E -e 's/\r$//' -e 's/^\xEF\xBB\xBF//' -e 's/^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:.]+Z //' \
             -e 's/\x1b\[[0-9;]*[A-Za-z]//g' -e 's/~~~~/~~~/g' "$log" \
        | awk '!done { line[++n] = substr($0, 1, 300) } /^##\[error\]/ { done = 1 }
               END { for (i = (n > 40 ? n - 39 : 1); i <= n; i++) print line[i] }'
      echo '~~~~'
    } >> "$body"
  else
    echo "_The log could not be fetched, see the link above._" >> "$body"
  fi
done

if [[ -n "$issue" ]]; then
  gh issue comment "$issue" --body-file "$body"
else
  gh label create "$label" --color B60205 --description "A build or release failed" --force
  gh issue create --title "$title" --label "$label" --body-file "$body"
fi
