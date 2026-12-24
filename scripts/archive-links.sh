#!/usr/bin/env bash
# Usage: archive-links.sh <folder> <base-url>
# In the Markdown files of a release folder, turns each relative link to a
# file that is not in the folder into a link under <base-url>.
set -euo pipefail
folder="$1" base="$2"
for md in "$folder"/*.md; do
  { grep -oE '\]\([^)#: ]+' "$md" || true; } | sed 's/^](//' | sort -u | while read -r link; do
    [ -e "$folder/$link" ] && continue
    escaped="$(printf '%s' "$link" | sed 's/[.[\*^$|]/\\&/g')"
    sed "s|](${escaped}\([)#]\)|](${base}/${link}\1|g" "$md" > "$md.tmp"
    mv "$md.tmp" "$md"
  done
done
