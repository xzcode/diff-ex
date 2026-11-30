# M14 large-data baseline

Base: 82e8c525d0779bca3dd31f775db0d7094dc89f6c (M13 full CI passed).

## Implementation

- Database adapters expose stream_rows; shared prepare validates same engine, schema, keys and ignored columns. The legacy memory comparator remains for regression equivalence. Desktop compare_database_disk uses SQLite on disk, exact typed JSON payloads, unique key enforcement, streaming ordered cursors, bounded key/column previews, on-demand full detail, status/search paging and streamed JSON/HTML reports.
- large_text streams raw UTF-8 bytes with validated chunk boundaries, line hashes (including LF/CRLF and BOM), 512-byte previews and offsets, positional counts, paged line results and JSON differences preview report. CLI large-text uses the same engine, emits summary by default and streams a report to a new file if requested. No insertion/deletion alignment or editing in this mode.
- Tauri owns temporary indexes behind per-result IDs; stale responses are discarded by the UI. Closing or changing sources removes owned indexes; normal app exit cancels jobs and clears completed indexes. Temporary storage may remain on crash/forced exit and may contain sensitive data. No source writes. Native exports create only new files.
- 14 comparison workspaces, 5 themes, 12 languages, 508 messages. Browser preview shows native-only boundaries rather than simulating results; workspace persists descriptors only.

## Verification

Local TypeScript check and 58 frontend tests passed. Tests added for 100,000 indexed lines, multibyte UTF-8 across chunk boundaries, long-line preview truncation, exact line ending distinctions, 50,000 differing database records per side (1 KiB values), equivalence to memory results, on-demand record details, filtered paging, duplicate/null keys, safe streaming reports, cleanup and cancellation. Live database fixture checks compare disk results against the existing engine for MySQL/MariaDB/PostgreSQL/MongoDB; SQLite uses real files. First CI identified missing optional rusqlite statement-cache feature and unsupported direct u64 bindings; fixed by ordinary prepared statements and checked signed conversions without changing dependencies. Full corrected CI is authoritative for actual native test results.

## Boundaries

No arbitrary file/row-count quota, but available disk, SQLite representation, driver buffers and individual large rows can constrain use. The new positional mode is not exact edit-distance alignment, does not support non-UTF-8 or CR-only line splitting, and does not edit source files. Normal text/structured/workbook editors remain memory-based. Exported reports include sensitive data and local temp indexes are not encrypted. Native UI end-to-end page interaction and a new public release require separate confirmation. Do not move the published preview tag.

Next: M15 safe synchronization and release improvements; exact large-text edit alignment, external workbook/structured processing and advanced write-back remain follow-ups.

## Final status

[Full M14 CI](https://github.com/xzcode/diff-ex/actions/runs/46364499272) passed 60 Rust and 58 frontend tests, live database/SFTP checks, native IPC compilation, CLI and Chromium. Master advanced to 47c753a1a0aa781b1242e1b81b93576edb5af59e. [Master desktop builds](https://github.com/xzcode/diff-ex/actions/runs/46365336192) succeeded on Windows/macOS/Linux.
