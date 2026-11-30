<div align="center">
  <img src="public/diff-ex.svg" width="76" alt="Diff EX icon" />
  <h1>Diff EX</h1>
  <p>A local workspace for comparing files, understanding changes, and merging with confidence.</p>
  <p><strong>English</strong> · <a href="README.zh-CN.md">简体中文</a></p>
</div>

[![Verify and build](https://github.com/xzcode/diff-ex/actions/workflows/ci.yml/badge.svg)](https://github.com/xzcode/diff-ex/actions/workflows/ci.yml)
[![License: Apache-2.0](https://img.shields.io/badge/License-Apache--2.0-blue.svg)](LICENSE)

**Diff EX is an offline desktop comparison and merge tool for Windows, macOS and Linux.** It combines an editable two-pane workspace with an independent Rust comparison engine. No account, server, telemetry or file upload is needed.

> **Status: public preview v0.1.0-preview.1; 0.1.1 development.** M0–M12 delivered the first working comparison suite, including database comparison and a standalone CLI/batch runner. M13 editing and M14 disk-backed large-data comparison passed CI and were merged; M15 adds SQLite synchronized copies, SFTP missing-file copy and explicit release checks. These development changes are not part of the first published preview. This is not a claim that every item in the long-term Beyond Compare replacement plan is complete. See the [roadmap](docs/ROADMAP.md) and [handoff](docs/HANDOFF_2026-11-27.md) for precise status and verification evidence.

## What works

| Workspace | Implemented behavior |
| --- | --- |
| Text and code | Editable side-by-side / inline diff, syntax highlighting, character-level visual differences, change navigation, two-way hunk merge, copy all, undo, find and folding unchanged regions |
| Comparison rules | Native Myers, Patience and Histogram; ignore case, trim/all whitespace, blank lines, line-ending style, line prefixes and native regex matching |
| Files | UTF-8, UTF-16LE/BE, GBK and GB18030; BOM and line-ending choices; stale-file detection; atomic save; Save As with an existing-target check |
| Folders | Recursive content-hash or size/time comparison; `.gitignore`, custom exclusions, hidden files, status/path filtering, sorting, virtualized rows, possible moves based on unique matching content hashes, and opening a file pair |
| Synchronization | Left/right updates, left/right mirrors and conservative two-way updates; full preview; cancellation; preflight revalidation; backups before overwrite/delete |
| Structured data | JSON, YAML and XML semantic comparison; escaped paths, value/type changes, searchable virtualized results, precise errors, read-only canonical JSON and source-preserving JSON node merge with undo |
| Workspace | Multiple tabs, undo retained while switching tabs, named session snapshots, restoration of drafts/rules/settings, recoverable workspace snapshots |
| Appearance | Pure black, gray, white, soft white and the original midnight theme; 12 interface languages with system detection; configurable font and word wrapping |

**Rules affect the comparison result; the editor shows original text.** Hunk merge always copies original text. A whitespace or case option never silently rewrites a file. Canonical JSON is a read-only comparison representation and is never saved as if it were the original YAML or XML.

Two-way synchronization copies files that exist on only one side. Files modified on both sides remain explicit conflicts because the initial version has no historical synchronization baseline. Symbolic links, special files and file/directory type conflicts are not followed or automatically replaced.

## Themes and languages

Choose **Settings → Appearance** for Pure black, Graphite (gray), White, Soft light (warm white), or Midnight. All surfaces and the editor follow the selected palette, with distinct tabs, sidebars, controls and diff highlights. Language selection applies immediately and persists across launches. Supported app interface languages: English, Simplified Chinese, Traditional Chinese, Japanese, Korean, German, French, Spanish, Brazilian Portuguese, Russian, Malay and Indonesian. The app uses bundled offline translations; native OS dialogs and third-party editor/engine diagnostics may retain their own language. See [appearance and localization](docs/APPEARANCE_I18N.md).

## Binary, image and table comparison

| Workspace | Capabilities |
|---|---|
| Binary | Positional byte comparison, paged hexadecimal and ASCII views, whole-file streaming scan, first/last difference navigation, cancellation |
| Images | Decoded raster pixels, side-by-side, weighted overlay, split view, heatmap, per-channel tolerance, unmatched size accounting |
| Tables | CSV/TSV with encoding and delimiter options; native XLS/XLSX/XLSM/XLSB/ODS worksheet reader; column-name and primary-key alignment, cell details and paging |

Binary comparison does not infer insertion/deletion alignment; image comparison uses decoded first-frame pixels rather than metadata or animations; spreadsheet comparison uses loaded cell values, not formatting, macros or recalculated formulas. Excel/OpenDocument reading requires the desktop app. Browser sessions restore file references, not file handles.

**Editing (M13):** Choose Edit copy in the binary or table workspace and choose a target side. Binary editing supports length-preserving hex edits and copying the overlapping opposite page, with sparse draft patches and streaming new-file export. The full source BLAKE3 fingerprint and original byte preimages must match; export never overwrites an existing file. Table editing supports cell edits, aligned opposite cell/row merges, append/delete rows and CSV/TSV output with UTF-8 and optional BOM. It uses a detached text-value draft and does not rewrite original workbooks. Both drafts have session undo/redo, dirty indicators and local workspace recovery; undo/redo history itself is not persisted. Table drafts store cell values locally and binary drafts store modified offsets/bytes and the source fingerprint. Whole-file binary scanning is disabled while a draft is active; page comparisons use the draft bytes. Browser table export is a normal download, and native binary editing requires the desktop app.

## Three-way merge and archives

- Three-way text merge: load or paste a common base, left and right; automatically combine independent or identical line edits, resolve conflicts using base/left/right or manual content, edit and save a separate result file. Source changes invalidate the result. Conflicts must be resolved before export. Source files and same-file aliases are rejected as native save targets.
- Archive comparison: ZIP (including JAR/APK/WAR), 7z, TAR, TAR.GZ/TGZ and GZIP. Compare decompressed BLAKE3 content fingerprints and virtual relative paths across container formats without extracting or executing files. Includes filtering, pagination, per-entry detail and cancellation. Encrypted/password-protected archives and unsupported compression methods report errors. A plain GZIP stream is compared as a single virtual payload. Browser preview requires the desktop engine for archive comparison.

Three-way merge is line-based and uses a conservative overlap policy. Directory three-way merge, byte edits, archive member extraction/repacking and password entry are not implemented.

## Git, SFTP and documents

- Git compares branches, tags, commit/tree IDs and local working trees across repositories using libgit2. Version trees are pinned to an object ID; no checkout, hooks, external diff driver, fetch or repository writes are performed. Open a changed text file as a detached copy.
- SFTP compares local/remote files or directories with content hashes using libssh2. Supports named reusable profiles, password/private-key/agent authentication, mandatory independently verified SHA256 host-key pin, cancellation during scans and detached text inspection. Secrets are transient and never stored in profiles/workspace settings. Links and special entries are not followed. No remote writes or shell commands.
- DOCX/DOCM reads paragraphs, table cell text, header/footer/notes and package/property structural signatures. PDF reads page text and page geometry/content signatures using lopdf. Extraction warnings are displayed rather than silently classifying unavailable content as equal. Legacy DOC text needs optional local `antiword`; rendered PDF page side-by-side and heatmaps need optional local Poppler `pdftoppm` on PATH. These tools are not included in the installers. Word layout comparison is structural, not a full rendered Word layout engine.

Git/SFTP/document extraction require the desktop app. Detached text copies opened explicitly can be retained by local workspace autosave. Native SSH authentication availability depends on server and agent/key compatibility. These are read-only comparison baselines; Git index-only mode, Git rename alignment, remote overwrite/mirror sync, Word page rendering, OCR and encrypted document support remain future work.

## Databases and automation

- Database comparison: SQLite, MySQL/MariaDB, PostgreSQL and MongoDB. Compare selected tables or collections on two sources of the same engine, column definitions, primary keys, indexes, supported constraint metadata and keyed records. Automatically use matching primary keys (MongoDB: `_id`) or enter composite unique non-null keys. Ignore selected fields, inspect changed records and export JSON or HTML reports. Comparison is read-only; SQLite supports an explicitly created synchronized copy. No in-place database mutation or generated migration SQL. Connections are reusable; passwords are transient. TLS certificate verification is enabled by default for network engines.
- Batch workspace: add multiple text, structured, binary, folder, archive, document and Git comparisons; run sequentially, cancel between/within supported operations, inspect results and export a versioned task manifest or consolidated report.
- Standalone CLI: run local comparisons without the desktop UI. JSON/HTML reports, non-overwriting output, exit codes 0 (equal), 1 (different), 2 (error/incomplete). A Git comparison is also available. Build with `cargo build --locked --release -p diff-ex-cli`.

Examples:

```sh
diff-ex-cli compare text old.txt new.txt --output report.json
diff-ex-cli compare structured old.json new.json --structured-format json
diff-ex-cli compare git /path/repo /path/repo --left-revision HEAD --right-revision WORKTREE
diff-ex-cli batch tasks.json --format html --output report.html
```

The desktop database workspace now streams source records into a private temporary SQLite index, compares two sorted cursors using exact typed keys/values, and retrieves only bounded record previews per page. Full details load on demand; reports stream to new JSON or HTML files without overwriting an existing file. Disk space is required for both source indexes and the differences. Use stable snapshots or pause writes, especially for MongoDB and nontransactional SQL tables. PostgreSQL data comparison uses typed server text values and MongoDB preserves BSON value types and nested order. Comparisons are per selected relation, not complete database migration analysis. Reports may include sensitive record values and source paths; handle them locally. CLI batch currently supports local file/folder/document/archive/structured and Git tasks, not database or SFTP credentials.

## Large text comparison (M14 development)

Choose **Large text compare** and select two UTF-8 files in the desktop app. The native engine streams file bytes in 128 KiB chunks, validates UTF-8 across chunk boundaries, hashes each LF-delimited line including its exact terminator, and stores line numbers, offsets, byte lengths and up to 512 bytes of preview on disk. Long lines are fully compared even if the preview is truncated. CRLF and LF are distinguished; a lone CR remains part of the line. UTF-16, NUL bytes and invalid UTF-8 are rejected instead of being silently reinterpreted. BOM bytes are included in the comparison. The comparison uses **same-position lines**, not insertion/deletion alignment, and is read-only. Use the normal text editor for edit-distance comparison and merging.

The result is pageable and filterable, with a line-number jump and streamed JSON differences report. The CLI uses the same index:

```sh
diff-ex-cli large-text old.log new.log
diff-ex-cli large-text old.log new.log --output differences.json
```

Without an output path, the CLI prints only summary counts and source fingerprints. Report previews are bounded; they are not full replacement text or an applyable patch. Exit codes remain 0 equal, 1 different, 2 error. Large-text and database indexes are temporary local files, not workspace snapshots or remote uploads. Close/recompare normally releases the completed index; a crash or forced termination may leave temporary data. This is not secure erasure. A single database record or driver response can still require substantial memory, and filtered count queries can take time. Use adequate disk space and appropriate file permissions.

## Safe synchronization (0.1.1)

- **SQLite:** compare the same ordinary table in two distinct SQLite files using both schema and data, automatic matching primary keys and no ignored fields. When the schemas match, choose a direction and preview insert/update/retain counts. Create a new synchronized database file; both originals remain unchanged. SQLite creates a consistent target snapshot using VACUUM INTO, then applies parameterized changes in a transaction and compares the result again. Source-only rows are inserted, changed rows updated, target-only rows retained. Existing output paths, stale differences, generated columns, triggers and foreign-key dependencies involving the selected table are refused. No DDL migration, deletes, custom-key synchronization or in-place server writes.
- **SFTP:** compare existing directory roots, select a missing regular file, preview its source/destination, size and BLAKE3, then confirm copy. Supports either direction, including two SFTP hosts with independently pinned host keys. Source content is staged locally and verified before writing, the destination must not exist and its parent must already exist. Uploads use an exclusive temporary name and server-side non-overwriting rename; downloads publish a new local file. No remote shell, overwrite, delete, recursive directory creation or bulk mirror. A remote server must honor no-overwrite rename semantics. Concurrent hostile changes to directory paths and interrupted network replies cannot be made fully atomic by SFTP; inspect the destination after uncertain outcomes. Temporary files may remain after a crash.
- **Updates:** Settings → Version and updates checks the official GitHub Releases API over verified HTTPS only on explicit request. Include/exclude previews; compare semantic version precedence; open the official release page manually. No automatic execution, installer download, telemetry or signed auto-updater. Release builds embed the release tag; development builds show the package version.

## Install and system integration

The first public build, [v0.1.0-preview.1](https://github.com/xzcode/diff-ex/releases/tag/v0.1.0-preview.1), is available. Use the [published-name SHA-256 manifest](https://github.com/xzcode/diff-ex/releases/download/v0.1.0-preview.1/SHA256SUMS-published.txt). [Installed key-path smoke tests](docs/NATIVE_ACCEPTANCE.md) passed on Windows NSIS, Linux DEB and macOS universal APP. See [Releases](https://github.com/xzcode/diff-ex/releases), [Changelog](CHANGELOG.md) and [system integration](docs/SYSTEM_INTEGRATION.md). Desktop opens and drag/drop are type-aware. Use `diff-ex --compare -- left.txt right.txt` to open a pair; `.diffexbatch` opens a reusable batch manifest without executing it. Optional Windows/Linux context menus and a macOS Finder Quick Action script are provided separately. CLI archives are included in the release workflow with SHA-256 checksums. Windows installers are unsigned; macOS is ad-hoc signed and not notarized.

## Screenshots

The screenshots below show the original v0.1.0 production browser preview before the appearance refresh. New theme captures are generated by the updated UI verification workflow. Desktop builds use the same interface and add native filesystem and Rust engines.

![Editable text comparison](docs/screenshots/text-comparison.png)

![Structured JSON comparison](docs/screenshots/structured-comparison.png)

[Overview](docs/screenshots/overview.png) · [Soft light theme in Simplified Chinese](docs/screenshots/light-chinese.png)

## Get and build

Download the public [v0.1.0-preview.1 release](https://github.com/xzcode/diff-ex/releases/tag/v0.1.0-preview.1). Development builds are available from successful [desktop workflows](https://github.com/xzcode/diff-ex/actions/workflows/ci.yml) under **Artifacts**; those downloads require GitHub sign-in.

| Platform | Artifact | Contents |
| --- | --- | --- |
| Windows x64 | `diff-ex-windows-x64` | NSIS `.exe` installer and `.msi` |
| macOS Intel / Apple Silicon | `diff-ex-macos-universal` | Universal `.dmg` and zipped `.app` |
| Linux x64 | `diff-ex-linux-x64` | `.deb` and `.AppImage` |

These are development artifact names. Public versions are published to [Releases](https://github.com/xzcode/diff-ex/releases) after verification and all platform builds and installed smoke tests succeed. [The handoff](docs/HANDOFF_2026-11-27.md) records the builds and checks actually completed.

### Prerequisites

- Node.js 24 and npm.
- Current stable Rust and Cargo.
- [Tauri platform prerequisites](https://v2.tauri.app/start/prerequisites/): C++ Build Tools/WebView2 on Windows, Xcode command-line tools on macOS, GTK/WebKitGTK development packages on Linux.

```bash
npm ci
npm run desktop:dev
```

Build an installer on the current operating system:

```bash
npm run desktop:build
```

The macOS configuration uses an ad-hoc signature. It is not an Apple Developer ID signature or notarization. Windows packages are not code-signed in this initial repository configuration.

### Browser preview

```bash
npm ci
npm run dev
```

Open `http://localhost:1420`. The preview supports local text selection, editing, Myers comparison, JSON semantic comparison and downloading UTF-8 text. It explicitly reports that native filesystem synchronization, Patience/Histogram, regex filtering, YAML/XML semantic engines and non-UTF-8 saving require the desktop app. The preview does not simulate successful native operations.

## Everyday workflow

1. Create a text, folder or structured comparison from the overview.
2. Open or drop files, or paste content into either editor. Desktop files with a BOM are detected automatically; the file menu also offers explicit encoded opening.
3. Navigate differences and apply selected original-text hunks in either direction. Undo remains available when switching tabs.
4. Save a side explicitly. If the file changed on disk since it was opened, saving stops instead of overwriting the newer version.
5. For folders, compare first, choose a sync mode, review the complete preview, then apply it. Overwrites and deletions retain backups; errors and cancellation show partial results.
6. Save a named session for a reusable snapshot. Open tabs, unsaved drafts, comparison options and preferences also restore on restart.

Keyboard: `Ctrl/Cmd+N` new text comparison, `Ctrl/Cmd+O` open, `Ctrl/Cmd+S` save the focused pane, `Ctrl/Cmd+Shift+S` Save As, `F7` / `Shift+F7` differences, `Ctrl/Cmd+F` find, `Ctrl/Cmd+Z` undo, `Ctrl/Cmd+,` settings.

## Verification

```bash
npm run check
npm test
npm run build
cargo fmt --all -- --check
cargo test --locked -p diff-ex-core
cargo check --locked -p diff-ex
```

Production UI smoke tests (real Chromium, screenshots and report):

```bash
npx playwright install --with-deps chromium
npm run build
npm run test:ui
```

The tests target merge coordinates/line endings, exact JSON numbers, duplicate keys, YAML precision rejection, XML ordering, filesystem safety, stale sync plans, metadata-only drafts and persistence. CI stores screenshots as `ui-verification`; it does not use mock filesystem synchronization.

## Architecture and scope

- `src/`: Vue 3, TypeScript and Monaco; workers bundled locally, no editor CDN.
- `crates/diff-core/`: independent Rust text, structured, encoding, directory and synchronization engines.
- `src-tauri/`: native commands, cancellation, trusted plan storage and atomic workspace persistence.
- `docs/`: [product specification](docs/PRD.md), [architecture](docs/ARCHITECTURE.md), [formats and safety](docs/SAFETY_AND_FORMATS.md), [roadmap](docs/ROADMAP.md).

There are no arbitrary limits on tabs, saved sessions, file counts or file sizes. Text editing and exact text comparison still load content into memory; directory hashing streams file bytes. Large-text positional paging and disk-backed database results are implemented in M14 development. Exact edit-distance text alignment, large-file editing, and a fully interruptible ordinary text-diff engine remain future work. Synchronization is atomic per file, not a transaction over an entire directory tree. See the format document for preserved metadata and recovery behavior.

Remaining scope includes variable-length binary edits, native workbook write-back/formatting, YAML/XML node write-back, directory three-way merge, disk-backed exact text alignment and large spreadsheet processing, remote/database synchronization, and signed updates. See the roadmap for details.

## License

[Apache License 2.0](LICENSE). Third-party dependencies retain their respective licenses. See [THIRD_PARTY.md](THIRD_PARTY.md) for the main components and the lockfiles for exact versions.
