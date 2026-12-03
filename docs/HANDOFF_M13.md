# M13 editing baseline handoff

Base: 110b172d4afbac31565a9c908ce02d2aff4b844f (public preview verified).

- Rust binary_edit: full BLAKE3 fingerprint, sparse unique ordered preimage patches, cancellation, streaming output, no overwrite, no source mutation. Tauri commands fingerprint_binary_asset and export_binary_copy.
- Binary workspace: choose target side, edit byte, copy overlapping page, undo/redo, draft restoration, export new file. No whole-file draft statistics; original scan disabled during editing. Native only.
- Table workspace: detach one side as text values, match actual worksheet coordinates and aligned rows/columns; edit cell, copy opposite cell or row, append unmatched source row when all target columns map, add/delete rows, undo/redo, export UTF-8 CSV/TSV (optional BOM). Explicit formula-like warning. Browser supports real download and restored detached drafts. Workbook formatting/formulas/sheet offsets are not serialized; no XLSX writeback. Native export refuses existing target files. 
- Optional persisted draft fields are compatible with workspace v1. Dirty flags participate in close confirmations; source changes require discard confirmation. Draft content persists, undo/redo history does not. 497 UI keys in all 12 locales.
- Local TypeScript and 57 frontend tests passed; CI verifies native core, Tauri command check, all previous integration fixtures and Chromium table editing/export smoke. Do not claim native desktop UI acceptance or public release until actually observed.

Remaining scope: variable-length editing, binary range alignment, table column operations/real workbook roundtrip, YAML/XML node edits, archive members and full M14/M15 performance/sync/update work. Memory scales with patch count and loaded table rows.

The first full CI passed native core, desktop command checks, CLI and all database/SFTP fixtures, but Chromium revealed a blur race in coordinate-based cell editing: the prior cell value could be prepended to the typed replacement. Fixed by resolving coordinate updates synchronously on input; the smoke test now asserts the exact textarea value before applying. A standalone paged draft view permits continued review/edit/export even when the original browser files are unavailable or alignment is invalid. Replacing the opposite source retains the independent draft; replacing the edited source requires explicit discard.

## Final M13 status

[Corrected full CI](https://github.com/xzcode/ex-diff/actions/runs/46342127997) passed, including the exact table-edit input and restored draft CSV download. Source and documentation were fast-forwarded into master at 82e8c525d0779bca3dd31f775db0d7094dc89f6c. No public release asset was replaced.
