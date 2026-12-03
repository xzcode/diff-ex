#!/usr/bin/env bash
# Test the signed application archive on an isolated macOS Actions runner.
set -euo pipefail
test "$GITHUB_ACTIONS" = true
package_dir="$1"
data="$HOME/Library/Application Support/com.xzcode.diffex"
test ! -e "$data" || { echo "Refusing to touch existing workspace: $data" >&2; exit 1; }
d=$(mktemp -d)
pid=
cleanup(){
  if [[ -n "$pid" ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi
  rm -rf "$d"
}
trap cleanup EXIT
zip=$(find "$package_dir" -name 'EX-Diff-macos-universal.zip' -type f -print -quit)
test -n "$zip"
ditto -x -k "$zip" "$d"
app="$d/EX Diff.app"
exe="$app/Contents/MacOS/diff-ex"
test -x "$exe"
codesign --verify --deep --strict "$app"
archs=$(lipo -archs "$exe")
echo "Application architectures: $archs"
case " $archs " in *" arm64 "*) ;; *) echo 'arm64 slice missing' >&2; exit 1;; esac
case " $archs " in *" x86_64 "*) ;; *) echo 'x86_64 slice missing' >&2; exit 1;; esac
python3 - "$app/Contents/Info.plist" <<'PY'
import plistlib,sys
p=plistlib.load(open(sys.argv[1],'rb'))
assert 'diffexbatch' in repr(p.get('CFBundleDocumentTypes',[]))+repr(p.get('UTExportedTypeDeclarations',[])), 'Manifest association missing'
PY
mkdir "$d/files"
printf 'left fixture\n' > "$d/files/left notes.txt"
printf 'right fixture\n' > "$d/files/right notes.txt"
printf '\000\001\002' > "$d/files/left.bin"
printf '\000\001\003' > "$d/files/right.bin"
printf '{"version":1,"tasks":[{"id":"fixture","kind":"text","left":"left notes.txt","right":"right notes.txt"}]}\n' > "$d/files/jobs.diffexbatch"
"$exe" --compare -- "$d/files/left notes.txt" "$d/files/right notes.txt" > "$d/app.log" 2>&1 &
pid=$!
wait_state(){
  local mode="$1"
  for _ in $(seq 1 100); do
    if ! kill -0 "$pid" 2>/dev/null; then cat "$d/app.log"; return 1; fi
    if python3 - "$d" "$data/workspace.json" "$mode" <<'PY'
import json,pathlib,sys
root=pathlib.Path(sys.argv[1]).resolve()
mode=sys.argv[3]
try:
 sessions=json.loads(pathlib.Path(sys.argv[2]).read_text())['sessions']
 assert any(s['kind']=='text' and s['left']['content']=='left fixture\n' and s['right']['content']=='right fixture\n' for s in sessions)
 if mode in ('binary','batch'):
  assert any(s['kind']=='binary' and s['assetSources']['left']['name']=='left.bin' and s['assetSources']['right']['name']=='right.bin' for s in sessions)
 if mode=='batch':
  b=next(s for s in sessions if s['kind']=='batch')
  assert b['batchItems'][0]['id']=='fixture'
  assert pathlib.Path(b['batchItems'][0]['left']).resolve()==root/'files/left notes.txt'
  assert pathlib.Path(b['batchItems'][0]['right']).resolve()==root/'files/right notes.txt'
except (OSError,KeyError,TypeError,StopIteration,AssertionError,ValueError):
 sys.exit(1)
PY
    then echo "Installed macOS app: $mode passed"; return 0; fi
    sleep 1
  done
  cat "$d/app.log"; echo "Timed out: $mode" >&2; return 1
}
wait_state text
(cd "$d/files"; python3 - "$exe" <<'PY'
import subprocess,sys
subprocess.run([sys.argv[1],'--compare','--','left.bin','right.bin'],check=True,timeout=25)
PY
)
wait_state binary
# Use LaunchServices to send a real macOS file-open event.
open -a "$app" "$d/files/jobs.diffexbatch"
wait_state batch
echo 'macOS application archive: signature, universal binary, launch, forwarded paths, and manifest open passed.'
