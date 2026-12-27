#!/bin/bash
# Opens files with the built app the way Finder does: packaging/test-macos.sh "Hajjaj Sheets.app" shots
# It changes the current user's settings: meant for a throwaway machine.
set -euo pipefail
app=$1 shots=$2
settings="$HOME/Library/Application Support/hajjaj-sheets/settings.json"
mkdir -p "$shots" "$(dirname "$settings")"
echo '{"no_auto_update": true}' > "$settings"
t=$(mktemp -d)
for f in first second third; do printf 'Item,Qty\n%s,12\n' $f > "$t/$f.csv"; done
opened() { # the app lists a file as recent once it is open
    for _ in $(seq 40); do grep -q "$1.csv" "$settings" && { echo "ok: $2"; return; }; sleep 1; done
    screencapture -x "$shots/failed.png" || true
    echo "FAILED: $2"; exit 1
}
open -a "$PWD/$app" "$t/first.csv";       opened first "launching the app with a file"
sleep 3; screencapture -x "$shots/opened.png" || true
open -a "$PWD/$app" "$t/second.csv";      opened second "opening another file while it runs"
open -n -a "$PWD/$app" --args "$t/third.csv"; opened third "a file on the command line"
sleep 3; screencapture -x "$shots/three.png" || true
n=$(pgrep -x hajjaj-sheets | wc -l)
[ "$n" -eq 3 ] || { echo "FAILED: expected 3 windows, found $n"; exit 1; }
pkill -x hajjaj-sheets
