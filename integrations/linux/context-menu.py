#!/usr/bin/env python3
"""Opt-in Nautilus / KDE Dolphin context menus. Never set default MIME apps."""
import argparse
import os
import pathlib
import shlex
import stat
import sys

MARK = "DiffEX.ContextMenu.v1"
def exec_quote(s: str) -> str:
    # Desktop Entry Exec quoting has a separate escaping layer.
    return '"' + s.replace("\\", "\\\\\\\\").replace('"', '\\\\"').replace('$', '\\\\$').replace(chr(96), '\\\\'+chr(96)).replace('%', '%%') + '"'

def paths():
    data = pathlib.Path(os.environ.get("XDG_DATA_HOME") or pathlib.Path.home() / ".local/share")
    return [data / "nautilus/scripts/Compare with EX Diff",
            data / "kio/servicemenus/diff-ex-compare.desktop",
            data / "kservices5/ServiceMenus/diff-ex-compare.desktop"]

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("action", choices=["install", "uninstall"])
    p.add_argument("--executable")
    args = p.parse_args()
    targets = paths()
    legacy_nautilus = targets[0].with_name("Compare with Diff EX")
    def owned(path):
        return path.is_file() and not path.is_symlink() and MARK in path.read_text(encoding="utf-8")
    if args.action == "uninstall":
        for target in [*targets, legacy_nautilus]:
            if owned(target): target.unlink()
        print("Removed owned EX Diff context menus.")
        return
    if not args.executable: p.error("--executable is required for install")
    exe = pathlib.Path(args.executable).expanduser().resolve(strict=True)
    if not exe.is_file() or not os.access(exe, os.X_OK) or any(c in str(exe) for c in "\r\n\0"):
        p.error("Choose an executable local EX Diff binary or AppImage")
    for path in targets:
        if (path.exists() or path.is_symlink()) and not owned(path):
            p.error(f"Refusing to replace unrelated file: {path}")
    nautilus = '#!/bin/sh\n# '+MARK+'\nexec '+shlex.quote(str(exe))+' --compare -- "$@"\n'
    dolphin = "[Desktop Entry]\nType=Service\nMimeType=all/all;\nActions=DiffEXCompare;\nX-KDE-Priority=TopLevel\nX-KDE-ServiceTypes=KonqPopupMenu/Plugin\nX-DiffEX-Owner="+MARK+"\n\n[Desktop Action DiffEXCompare]\nName=Compare with EX Diff\nIcon=diff-ex\nExec="+exec_quote(str(exe))+" --compare -- %F\n"
    for path,content in zip(targets,[nautilus,dolphin,dolphin]):
        path.parent.mkdir(parents=True,exist_ok=True)
        path.write_text(content,encoding="utf-8")
        path.chmod(path.stat().st_mode | stat.S_IXUSR)
    if owned(legacy_nautilus):
        legacy_nautilus.unlink()
    print("Installed current-user Nautilus and Dolphin menus. Restart the file manager if needed.")
if __name__=="__main__":
    main()
