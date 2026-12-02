# M12 release candidate

Base 55f8147cbb0fcfe19ed0fa2a39a9d0232541861a (M10/M11 passed all live database, CLI and browser tests).
- Local file/folder classification and single-instance requests, startup/secondary launch and macOS file open event; preserve previous sessions and group adjacent compatible targets. Native drag/drop uses the same route.
- Dedicated batch manifest association, import/export, Git batch tasks and relative paths resolved by desktop/CLI. Manifest loading does not execute tasks.
- User opt-in Windows Explorer, Nautilus and Dolphin context menus; manual Finder Quick Action helper. Do not alter system defaults for common file formats.
- Owned BTreeMap merge traverses each index once instead of building a cloned union; 150,000-key regression. Cooperative pixel comparison yields to the event loop and cancels stale calculations. Still loads entire raster/records/document in available memory. Sidebar scrolls for all 13 workspaces.
- Release workflow accepts explicit release/v0.1.0-preview.1 branch or version tag; all required platform and verify jobs must pass. Linux DEB install/launch smoke, CLI package and version checks, release identity and SHA-256 manifest. No public release is claimed until GitHub release succeeds.
- Windows unsigned, macOS ad-hoc/unnotarized. Optional helpers and integration scripts described in SYSTEM_INTEGRATION.md. Automatic updates, broad native GUI acceptance and large-file external storage algorithms remain open.

The M10/M11 macOS runner reached Node's default ~2 GiB heap during Vite (not a Rust link failure); CI explicitly sets a 4 GiB Node heap for M12. This is a build-tool setting, not an application file or session limit.

## Candidate verification follow-up

The 20aac67 candidate passed 52 Rust core tests, the real database and SFTP fixtures, CLI execution, native desktop IPC/configuration check, production frontend build, Linux DEB installed acceptance (including second-instance file opens and MIME association), and Windows and macOS desktop packaging. The final Chromium manifest-import check failed because two test dialog handlers accepted the same confirmation, not because a native build failed. The revised smoke test uses one dialog handler, verifies exactly one explicit replace confirmation, and checks imported Git revisions. Release publication remains gated on the corrected full CI run.

## Published preview and post-release verification (2026-11-30)

- [v0.1.0-preview.1](https://github.com/xzcode/ex-diff/releases/tag/v0.1.0-preview.1) is public, prerelease, and points to 5901a73. [Release CI](https://github.com/xzcode/ex-diff/actions/runs/46223987373) passed the full verification, desktop/CLI matrix and release job. The corrected single-handler browser test passed.
- [Installed Windows/macOS acceptance](https://github.com/xzcode/ex-diff/actions/runs/46337973774) passed after fixing Windows path-string normalization and macOS lipo argument ordering. Linux DEB acceptance passed in the release workflow. See NATIVE_ACCEPTANCE.md for exact scope. Future release gates include both installed Windows and macOS scripts; the separate diagnostic workflow remains reusable.
- [Release integrity](https://github.com/xzcode/ex-diff/actions/runs/46338094992) verified the ten original binary/integration SHA-256 digests against published asset metadata, and added SHA256SUMS-published.txt using actual GitHub filenames. No released executable or tag changed. Future release names are normalized before hashing.
- First preview milestone is delivered. Full stable-release readiness remains separate: large-memory comparison algorithms, automatic update/signing/notarization, richer format editing/synchronization and comprehensive installed-platform UX acceptance.
