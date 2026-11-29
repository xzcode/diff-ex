#!/usr/bin/env python3
import os, pathlib, subprocess, sys, tempfile
with tempfile.TemporaryDirectory() as temp:
    root=pathlib.Path(temp)
    data=root/"data"
    exe=root/"Diff EX"
    exe.write_text('#!/bin/sh\nprintf "%s\\n" "$@" > "$TEST_OUTPUT"\n')
    exe.chmod(0o700)
    env={**os.environ,"XDG_DATA_HOME":str(data),"TEST_OUTPUT":str(root/"args")}
    script=pathlib.Path("integrations/linux/context-menu.py")
    subprocess.run([sys.executable,str(script),"install","--executable",str(exe)],env=env,check=True)
    menu=data/"nautilus/scripts/Compare with Diff EX"
    subprocess.run([str(menu),"file with spaces.txt","-literal.txt"],env=env,check=True)
    assert (root/"args").read_text().splitlines()==["--compare","--","file with spaces.txt","-literal.txt"]
    assert "%F" in (data/"kio/servicemenus/diff-ex-compare.desktop").read_text()
    subprocess.run([sys.executable,str(script),"uninstall"],env=env,check=True)
    assert not menu.exists()
    menu.write_text("unrelated menu")
    assert subprocess.run([sys.executable,str(script),"install","--executable",str(exe)],env=env,capture_output=True).returncode!=0
    assert menu.read_text()=="unrelated menu"
    subprocess.run([sys.executable,str(script),"uninstall"],env=env,check=True)
    assert menu.read_text()=="unrelated menu"
print("Shell integration: local arguments, install/uninstall and ownership checks passed.")
