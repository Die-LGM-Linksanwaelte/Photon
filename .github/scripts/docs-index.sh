#!/usr/bin/env bash
# docs-index.sh <directory>
# Creates the start page for the output of cargo doc, which has none if there are several crates.
set -euo pipefail

version="$(.github/scripts/version.sh current)"
cd "$1"
# Cargo leaves this file behind, other users may not read it.
rm -f .lock index.html

crates=""
for page in */index.html; do
  [[ -f "$page" ]] || { echo "::error::There are no docs in $1." >&2; exit 1; }
  name="${page%/index.html}"
  crates+="    <li><a href=\"$page\">$name</a></li>"$'\n'
done

cat > index.html <<HTML
<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>PHOTON docs</title>
  <style>
    :root { color-scheme: light dark; }
    body { font: 1.1rem/1.6 system-ui, sans-serif; max-width: 40rem; margin: 3rem auto; padding: 0 1rem; }
    ul { padding: 0; list-style: none; }
    li a { display: block; margin: .5rem 0; padding: .6rem 1rem; border: 1px solid #8886; border-radius: .5rem; }
  </style>
</head>
<body>
  <h1>PHOTON docs</h1>
  <p>Rust documentation of the main branch, version $version.
    <a href="https://github.com/Die-LGM-Linksanwaelte/Photon">Source code on GitHub</a></p>
  <ul>
$crates  </ul>
</body>
</html>
HTML
echo "Start page links to:"
printf '%s' "$crates" | sed -E 's/<[^>]*>//g'
