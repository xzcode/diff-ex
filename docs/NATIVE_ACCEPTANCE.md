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

## 0.1.1 candidate and upgrade results

- [Candidate 46843602947](https://github.com/xzcode/ex-diff/actions/runs/46843602947): Windows NSIS, Linux DEB and macOS universal app fresh-install acceptance passed.
- [Upgrade run 47027425699](https://github.com/xzcode/ex-diff/actions/runs/47027425699): actual published 0.1.0 artifacts verified by SHA-256; Windows NSIS upgrade and renamed macOS application workspace restoration passed. Linux failed at package unpack (legacy `diff-ex` owns `/usr/bin/diff-ex`), before launching 0.1.1. Added package relationship metadata and a release gate that tests real old-to-new DEB installation and recovery, without force-overwrite or deleting user data. Final outcome requires successful CI.
