#!/usr/bin/env bash
# Refresh python/app/ (the Python side: app.py, helpers/, generators, images)
# from the Streamlit repository. Only git-tracked files are copied. Corrections
# made only in python/app are kept: they are merged with the new version.
#   scripts/sync_python.sh [path/to/mace-md-gui]
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SRC="${1:-$HERE/../mace-md-gui}"
DST="$HERE/python/app"
mkdir -p "$DST"
cd "$SRC"
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
FILES=$(git ls-files app.py phonon_calculator.py LICENSE CITATION.cff helpers requirements requirements.txt images | grep -vE '_back\.py$')
OLD=$(cut -d' ' -f1 "$DST/SOURCE_COMMIT" 2>/dev/null || true)
bad=
while read -r f; do
  case "$f" in *.py|*.txt) ;; *) continue ;; esac
  [ -n "$OLD" ] && [ -f "$DST/$f" ] && git show "$OLD:$f" > "$T/old" 2>/dev/null || continue
  cmp -s "$T/old" "$DST/$f" && continue
  mkdir -p "$T/new/$(dirname "$f")"
  git merge-file -p -L "python/app" -L "before" -L "new" "$DST/$f" "$T/old" "$f" > "$T/new/$f" || bad="$bad $f"
  echo "merged: $f"
done <<< "$FILES"
if [ -n "$bad" ]; then
  mkdir -p "$HERE/python/conflicts"; for f in $bad; do cp "$T/new/$f" "$HERE/python/conflicts/"; done
  echo "Nothing was changed. The same lines were changed on both sides in:$bad" >&2
  echo "See the marked places (<<<<<<<) in python/conflicts." >&2; exit 1
fi
rsync -a --files-from=- ./ "$DST/" <<< "$FILES"
[ -d "$T/new" ] && cp -r "$T/new/." "$DST/"
git log -1 --format='%h %cs %s' > "$DST/SOURCE_COMMIT"
echo "python/app <- $SRC ($(cat "$DST/SOURCE_COMMIT"))"
