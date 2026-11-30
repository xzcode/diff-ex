#!/usr/bin/env python3
"""Verify original hashes against published asset metadata and write names as downloaded."""
import hashlib
import json
import pathlib
import re
import sys

release = json.loads(pathlib.Path(sys.argv[1]).read_text(encoding='utf-8'))
original = pathlib.Path(sys.argv[2])
output = pathlib.Path(sys.argv[3])
assert release['tag_name'] == 'v0.1.0-preview.1' and release['prerelease'] and not release['draft'], 'Unexpected release'
assets = release['assets']
by_name = {a['name']: a for a in assets}
assert len(by_name) == len(assets), 'Duplicate published asset name'
metadata = by_name['SHA256SUMS.txt']
assert metadata['digest'] == 'sha256:' + hashlib.sha256(original.read_bytes()).hexdigest(), 'Original manifest digest mismatch'
expected = {}
for line in original.read_text(encoding='utf-8').splitlines():
    h, name = line.split('  ', 1)
    assert re.fullmatch('[a-f0-9]{64}', h), 'Bad original digest'
    assert name not in expected, 'Duplicate original name'
    expected[name] = h
actual = {}
for a in assets:
    name = a['name']
    if name in ('SHA256SUMS.txt', 'SHA256SUMS-published.txt'):
        continue
    assert re.fullmatch(r'[A-Za-z0-9._-]+', name), 'Unexpected asset name'
    old = a.get('label') or name
    h = expected.pop(old)
    assert a['digest'] == 'sha256:'+h, f'Published bytes digest mismatch for {name}'
    actual[name] = h
assert not expected and len(actual) == 10, 'Missing or extra release assets'
output.write_bytes(''.join(h+'  '+name+'\n' for name,h in sorted(actual.items())).encode('utf-8'))
print('Verified all ten original hashes against published SHA-256 metadata; generated canonical filenames.')
