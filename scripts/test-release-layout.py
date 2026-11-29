#!/usr/bin/env python3
"""Validate release identity and produce hashes of final, named assets."""
import hashlib, json, pathlib, re, sys
root=pathlib.Path(__file__).resolve().parents[1]
tag=sys.argv[1]
version=json.loads((root/'package.json').read_text())['version']
tauri=json.loads((root/'src-tauri/tauri.conf.json').read_text())['version']
cargo=re.search(r'(?m)^version = "([^"]+)"$',(root/'Cargo.toml').read_text())[1]
assert version==tauri==cargo, 'Version mismatch'
assert re.fullmatch('v'+re.escape(version)+r'(?:-preview\.[1-9][0-9]*)?',tag), 'Invalid release ref/version'
if len(sys.argv)>2:
    folder=pathlib.Path(sys.argv[2])
    files=sorted(p for p in folder.rglob('*') if p.is_file() and p.name!='SHA256SUMS.txt')
    assert files, 'No release files'
    assert len({p.name for p in files})==len(files), 'Duplicate release asset names'
    suffixes={p.suffix.lower() for p in files}
    assert {'.exe','.msi','.dmg','.deb','.appimage','.zip','.gz'}<=suffixes,'Missing desktop or CLI formats'
    for platform in ['windows-x64','macos-universal','linux-x64']:
        assert any(p.name.startswith('diff-ex-cli-'+platform) for p in files), 'Missing CLI '+platform
    lines=[]
    for p in files:
        h=hashlib.sha256()
        with p.open('rb') as src:
            for chunk in iter(lambda:src.read(1024*1024),b''):h.update(chunk)
        lines.append(h.hexdigest()+'  '+p.name)
    (folder/'SHA256SUMS.txt').write_text('\n'.join(lines)+'\n',encoding='utf-8')
    print(f'Verified {len(files)} release files and generated SHA256SUMS.txt')
else: print('Release version and tag match: '+tag)
