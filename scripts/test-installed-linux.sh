#!/usr/bin/env bash
# Run only on an isolated CI runner, after installing the generated DEB.
set -euo pipefail
app="$(command -v diff-ex)"
d=$(mktemp -d)
pid=
cleanup(){
  if [[ -n "$pid" ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi
  rm -rf "$d"
}
trap cleanup EXIT
export XDG_DATA_HOME="$d/data" XDG_CONFIG_HOME="$d/config" XDG_CACHE_HOME="$d/cache"
export WEBKIT_DISABLE_COMPOSITING_MODE=1
mkdir -p "$XDG_DATA_HOME" "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME" "$d/files"
printf 'left fixture\n' > "$d/files/left notes.txt"
printf 'right fixture\n' > "$d/files/right notes.txt"
printf '\000\001\002' > "$d/files/left.bin"
printf '\000\001\003' > "$d/files/right.bin"
printf '{"version":1,"tasks":[{"id":"fixture","kind":"text","left":"left notes.txt","right":"right notes.txt"}]}\n' > "$d/files/jobs.diffexbatch"
"$app" --compare -- "$d/files/left notes.txt" "$d/files/right notes.txt" > "$d/app.log" 2>&1 &
pid=$!
wait_state(){
  local mode="$1"
  for _ in $(seq 1 90); do
    if ! kill -0 "$pid" 2>/dev/null; then cat "$d/app.log"; return 1; fi
    if python3 - "$d" "$mode" <<'PY'
import json,pathlib,sys
root=pathlib.Path(sys.argv[1])
mode=sys.argv[2]
try:
 w=json.loads((root/'data/com.xzcode.diffex/workspace.json').read_text())
 sessions=w['sessions']
 assert any(s['kind']=='text' and s['left']['content']=='left fixture\n' and s['right']['content']=='right fixture\n' for s in sessions)
 if mode in ('binary','batch'):
  assert any(s['kind']=='binary' and s['assetSources']['left']['name']=='left.bin' and s['assetSources']['right']['name']=='right.bin' for s in sessions)
 if mode=='batch':
  b=next(s for s in sessions if s['kind']=='batch')
  assert b['batchItems'][0]['id']=='fixture'
  assert b['batchItems'][0]['left']==str(root/'files/left notes.txt')
  assert b['batchItems'][0]['right']==str(root/'files/right notes.txt')
except (OSError,KeyError,TypeError,StopIteration,AssertionError,ValueError):
 sys.exit(1)
PY
    then return 0; fi
    sleep 1
  done
  cat "$d/app.log"; echo "Timed out: $mode" >&2; return 1
}
wait_state text
# A second invocation from another working directory must forward paths
# into the first process, not replace its workspace.
(cd "$d/files"; timeout 25 "$app" --compare -- left.bin right.bin)
wait_state binary
(cd "$d/files"; timeout 25 "$app" jobs.diffexbatch)
wait_state batch
test "$(xdg-mime query filetype "$d/files/jobs.diffexbatch")" = "application/vnd.xzcode.diffex.batch+json"
echo 'Installed DEB: text open, second-instance binary comparison, manifest association and relative paths passed.'
