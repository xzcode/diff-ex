#!/usr/bin/env python3
import os, pathlib, subprocess, sys, tempfile
with tempfile.TemporaryDirectory() as temp:
    root=pathlib.Path(temp)
    data=root/"data"
    exe=root/"EX Diff"
    exe.write_text('#!/bin/sh\nprintf "%s\\n" "$@" > "$TEST_OUTPUT"\n')
    exe.chmod(0o700)
    env={**os.environ,"XDG_DATA_HOME":str(data),"TEST_OUTPUT":str(root/"args")}
    script=pathlib.Path("integrations/linux/context-menu.py")
    subprocess.run([sys.executable,str(script),"install","--executable",str(exe)],env=env,check=True)
    menu=data/"nautilus/scripts/Compare with EX Diff"
    subprocess.run([str(menu),"file with spaces.txt","-literal.txt"],env=env,check=True)
    assert (root/"args").read_text().splitlines()==["--compare","--","file with spaces.txt","-literal.txt"]
    dolphin=data/"kio/servicemenus/diff-ex-compare.desktop"
    assert "%F" in dolphin.read_text()
    assert "Name=Compare with EX Diff" in dolphin.read_text()
    legacy=menu.with_name("Compare with Diff EX")
    legacy.write_text("# DiffEX.ContextMenu.v1\n")
    subprocess.run([sys.executable,str(script),"install","--executable",str(exe)],env=env,check=True)
    assert not legacy.exists(), "Remove owned legacy menu after installation"
    legacy.write_text("unrelated legacy menu")
    subprocess.run([sys.executable,str(script),"install","--executable",str(exe)],env=env,check=True)
    assert legacy.read_text()=="unrelated legacy menu"
    subprocess.run([sys.executable,str(script),"uninstall"],env=env,check=True)
    assert not menu.exists()
    assert legacy.read_text()=="unrelated legacy menu"
    menu.write_text("unrelated menu")
    assert subprocess.run([sys.executable,str(script),"install","--executable",str(exe)],env=env,capture_output=True).returncode!=0
    assert menu.read_text()=="unrelated menu"
    subprocess.run([sys.executable,str(script),"uninstall"],env=env,check=True)
    assert menu.read_text()=="unrelated menu"
print("Shell integration: local arguments, install/uninstall and ownership checks passed.")
