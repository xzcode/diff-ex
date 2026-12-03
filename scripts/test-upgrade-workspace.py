#!/usr/bin/env python3
"""Exercise an actual published 0.1.0 app and candidate 0.1.1 app on disposable CI."""
import argparse
import copy
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time
import urllib.request

assert os.environ.get("GITHUB_ACTIONS") == "true", "Disposable GitHub Actions runner only"
root = Path(os.environ["RUNNER_TEMP"]) / "ex-diff-upgrade"
root.mkdir(exist_ok=True)
fixtures = root / "fixtures"
fixtures.mkdir(exist_ok=True)
env = dict(os.environ)
if sys.platform.startswith("linux"):
    env.update(XDG_DATA_HOME=str(root / "data"), XDG_CONFIG_HOME=str(root / "config"),
               XDG_CACHE_HOME=str(root / "cache"), WEBKIT_DISABLE_COMPOSITING_MODE="1")
    data = root / "data" / "com.xzcode.diffex"
elif sys.platform == "darwin":
    data = Path.home() / "Library/Application Support/com.xzcode.diffex"
elif sys.platform == "win32":
    data = Path(os.environ["APPDATA"]) / "com.xzcode.diffex"
else:
    raise RuntimeError("Unsupported platform")
workspace = data / "workspace.json"
previous = root / "previous.json"
old_files = ("old-left.txt", "old-right.txt")
new_files = ("new-left.txt", "new-right.txt")
old_contents = ("old original left\n", "old original right\n")
new_contents = ("new original left\n", "new original right\n")
draft = "old original left\nunsaved draft — 汉字\n"
prefs = dict(theme="gray", locale="zh-CN", fontSize=17, wordWrap=True, showSidebar=False)
old_assets = {
    "linux": "Diff.EX_0.1.0_amd64.deb",
    "darwin": "Diff-EX-macos-universal.zip",
    "win32": "Diff.EX_0.1.0_x64-setup.exe",
}

def prepare():
    assert not data.exists(), f"Refusing to alter an existing workspace: {data}"
    asset = old_assets["linux" if sys.platform.startswith("linux") else sys.platform]
    sums = Path(__file__).resolve().parents[1] / "docs/releases/v0.1.0-preview.1/SHA256SUMS.txt"
    expected = dict((name, digest) for digest, name in
                    (line.split(None, 1) for line in sums.read_text().splitlines()))[asset]
    target = root / asset
    url = "https://github.com/xzcode/ex-diff/releases/download/v0.1.0-preview.1/" + asset
    digest = hashlib.sha256()
    with urllib.request.urlopen(url, timeout=120) as response, target.open("wb") as output:
        while chunk := response.read(1024 * 1024):
            digest.update(chunk)
            output.write(chunk)
    assert digest.hexdigest() == expected, "Published old asset checksum mismatch"
    print(f"Verified old release asset: {asset}", flush=True)

def read_state():
    return json.loads(workspace.read_text(encoding="utf-8"))

def run_until(exe, names, check):
    log = root / (names[0] + ".log")
    with log.open("wb") as output:
        proc = subprocess.Popen([str(exe), "--compare", "--", *[str(fixtures/n) for n in names]],
                                cwd=fixtures, env=env, stdout=output, stderr=subprocess.STDOUT)
        try:
            deadline = time.monotonic() + 100
            last = "workspace not ready"
            while time.monotonic() < deadline:
                if proc.poll() is not None:
                    raise RuntimeError(f"Desktop exited: {proc.returncode}")
                try:
                    state = read_state()
                    check(state)
                    return state
                except (OSError, ValueError, KeyError, TypeError, AssertionError, StopIteration) as exc:
                    last = str(exc)
                time.sleep(0.7)
            raise RuntimeError(f"Workspace check timed out: {last}")
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=15)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait(timeout=15)

def find_pair(state, left, right):
    return next(s for s in state["sessions"] if s["kind"] == "text"
                and s["left"]["name"] == left and s["right"]["name"] == right)

def write_fixture_files():
    for name, text in zip(old_files + new_files, old_contents + new_contents):
        (fixtures/name).write_bytes(text.encode("utf-8"))

def capture(exe):
    assert not data.exists(), f"Unexpected existing data: {data}"
    write_fixture_files()
    def check(state):
        s = find_pair(state, *old_files)
        assert s["left"]["content"] == old_contents[0]
        assert s["right"]["content"] == old_contents[1]
    run_until(exe, old_files, check)
    # Old executable produced the schema. Emulate user settings and unsaved edits
    # only in the disposable test workspace, never in the original source files.
    state = read_state()
    s = find_pair(state, *old_files)
    s["left"]["content"] = draft
    s["textOptions"]["ignoreBlankLines"] = True
    state["preferences"].update(prefs)
    state["activeId"] = s["id"]
    state["savedSessions"] = [{
        "id": "upgrade-fixture-saved", "name": "Legacy comparison",
        "savedAt": "2026-11-29T04:42:52Z", "session": copy.deepcopy(s)
    }]
    encoded = json.dumps(state, ensure_ascii=False)
    workspace.write_text(encoded, encoding="utf-8")
    previous.write_text(encoded, encoding="utf-8")
    print("Captured old application workspace with unsaved edits, preferences and saved session.", flush=True)

def verify(exe):
    expected = json.loads(previous.read_text(encoding="utf-8"))
    assert workspace.is_file(), "Upgrade discarded previous workspace"
    baseline = find_pair(expected, *old_files)
    def check(state):
        assert state["version"] == 1
        old = find_pair(state, *old_files)
        assert old["id"] == baseline["id"], "Old tab identity lost"
        assert old["left"]["content"] == draft, "Unsaved edits lost"
        assert old["savedLeft"] == old_contents[0], "Original saved baseline lost"
        assert old["right"]["content"] == old_contents[1]
        assert old["textOptions"]["ignoreBlankLines"] is True
        assert all(state["preferences"].get(k) == v for k, v in prefs.items()), "Preferences lost"
        saved = next(s for s in state["savedSessions"] if s["id"] == "upgrade-fixture-saved")
        assert saved["name"] == "Legacy comparison"
        assert saved["session"]["left"]["content"] == draft
        fresh = find_pair(state, *new_files)
        assert fresh["left"]["content"] == new_contents[0] and fresh["right"]["content"] == new_contents[1]
    run_until(exe, new_files, check)
    for name, text in zip(old_files + new_files, old_contents + new_contents):
        assert (fixtures/name).read_bytes() == text.encode("utf-8"), "Source file changed"
    print("PASS: previous real workspace restored, drafts/preferences/saved session retained, new pair opened, originals unchanged.", flush=True)

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("phase", choices=("prepare", "capture", "verify"))
parser.add_argument("executable", nargs="?")
args = parser.parse_args()
if args.phase == "prepare":
    prepare()
else:
    exe = Path(args.executable).resolve(strict=True)
    assert exe.is_file()
    (capture if args.phase == "capture" else verify)(exe)
