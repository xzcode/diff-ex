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
