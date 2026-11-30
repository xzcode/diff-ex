#!/usr/bin/env bash
set -euo pipefail
cli="$(pwd)/target/debug/diff-ex-cli"
d=$(mktemp -d);trap 'rm -rf "$d"' EXIT
printf 'one\n' > "$d/a.txt";printf 'two\n' > "$d/b.txt"
"$cli" compare text "$d/a.txt" "$d/a.txt" --output "$d/equal.json"
set +e
"$cli" compare text "$d/a.txt" "$d/b.txt" --format html --output "$d/different.html"
code=$?
set -e
test "$code" = 1
python3 - "$d" <<'PY'
import json,pathlib,sys
d=pathlib.Path(sys.argv[1]); r=json.loads((d/'equal.json').read_text())
assert r['complete'] and r['results'][0]['status']=='equal'
assert '<html' in (d/'different.html').read_text()
(d/'manifest.json').write_text(json.dumps({'version':1,'tasks':[{'id':'ok','kind':'text','left':str(d/'a.txt'),'right':str(d/'a.txt')},{'id':'error','kind':'text','left':str(d/'a.txt'),'right':str(d/'missing.txt')}]}))
PY
set +e
"$cli" batch "$d/manifest.json" --output "$d/batch.json"
code=$?
"$cli" compare text "$d/a.txt" "$d/a.txt" --output "$d/a.txt"
overwrite=$?
set -e
test "$code" = 2
test "$overwrite" = 2
test "$(cat "$d/a.txt")" = one
python3 - "$d/batch.json" <<'PY'
import json,sys
r=json.load(open(sys.argv[1]));assert r['complete'];assert [x['status'] for x in r['results']]==['equal','error']
PY

# Large text CLI uses the same disk index and never serializes every line
# into a single in-memory report.
"$cli" large-text "$d/a.txt" "$d/a.txt" > "$d/large-equal.json"
set +e
"$cli" large-text "$d/a.txt" "$d/b.txt" --output "$d/large-diff.json"
code=$?
"$cli" large-text "$d/a.txt" "$d/b.txt" --output "$d/a.txt"
overwrite=$?
set -e
test "$code" = 1
test "$overwrite" = 2
python3 - "$d" <<'PYTEST'
import json,pathlib,sys
d=pathlib.Path(sys.argv[1])
assert json.loads((d/'large-equal.json').read_text())['equalLines']==1
report=json.loads((d/'large-diff.json').read_text())
assert report['alignment']=='position' and report['summary']['changed']==1
assert report['rows'][0]['left']['preview']=='one'
assert (d/'a.txt').read_bytes()==b'one\n'
PYTEST
