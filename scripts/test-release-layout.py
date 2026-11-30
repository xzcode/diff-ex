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
    # GitHub normalizes asset names containing spaces. Rename before hashing
    # and preflight all names (including case-insensitive collisions).
    normalized = [p.name.replace(' ', '.') for p in files]
    assert all(re.fullmatch(r'[A-Za-z0-9._-]+',n) for n in normalized), 'Unsafe release asset name'
    assert len({n.lower() for n in normalized})==len(files), 'Duplicate normalized release asset names'
    for p,name in zip(files,normalized):
        target=p.with_name(name)
        if target!=p:
            assert not target.exists(), 'Release asset target already exists'
            p.rename(target)
    files=sorted(p for p in folder.rglob('*') if p.is_file() and p.name!='SHA256SUMS.txt')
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
