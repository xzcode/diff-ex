# EX Diff M16 upgrade acceptance

The successful candidate workflow [46843602947](https://github.com/xzcode/ex-diff/actions/runs/46843602947) built commit `4c3fd1527f0612bb6b832b9bdfd9fa77ab8b2bba` and passed core, browser, Windows NSIS, Linux DEB and universal macOS app acceptance. PR #2 merged at `79a337f48250cfc557d61fc6315d023579e5953a`.

The new upgrade-only workflow reuses the tested installers rather than recompiling. It verifies the published 0.1.0 asset against the checked-in SHA-256 manifest, launches that real executable to obtain a native v1 workspace, injects a synthetic unsaved text edit and saved session into the disposable workspace, then starts 0.1.1 after installing the new DEB/NSIS or extracting the renamed macOS bundle. It verifies the old tab identity, dirty text, saved baseline, settings, named session, new file pair and unchanged originals. It must never operate on a pre-existing user workspace. macOS verifies data compatibility across bundle names, not Finder replacement behavior; MSI/DMG/AppImage upgrade routes and code-signing remain distinct. No publication is triggered by this branch. Record actual results before release.

## Results and release gate

Windows and macOS passed. Linux failed because the renamed package did not declare the old package's ownership conflict. The corrected Tauri DEB metadata and release workflow test that apt replaces the old package, the new package owns the same executable, and workspace data is restored. The published old release and all its assets remain unchanged.

## Publication authorization

The user explicitly requested publication of 0.1.1-preview.2. The existing GitHub Actions release path is enabled for that exact release ref (not arbitrary release branches), because direct Git tag push has no usable authentication. It may create the version tag only after all CI and the real Linux upgrade gate pass; it refuses an existing published release. Other release branches remain validation-only. No force-push or replacement of historical tags/assets.
