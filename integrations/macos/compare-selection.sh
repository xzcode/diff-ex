#!/bin/sh
# In Automator Quick Action, receive files/folders in Finder and choose
# "Pass input: as arguments" in Run Shell Script. Paste this script.
set -eu
app="/Applications/Diff EX.app/Contents/MacOS/diff-ex"
if [ ! -x "$app" ]; then
  app="$HOME/Applications/Diff EX.app/Contents/MacOS/diff-ex"
fi
if [ ! -x "$app" ]; then
  printf '%s\n' 'Diff EX was not found in Applications.' >&2
  exit 1
fi
[ "$#" -gt 0 ] || exit 0
# The running instance receives the selected paths; no shell interpolation.
"$app" --compare -- "$@" >/dev/null 2>&1 &
