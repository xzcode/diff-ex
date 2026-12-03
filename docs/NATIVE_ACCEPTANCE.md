# Installed application acceptance

Release v0.1.0-preview.1, commit 5901a73a16967dd31fdd43c87cba5bfdffaf2d18:

| Platform | Installed acceptance |
| --- | --- |
| Linux | [DEB installation, startup, text/binary pairs, single-instance forwarding and manifest MIME association](https://github.com/xzcode/ex-diff/actions/runs/46223987373/job/141224900849): passed |
| Windows | [NSIS installation, startup, text/binary pairs, resolved manifest fixture bytes, file association, Explorer menu installation/removal](https://github.com/xzcode/ex-diff/actions/runs/46337973774/job/141582626428): passed |
| macOS | [Signed universal APP archive, x86_64/arm64 slices, startup, text/binary pairs, forwarded paths and LaunchServices manifest-open event](https://github.com/xzcode/ex-diff/actions/runs/46337973774/job/141582626147): passed |

The Windows test initially compared raw Windows verbatim paths against ordinary drive paths. The batch session existed; after normalizing paths the test verified the actual fixture bytes. The macOS test initially used incorrect lipo argument ordering. The corrected lipo -archs check confirms both architectures, and the actual launch and open tests passed.

The reusable manual workflow accepts a build workflow run ID and downloads its desktop artifacts without recompiling. Future explicit release branches/tags also run these installed checks directly in the desktop matrix before asset upload/publication. The integration has been wired using the same scripts that passed on the preview; a future release run verifies that wiring. Tests use disposable GitHub runners only and reject pre-existing workspaces/menu keys.

This is a key-path smoke test, not full installed GUI regression of all thirteen workspaces. MSI installation, DMG installation procedure, separate Intel Mac execution, AppImage runtime and broad manual UX acceptance remain distinct checks. macOS ad-hoc signature is not Apple notarization; Windows remains unsigned.
