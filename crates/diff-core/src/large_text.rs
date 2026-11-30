//! Disk-backed positional line comparison. Never reads a complete file or
//! complete line into RAM. UTF-8 validation and BLAKE3 run over the byte stream.
//! Line alignment is positional (not Myers/edit-distance).
use crate::assets::{open_verified, verify_asset, AssetRef};
use crate::files::{cancelled, same_metadata};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::io::{BufWriter, Read, Write};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use tempfile::{NamedTempFile, TempDir};

const PREVIEW: usize = 512;
const CHUNK: usize = 128 * 1024;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub left_lines: u64,
    pub right_lines: u64,
    pub equal_lines: u64,
    pub changed: u64,
    pub left_only: u64,
    pub right_only: u64,
    pub left_bytes: u64,
    pub right_bytes: u64,
    pub left_fingerprint: String,
    pub right_fingerprint: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub offset: u64,
    pub bytes: u64,
    pub preview: String,
    pub truncated: bool,
    pub ending: String,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinePair {
    pub line: u64,
    pub status: String,
    pub left: Option<Line>,
    pub right: Option<Line>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub total: u64,
    pub rows: Vec<LinePair>,
}
pub struct ResultIndex {
    dir: TempDir,
    pub summary: Summary,
}
fn connection(dir: &TempDir) -> Result<Connection, String> {
    let conn = Connection::open_with_flags(
        dir.path().join("lines.sqlite"),
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(err)?;
    conn.execute_batch("PRAGMA cache_size=-4096; PRAGMA temp_store=FILE; PRAGMA journal_mode=DELETE; PRAGMA synchronous=NORMAL; PRAGMA trusted_schema=OFF;").map_err(err)?;
    Ok(conn)
}
fn open_read(dir: &TempDir) -> Result<Connection, String> {
    let conn = Connection::open_with_flags(
        dir.path().join("lines.sqlite"),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(err)?;
    conn.execute_batch("PRAGMA cache_size=-4096; PRAGMA temp_store=FILE; PRAGMA query_only=ON;")
        .map_err(err)?;
    Ok(conn)
}
struct LineBuilder {
    start: u64,
    length: u64,
    hash: blake3::Hasher,
    preview: Vec<u8>,
    last: [u8; 2],
}
impl LineBuilder {
    fn new(start: u64) -> Self {
        Self {
            start,
            length: 0,
            hash: blake3::Hasher::new(),
            preview: Vec::with_capacity(PREVIEW),
            last: [0; 2],
        }
    }
    fn push(&mut self, bytes: &[u8]) {
        self.hash.update(bytes);
        self.length += bytes.len() as u64;
        let n = (PREVIEW - self.preview.len()).min(bytes.len());
        self.preview.extend_from_slice(&bytes[..n]);
        if bytes.len() >= 2 {
            self.last.copy_from_slice(&bytes[bytes.len() - 2..])
        } else if let Some(&b) = bytes.first() {
            self.last = [self.last[1], b]
        }
    }
    fn finish(self) -> (Line, String) {
        let ending = if self.last[1] == b'\n' {
            if self.length >= 2 && self.last[0] == b'\r' {
                "crlf"
            } else {
                "lf"
            }
        } else {
            "none"
        };
        let truncated = self.length > self.preview.len() as u64;
        let mut preview = self.preview;
        if !truncated && ending != "none" {
            preview.truncate(preview.len() - if ending == "crlf" { 2 } else { 1 });
        }
        // A byte preview can end in the middle of a valid UTF-8 character.
        // Truncate only the incomplete final sequence, never alter full-line hash.
        let valid = match std::str::from_utf8(&preview) {
            Ok(s) => s,
            Err(e) => std::str::from_utf8(&preview[..e.valid_up_to()]).unwrap_or(""),
        };
        (
            Line {
                offset: self.start,
                bytes: self.length,
                preview: valid.to_owned(),
                truncated,
                ending: ending.into(),
            },
            self.hash.finalize().to_hex().to_string(),
        )
    }
}
// Check UTF-8 across chunk boundaries with at most three carry bytes.
fn check_utf8(carry: &mut Vec<u8>, bytes: &[u8]) -> Result<(), String> {
    if bytes.contains(&0) {
        return Err("Large text mode supports UTF-8 text without NUL bytes. Use binary comparison for other encodings.".into());
    }
    let mut joined = Vec::with_capacity(carry.len() + bytes.len());
    joined.extend_from_slice(carry);
    joined.extend_from_slice(bytes);
    carry.clear();
    if let Err(e) = std::str::from_utf8(&joined) {
        if e.error_len().is_some() {
            return Err("Invalid UTF-8 in large text mode. Use text compare with the correct encoding or binary compare.".into());
        }
        carry.extend_from_slice(&joined[e.valid_up_to()..]);
    }
    Ok(())
}
fn scan(
    conn: &mut Connection,
    asset: &AssetRef,
    side: u8,
    flag: &AtomicBool,
) -> Result<(u64, String), String> {
    let mut source = open_verified(asset)?;
    let before = source.metadata().map_err(err)?;
    let tx = conn.transaction().map_err(err)?;
    let mut line = LineBuilder::new(0);
    let mut count = 0u64;
    let mut offset = 0u64;
    let mut hash = blake3::Hasher::new();
    let mut bytes = vec![0; CHUNK];
    let mut carry = Vec::new();
    {
        let mut stmt = tx
            .prepare("INSERT INTO lines(side,number,digest,payload) VALUES(?1,?2,?3,?4)")
            .map_err(err)?;
        let mut emit = |line: LineBuilder| -> Result<(), String> {
            count += 1;
            let (record, digest) = line.finish();
            stmt.execute(params![
                side,
                i64::try_from(count).map_err(err)?,
                digest,
                serde_json::to_string(&record).map_err(err)?
            ])
            .map_err(err)?;
            Ok(())
        };
        loop {
            cancelled(flag)?;
            let n = source.read(&mut bytes).map_err(err)?;
            if n == 0 {
                break;
            }
            let data = &bytes[..n];
            check_utf8(&mut carry, data)?;
            hash.update(data);
            let mut start = 0;
            for (i, &b) in data.iter().enumerate() {
                if b == b'\n' {
                    line.push(&data[start..=i]);
                    let next = offset + i as u64 + 1;
                    emit(std::mem::replace(&mut line, LineBuilder::new(next)))?;
                    start = i + 1;
                }
            }
            line.push(&data[start..]);
            offset += n as u64;
        }
        if !carry.is_empty() {
            return Err("Incomplete UTF-8 at the end of the file.".into());
        }
        if line.length > 0 {
            emit(line)?
        }
    }
    if offset != asset.size || !same_metadata(&before, &source.metadata().map_err(err)?) {
        return Err("Source changed during indexing.".into());
    }
    verify_asset(asset)?;
    cancelled(flag)?;
    tx.commit().map_err(err)?;
    Ok((count, hash.finalize().to_hex().to_string()))
}
fn read_row(rows: &mut rusqlite::Rows<'_>) -> Result<Option<(u64, String, String)>, String> {
    rows.next()
        .map_err(err)?
        .map(|r| {
            Ok((
                u64::try_from(r.get::<_, i64>(0).map_err(err)?).map_err(err)?,
                r.get(1).map_err(err)?,
                r.get(2).map_err(err)?,
            ))
        })
        .transpose()
}
pub fn compare(
    left: &AssetRef,
    right: &AssetRef,
    flag: &AtomicBool,
) -> Result<ResultIndex, String> {
    cancelled(flag)?;
    let dir = tempfile::Builder::new()
        .prefix("diff-ex-lines-")
        .tempdir()
        .map_err(err)?;
    let mut conn = connection(&dir)?;
    conn.execute_batch("CREATE TABLE lines(side INTEGER NOT NULL,number INTEGER NOT NULL,digest TEXT NOT NULL,payload TEXT NOT NULL,PRIMARY KEY(side,number)) WITHOUT ROWID; CREATE TABLE results(number INTEGER PRIMARY KEY,status TEXT NOT NULL,payload TEXT NOT NULL);").map_err(err)?;
    let (left_lines, left_fingerprint) = scan(&mut conn, left, 0, flag)?;
    let (right_lines, right_fingerprint) = scan(&mut conn, right, 1, flag)?;
    let mut summary = Summary {
        left_lines,
        right_lines,
        equal_lines: 0,
        changed: 0,
        left_only: 0,
        right_only: 0,
        left_bytes: left.size,
        right_bytes: right.size,
        left_fingerprint,
        right_fingerprint,
    };
    let tx = conn.transaction().map_err(err)?;
    {
        let mut a = tx
            .prepare("SELECT number,digest,payload FROM lines WHERE side=0 ORDER BY number")
            .map_err(err)?;
        let mut b = tx
            .prepare("SELECT number,digest,payload FROM lines WHERE side=1 ORDER BY number")
            .map_err(err)?;
        let mut ar = a.query([]).map_err(err)?;
        let mut br = b.query([]).map_err(err)?;
        let mut out = tx
            .prepare("INSERT INTO results(number,status,payload) VALUES(?1,?2,?3)")
            .map_err(err)?;
        for number in 1..=left_lines.max(right_lines) {
            cancelled(flag)?;
            let l = read_row(&mut ar)?;
            let r = read_row(&mut br)?;
            if l.as_ref().is_some_and(|v| v.0 != number)
                || r.as_ref().is_some_and(|v| v.0 != number)
            {
                return Err("Inconsistent line index.".into());
            }
            let status = match (&l, &r) {
                (Some(l), Some(r)) if l.1 == r.1 => {
                    summary.equal_lines += 1;
                    "same"
                }
                (Some(_), Some(_)) => {
                    summary.changed += 1;
                    "different"
                }
                (Some(_), None) => {
                    summary.left_only += 1;
                    "leftOnly"
                }
                (None, Some(_)) => {
                    summary.right_only += 1;
                    "rightOnly"
                }
                _ => return Err("Incomplete line index.".into()),
            };
            let pair = LinePair {
                line: number,
                status: status.into(),
                left: l
                    .map(|v| serde_json::from_str(&v.2).map_err(err))
                    .transpose()?,
                right: r
                    .map(|v| serde_json::from_str(&v.2).map_err(err))
                    .transpose()?,
            };
            out.execute(params![
                i64::try_from(number).map_err(err)?,
                status,
                serde_json::to_string(&pair).map_err(err)?
            ])
            .map_err(err)?;
        }
    }
    cancelled(flag)?;
    tx.commit().map_err(err)?;
    conn.execute_batch("DROP TABLE lines; CREATE INDEX result_status ON results(status,number);")
        .map_err(err)?;
    verify_asset(left)?;
    verify_asset(right)?;
    cancelled(flag)?;
    drop(conn);
    Ok(ResultIndex { dir, summary })
}
impl ResultIndex {
    pub fn page(&self, offset: u64, limit: u32, filter: &str) -> Result<Page, String> {
        if limit == 0
            || limit > 1000
            || ![
                "all",
                "changed",
                "same",
                "different",
                "leftOnly",
                "rightOnly",
            ]
            .contains(&filter)
        {
            return Err("Invalid line page request.".into());
        }
        let total = match filter {
            "all" => self.summary.left_lines.max(self.summary.right_lines),
            "changed" => self.summary.changed + self.summary.left_only + self.summary.right_only,
            "same" => self.summary.equal_lines,
            "different" => self.summary.changed,
            "leftOnly" => self.summary.left_only,
            "rightOnly" => self.summary.right_only,
            _ => unreachable!(),
        };
        let conn = open_read(&self.dir)?;
        let mut stmt=conn.prepare(if filter=="all"{"SELECT payload FROM results WHERE number>?3 AND ?1='all' ORDER BY number LIMIT ?2"}else{"SELECT payload FROM results WHERE (?1='changed' AND status!='same') OR status=?1 ORDER BY number LIMIT ?2 OFFSET ?3"}).map_err(err)?;
        let mut rows = stmt
            .query(params![filter, limit, i64::try_from(offset).map_err(err)?])
            .map_err(err)?;
        let mut result = Vec::new();
        while let Some(row) = rows.next().map_err(err)? {
            let data: String = row.get(0).map_err(err)?;
            result.push(serde_json::from_str(&data).map_err(err)?)
        }
        Ok(Page {
            total,
            rows: result,
        })
    }
    pub fn line(&self, number: u64) -> Result<LinePair, String> {
        let conn = open_read(&self.dir)?;
        let data: Option<String> = conn
            .query_row(
                "SELECT payload FROM results WHERE number=?1",
                [i64::try_from(number).map_err(err)?],
                |r| r.get(0),
            )
            .optional()
            .map_err(err)?;
        serde_json::from_str(&data.ok_or("Line does not exist.")?).map_err(err)
    }
    /// A compact report of positional differences with previews, not a patch
    /// or full replacement text. Streaming avoids a giant JSON IPC response.
    pub fn export(&self, path: &str, flag: &AtomicBool) -> Result<(), String> {
        let target = Path::new(path);
        let parent = target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let path = std::fs::canonicalize(parent)
            .map_err(err)?
            .join(target.file_name().ok_or("Choose a report path.")?);
        if std::fs::symlink_metadata(&path).is_ok() {
            return Err("Choose a new report filename. Existing files are protected.".into());
        }
        let mut file = NamedTempFile::new_in(path.parent().ok_or("Invalid report destination.")?)
            .map_err(err)?;
        let conn = open_read(&self.dir)?;
        let mut query = conn
            .prepare("SELECT payload FROM results WHERE status!='same' ORDER BY number")
            .map_err(err)?;
        let mut rows = query.query([]).map_err(err)?;
        {
            let mut out = BufWriter::new(file.as_file_mut());
            out.write_all(
                b"{\"version\":1,\"kind\":\"largeText\",\"alignment\":\"position\",\"summary\":",
            )
            .map_err(err)?;
            serde_json::to_writer(&mut out, &self.summary).map_err(err)?;
            out.write_all(b",\"rows\":[").map_err(err)?;
            let mut first = true;
            while let Some(row) = rows.next().map_err(err)? {
                cancelled(flag)?;
                let data: String = row.get(0).map_err(err)?;
                if !first {
                    out.write_all(b",").map_err(err)?
                }
                first = false;
                out.write_all(data.as_bytes()).map_err(err)?
            }
            out.write_all(b"]}\n").map_err(err)?;
            out.flush().map_err(err)?;
        }
        file.as_file().sync_all().map_err(err)?;
        cancelled(flag)?;
        file.persist_noclobber(&path)
            .map_err(|e| format!("Could not create new report: {}", e.error))?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::inspect_asset;
    use std::fs;
    #[test]
    fn lines_across_chunks_utf8_and_exact_endings() {
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("a");
        let b = d.path().join("b");
        // Split a multibyte character exactly across the streaming boundary.
        let prefix = "x".repeat(CHUNK - 1);
        let long = format!("{prefix}中文");
        fs::write(&a, format!("{long}\r\nsame\nlast")).unwrap();
        fs::write(&b, format!("{long}\nsame\nlast\nextra\n")).unwrap();
        let l = inspect_asset(a.to_str().unwrap()).unwrap();
        let r = inspect_asset(b.to_str().unwrap()).unwrap();
        let flag = AtomicBool::new(false);
        let result = compare(&l, &r, &flag).unwrap();
        assert_eq!(
            (
                result.summary.left_lines,
                result.summary.right_lines,
                result.summary.changed,
                result.summary.equal_lines,
                result.summary.right_only
            ),
            (3, 4, 2, 1, 1)
        );
        let row = result.line(1).unwrap();
        assert!(row.left.as_ref().unwrap().truncated);
        assert_eq!(row.left.as_ref().unwrap().ending, "crlf");
        assert_eq!(row.left.as_ref().unwrap().bytes, (long.len() + 2) as u64);
        assert_eq!(result.page(1, 1, "changed").unwrap().rows[0].line, 3);
        let path = d.path().join("report.json");
        result.export(path.to_str().unwrap(), &flag).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(json["rows"].as_array().unwrap().len(), 3);
        assert!(result.export(path.to_str().unwrap(), &flag).is_err());
        let temp = result.dir.path().to_path_buf();
        drop(result);
        assert!(!temp.exists());
    }
    #[test]
    fn empty_and_invalid_utf8_and_cancellation() {
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("a");
        let b = d.path().join("b");
        fs::write(&a, b"").unwrap();
        fs::write(&b, b"\n").unwrap();
        let l = inspect_asset(a.to_str().unwrap()).unwrap();
        let r = inspect_asset(b.to_str().unwrap()).unwrap();
        assert_eq!(
            compare(&l, &r, &AtomicBool::new(false))
                .unwrap()
                .summary
                .right_only,
            1
        );
        assert!(compare(&l, &r, &AtomicBool::new(true)).is_err());
        fs::write(&b, [0xff, 0x80]).unwrap();
        assert!(compare(
            &l,
            &inspect_asset(b.to_str().unwrap()).unwrap(),
            &AtomicBool::new(false)
        )
        .is_err());
    }
    #[test]
    fn large_line_index_is_pageable() {
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("a");
        let b = d.path().join("b");
        for p in [&a, &b] {
            let mut out = BufWriter::new(fs::File::create(p).unwrap());
            for i in 0..100_000 {
                writeln!(out, "record {i}").unwrap();
            }
            out.flush().unwrap()
        }
        let result = compare(
            &inspect_asset(a.to_str().unwrap()).unwrap(),
            &inspect_asset(b.to_str().unwrap()).unwrap(),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(result.summary.equal_lines, 100_000);
        assert_eq!(result.page(99_950, 100, "all").unwrap().rows.len(), 50);
        assert_eq!(result.page(0, 100, "changed").unwrap().total, 0);
    }
}
