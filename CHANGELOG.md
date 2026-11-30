# Changelog

## 0.1.1-preview.1 — candidate: editing, large data and safe copy synchronization

- Native length-preserving binary copy editing with full source fingerprint and atomic no-overwrite export.
- Detached table cell/row editing, keyed merges, add/delete rows, undo/redo, UTF-8 CSV/TSV export and local draft recovery.
- Twelve-language editing controls and regression coverage.
- Disk-backed database comparison with streamed ingestion, bounded page summaries, on-demand details and full streaming report exports.
- Read-only positional UTF-8 large-text comparison and CLI, line previews, line navigation, cancellation and temporary index ownership.
- SQLite directional synchronized database copies with preview, fresh comparison, parameterized transaction, output verification and no overwrite of either original.
- SFTP missing regular-file copy with host pin, staging hash checks and explicit confirmation.
- User-triggered GitHub version checking and preview filtering; manual download/installation.

Candidate limitations: server database DDL/DML synchronization, remote overwrite and bulk mirror, exact disk-backed edit-distance alignment, signed automatic updates and full stable-release acceptance remain pending. Publication requires the full CI and installed-platform smoke gates.

## 0.1.0-preview.1 — first public preview

- Offline text/code, recursive folder, JSON/YAML/XML, binary, raster image and CSV/Excel comparisons.
- Conservative three-way text merge and ZIP/TAR/GZIP/7z comparison.
- Git revisions and working tree, pinned read-only SSH/SFTP, Word/PDF extraction and optional PDF raster comparison.
- Read-only SQLite, MySQL/MariaDB, PostgreSQL and MongoDB relation comparison; CLI and batch reports.
- Five themes, twelve UI languages, local workspace recovery.
- Type-aware desktop file opens, single-instance request forwarding, `.diffexbatch` import/export and optional OS context menus.
- Reduced duplicate indexing allocations and cooperative pixel comparison.

Preview limitations: full large-file streaming text/record indexes, complete Word rendering, OCR, database/remote write-back and several advanced merge/sync features remain incomplete. Legacy DOC requires antiword and rendered PDF comparison requires Poppler. Windows installers are unsigned; macOS uses ad-hoc signing, not Apple notarization. Verify SHA-256 before installation and review the relevant OS security prompt. The Linux DEB install/start workflow and platform package checks are recorded in CI; do not infer full installed Windows/macOS UI acceptance from package builds.
