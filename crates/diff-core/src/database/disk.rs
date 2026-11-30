//! A temporary disk-backed record index. Only one decoded row from each
//! source and one result row are needed by the comparison loop.
use super::*;
use rusqlite::{params, Connection, OpenFlags};
use std::io::{BufWriter, Write};
use std::path::Path;
use tempfile::{NamedTempFile, TempDir};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskSummary {
    pub schema: Vec<DbDifference>,
    pub left_rows: u64,
    pub right_rows: u64,
    pub equal_rows: u64,
    pub differences: u64,
    pub keys: Vec<String>,
    pub data_compared: bool,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskPage {
    pub total: u64,
    pub rows: Vec<DiskRowSummary>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskRowSummary {
    pub seq: u64,
    pub key: String,
    pub status: String,
    pub columns: Vec<String>,
    pub truncated: bool,
}

pub struct DiskResult {
    dir: TempDir,
    pub summary: DiskSummary,
    left: DbProfile,
    right: DbProfile,
    left_relation: String,
    right_relation: String,
    options: DbOptions,
}
fn open(dir: &TempDir) -> Result<Connection, String> {
    let conn = Connection::open_with_flags(
        dir.path().join("records.sqlite"),
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(err)?;
    // Private ephemeral files, bounded SQLite cache, no crash recovery promise.
    conn.execute_batch("PRAGMA cache_size=-4096; PRAGMA temp_store=FILE; PRAGMA journal_mode=DELETE; PRAGMA synchronous=NORMAL; PRAGMA trusted_schema=OFF;").map_err(err)?;
    Ok(conn)
}
fn open_read(dir: &TempDir) -> Result<Connection, String> {
    let conn = Connection::open_with_flags(
        dir.path().join("records.sqlite"),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(err)?;
    conn.execute_batch("PRAGMA cache_size=-4096; PRAGMA temp_store=FILE; PRAGMA query_only=ON;")
        .map_err(err)?;
    Ok(conn)
}
fn ingest(
    conn: &mut Connection,
    reader: &mut dyn DbReader,
    relation: &str,
    schema: &DbSchema,
    side: u8,
    keys: &[String],
    ignore: &[String],
    flag: &AtomicBool,
) -> Result<u64, String> {
    let tx = conn.transaction().map_err(err)?;
    let mut count = 0u64;
    {
        let mut stmt = tx
            .prepare("INSERT INTO records(side,key,payload) VALUES(?1,?2,?3)")
            .map_err(err)?;
        reader.stream_rows(relation, schema, flag, &mut |mut row| {
            cancelled(flag)?;
            let key = key_for(&row, keys)?;
            row.retain(|k, _| !ignore.contains(k));
            let payload = serde_json::to_string(&row).map_err(err)?;
            stmt.execute(params![side, key, payload]).map_err(|e| {
                if e.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation) {
                    format!("Duplicate comparison key: {key}")
                } else {
                    err(e)
                }
            })?;
            count += 1;
            Ok(())
        })?;
    }
    cancelled(flag)?;
    tx.commit().map_err(err)?;
    Ok(count)
}
fn next_record(cursor: &mut rusqlite::Rows<'_>) -> Result<Option<(String, String)>, String> {
    cursor
        .next()
        .map_err(err)?
        .map(|r| Ok((r.get(0).map_err(err)?, r.get(1).map_err(err)?)))
        .transpose()
}
fn preview(s: &str, max: usize) -> (String, bool) {
    if s.len() <= max {
        return (s.to_owned(), false);
    }
    let mut n = max;
    while !s.is_char_boundary(n) {
        n -= 1
    }
    (format!("{}…", &s[..n]), true)
}
pub fn compare_disk(
    left: DbRequest,
    right: DbRequest,
    options: DbOptions,
    flag: &AtomicBool,
) -> Result<DiskResult, String> {
    let Prepared {
        mut a,
        mut b,
        sa,
        sb,
        schema,
        keys,
    } = prepare(&left, &right, &options, flag)?;
    let dir = tempfile::Builder::new()
        .prefix("diff-ex-db-")
        .tempdir()
        .map_err(err)?;
    let mut conn = open(&dir)?;
    conn.execute_batch("CREATE TABLE records(side INTEGER NOT NULL,key TEXT NOT NULL,payload TEXT NOT NULL,PRIMARY KEY(side,key)) WITHOUT ROWID; CREATE TABLE differences(seq INTEGER PRIMARY KEY,full_key TEXT NOT NULL UNIQUE,status TEXT NOT NULL,search TEXT NOT NULL,key_preview TEXT NOT NULL,columns_preview TEXT NOT NULL,truncated INTEGER NOT NULL,payload TEXT NOT NULL);").map_err(err)?;
    let mut summary = DiskSummary {
        schema,
        left_rows: 0,
        right_rows: 0,
        equal_rows: 0,
        differences: 0,
        keys,
        data_compared: options.mode != "schema",
    };
    if summary.data_compared {
        summary.left_rows = ingest(
            &mut conn,
            &mut *a,
            &left.relation,
            &sa,
            0,
            &summary.keys,
            &options.ignore_columns,
            flag,
        )?;
        summary.right_rows = ingest(
            &mut conn,
            &mut *b,
            &right.relation,
            &sb,
            1,
            &summary.keys,
            &options.ignore_columns,
            flag,
        )?;
        drop(a);
        drop(b);
        // The payload is canonical JSON of a BTreeMap with typed values; exact
        // equality needs no deserialization. Key order is SQLite BINARY.
        let tx = conn.transaction().map_err(err)?;
        {
            let mut left_stmt = tx
                .prepare("SELECT key,payload FROM records WHERE side=0 ORDER BY key")
                .map_err(err)?;
            let mut right_stmt = tx
                .prepare("SELECT key,payload FROM records WHERE side=1 ORDER BY key")
                .map_err(err)?;
            let mut left_cursor = left_stmt.query([]).map_err(err)?;
            let mut right_cursor = right_stmt.query([]).map_err(err)?;
            let mut a = next_record(&mut left_cursor)?;
            let mut b = next_record(&mut right_cursor)?;
            let mut insert=tx.prepare("INSERT INTO differences(full_key,status,search,key_preview,columns_preview,truncated,payload) VALUES(?1,?2,?3,?4,?5,?6,?7)").map_err(err)?;
            loop {
                cancelled(flag)?;
                let order = match (&a, &b) {
                    (Some(l), Some(r)) => l.0.cmp(&r.0),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => break,
                };
                let (key, l, r) = match order {
                    std::cmp::Ordering::Less => {
                        let (k, v) = a.take().unwrap();
                        a = next_record(&mut left_cursor)?;
                        (k, Some(v), None)
                    }
                    std::cmp::Ordering::Greater => {
                        let (k, v) = b.take().unwrap();
                        b = next_record(&mut right_cursor)?;
                        (k, None, Some(v))
                    }
                    std::cmp::Ordering::Equal => {
                        let (k, v) = a.take().unwrap();
                        let (_, w) = b.take().unwrap();
                        a = next_record(&mut left_cursor)?;
                        b = next_record(&mut right_cursor)?;
                        (k, Some(v), Some(w))
                    }
                };
                if l == r {
                    summary.equal_rows += 1;
                    continue;
                }
                let left = l
                    .map(|v| serde_json::from_str::<Row>(&v).map_err(err))
                    .transpose()?;
                let right = r
                    .map(|v| serde_json::from_str::<Row>(&v).map_err(err))
                    .transpose()?;
                if let Some(diff) = row_difference(key, left, right) {
                    let search = format!("{} {}", diff.key, diff.columns.join(" ")).to_lowercase();
                    let display = serde_json::from_str::<Vec<DbValue>>(&diff.key)
                        .map_err(err)?
                        .into_iter()
                        .map(|v| v.value)
                        .collect::<Vec<_>>()
                        .join(" | ");
                    let (key_preview, key_cut) = preview(&display, 2048);
                    let mut columns_preview = Vec::new();
                    let mut truncated = key_cut || diff.columns.len() > 64;
                    for name in diff.columns.iter().take(64) {
                        let (v, cut) = preview(name, 256);
                        truncated |= cut;
                        columns_preview.push(v);
                    }
                    insert
                        .execute(params![
                            diff.key,
                            diff.status,
                            search,
                            key_preview,
                            serde_json::to_string(&columns_preview).map_err(err)?,
                            truncated,
                            serde_json::to_string(&diff).map_err(err)?
                        ])
                        .map_err(err)?;
                    summary.differences += 1;
                }
            }
        }
        cancelled(flag)?;
        tx.commit().map_err(err)?;
        conn.execute_batch(
            "DROP TABLE records; CREATE INDEX difference_status ON differences(status,seq);",
        )
        .map_err(err)?;
    }
    cancelled(flag)?;
    drop(conn);
    // Passwords remain outside this result. Profiles contain no secrets.
    Ok(DiskResult {
        dir,
        summary,
        left: left.profile,
        right: right.profile,
        left_relation: left.relation,
        right_relation: right.relation,
        options,
    })
}
impl DiskResult {
    pub(crate) fn sync_sources(&self) -> (DbProfile, DbProfile, String, String, DbOptions) {
        (
            self.left.clone(),
            self.right.clone(),
            self.left_relation.clone(),
            self.right_relation.clone(),
            self.options.clone(),
        )
    }
    pub(crate) fn visit_differences(
        &self,
        flag: &AtomicBool,
        mut visitor: impl FnMut(DbRowDifference) -> Result<(), String>,
    ) -> Result<(), String> {
        let conn = open_read(&self.dir)?;
        let mut stmt = conn
            .prepare("SELECT payload FROM differences ORDER BY seq")
            .map_err(err)?;
        let mut rows = stmt.query([]).map_err(err)?;
        while let Some(row) = rows.next().map_err(err)? {
            cancelled(flag)?;
            let text: String = row.get(0).map_err(err)?;
            visitor(serde_json::from_str(&text).map_err(err)?)?;
        }
        Ok(())
    }
    pub(crate) fn verify_retained(
        &self,
        after: &Self,
        direction: &str,
        flag: &AtomicBool,
    ) -> Result<(), String> {
        let a = open_read(&self.dir)?;
        let b = open_read(&after.dir)?;
        let mut sa = a
            .prepare("SELECT payload FROM differences WHERE status=?1 ORDER BY seq")
            .map_err(err)?;
        let mut sb = b
            .prepare("SELECT payload FROM differences ORDER BY seq")
            .map_err(err)?;
        let retained = if direction == "leftToRight" {
            "rightOnly"
        } else {
            "leftOnly"
        };
        let mut ar = sa.query([retained]).map_err(err)?;
        let mut br = sb.query([]).map_err(err)?;
        loop {
            cancelled(flag)?;
            match (ar.next().map_err(err)?, br.next().map_err(err)?) {
                (None, None) => return Ok(()),
                (Some(l), Some(r)) => {
                    let expected: DbRowDifference =
                        serde_json::from_str(&l.get::<_, String>(0).map_err(err)?).map_err(err)?;
                    let actual: DbRowDifference =
                        serde_json::from_str(&r.get::<_, String>(0).map_err(err)?).map_err(err)?;
                    let value = if direction == "leftToRight" {
                        expected.right
                    } else {
                        expected.left
                    };
                    if actual.key != expected.key || actual.left.is_some() || actual.right != value
                    {
                        return Err("Retained row changed.".into());
                    }
                }
                _ => return Err("Retained row count changed.".into()),
            }
        }
    }
    pub(crate) fn match_differences(&self, other: &Self, flag: &AtomicBool) -> Result<(), String> {
        let a = open_read(&self.dir)?;
        let b = open_read(&other.dir)?;
        let mut sa = a
            .prepare("SELECT payload FROM differences ORDER BY seq")
            .map_err(err)?;
        let mut sb = b
            .prepare("SELECT payload FROM differences ORDER BY seq")
            .map_err(err)?;
        let mut ar = sa.query([]).map_err(err)?;
        let mut br = sb.query([]).map_err(err)?;
        loop {
            cancelled(flag)?;
            match (ar.next().map_err(err)?, br.next().map_err(err)?) {
                (None, None) => return Ok(()),
                (Some(l), Some(r))
                    if l.get::<_, String>(0).map_err(err)?
                        == r.get::<_, String>(0).map_err(err)? => {}
                _ => return Err("Compared records changed. Create a fresh preview.".into()),
            }
        }
    }
    pub fn page(
        &self,
        offset: u64,
        limit: u32,
        status: &str,
        query: &str,
    ) -> Result<DiskPage, String> {
        if limit == 0
            || limit > 1000
            || !["all", "different", "leftOnly", "rightOnly", "same"].contains(&status)
        {
            return Err("Invalid result page request.".into());
        }
        let conn = open_read(&self.dir)?;
        let offset = i64::try_from(offset).map_err(err)?;
        let q = query.to_lowercase();
        let total = if status == "all" && q.is_empty() {
            self.summary.differences
        } else {
            u64::try_from(conn.query_row("SELECT count(*) FROM differences WHERE (?1='all' OR status=?1) AND instr(search,?2)>0",params![status,q],|row|row.get::<_,i64>(0)).map_err(err)?).map_err(err)?
        };
        let direct = status == "all" && q.is_empty();
        let mut stmt=conn.prepare(if direct{"SELECT seq,key_preview,status,columns_preview,truncated FROM differences WHERE seq>?4 AND ?1='all' AND ?2='' ORDER BY seq LIMIT ?3"}else{"SELECT seq,key_preview,status,columns_preview,truncated FROM differences WHERE (?1='all' OR status=?1) AND instr(search,?2)>0 ORDER BY seq LIMIT ?3 OFFSET ?4"}).map_err(err)?;
        let mut raw = stmt.query(params![status, q, limit, offset]).map_err(err)?;
        let mut rows = Vec::new();
        while let Some(row) = raw.next().map_err(err)? {
            let columns: String = row.get(3).map_err(err)?;
            rows.push(DiskRowSummary {
                seq: u64::try_from(row.get::<_, i64>(0).map_err(err)?).map_err(err)?,
                key: row.get(1).map_err(err)?,
                status: row.get(2).map_err(err)?,
                columns: serde_json::from_str(&columns).map_err(err)?,
                truncated: row.get(4).map_err(err)?,
            });
        }
        Ok(DiskPage { total, rows })
    }
    pub fn detail(&self, seq: u64) -> Result<DbRowDifference, String> {
        let conn = open_read(&self.dir)?;
        let payload: String = conn
            .query_row(
                "SELECT payload FROM differences WHERE seq=?1",
                [i64::try_from(seq).map_err(err)?],
                |row| row.get(0),
            )
            .map_err(err)?;
        serde_json::from_str(&payload).map_err(err)
    }
    pub fn export(&self, path: &str, format: &str, flag: &AtomicBool) -> Result<(), String> {
        if !["json", "html"].contains(&format) {
            return Err("Unsupported report format.".into());
        }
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
        let meta = serde_json::json!({"version":1,"kind":"database","left":{"engine":self.left.engine,"relation":self.left_relation},"right":{"engine":self.right.engine,"relation":self.right_relation},"options":self.options,"summary":self.summary});
        let conn = open_read(&self.dir)?;
        let mut query = conn
            .prepare("SELECT payload FROM differences ORDER BY seq")
            .map_err(err)?;
        let mut rows = query.query([]).map_err(err)?;
        {
            let mut out = BufWriter::new(file.as_file_mut());
            if format == "html" {
                out.write_all(b"<!doctype html><meta charset=\"utf-8\"><title>Diff EX database report</title><style>body{font:14px system-ui;margin:28px}pre{white-space:pre-wrap;overflow-wrap:anywhere;border-bottom:1px solid #ddd;padding:12px}</style><h1>Diff EX database report</h1><pre>").map_err(err)?;
                out.write_all(
                    escape(&serde_json::to_string_pretty(&meta).map_err(err)?).as_bytes(),
                )
                .map_err(err)?;
                out.write_all(b"</pre><h2>Changed records</h2>")
                    .map_err(err)?;
            } else {
                out.write_all(b"{\"metadata\":").map_err(err)?;
                serde_json::to_writer(&mut out, &meta).map_err(err)?;
                out.write_all(b",\"rows\":[").map_err(err)?;
            }
            let mut first = true;
            while let Some(row) = rows.next().map_err(err)? {
                cancelled(flag)?;
                let data: String = row.get(0).map_err(err)?;
                if format == "html" {
                    out.write_all(b"<pre>").map_err(err)?;
                    out.write_all(escape(&data).as_bytes()).map_err(err)?;
                    out.write_all(b"</pre>\n").map_err(err)?;
                } else {
                    if !first {
                        out.write_all(b",").map_err(err)?
                    }
                    out.write_all(data.as_bytes()).map_err(err)?;
                    first = false;
                }
            }
            if format == "json" {
                out.write_all(b"]}\n").map_err(err)?
            }
            out.flush().map_err(err)?;
        }
        file.as_file().sync_all().map_err(err)?;
        cancelled(flag)?;
        file.persist_noclobber(&path)
            .map_err(|e| format!("Could not create new report: {}", e.error))?;
        Ok(())
    }
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn large_record_index_keeps_previews_bounded_and_full_details_exact() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("large-a.db");
        let b = dir.path().join("large-b.db");
        for (path, note) in [(&a, "A"), (&b, "B")] {
            let mut conn = Connection::open(path).unwrap();
            conn.execute_batch("CREATE TABLE items(id INTEGER PRIMARY KEY,note TEXT);")
                .unwrap();
            let tx = conn.transaction().unwrap();
            {
                let mut insert = tx.prepare("INSERT INTO items VALUES(?1,?2)").unwrap();
                let body = note.repeat(1024);
                for i in 0..50_000 {
                    insert.execute(params![i, body]).unwrap();
                }
            }
            tx.commit().unwrap();
        }
        let req = |p: &Path| DbRequest {
            profile: DbProfile {
                path: p.to_str().unwrap().into(),
                ..DbProfile::default()
            },
            secret: None,
            relation: "items".into(),
        };
        let disk = compare_disk(
            req(&a),
            req(&b),
            DbOptions::default(),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(disk.summary.differences, 50_000);
        let page = disk.page(49_950, 100, "all", "").unwrap();
        assert_eq!(page.rows.len(), 50);
        assert!(serde_json::to_string(&page).unwrap().len() < 10_000);
        let row = disk.detail(page.rows[0].seq).unwrap();
        assert_eq!(row.left.unwrap()["note"].value, "A".repeat(1024));
        assert_eq!(
            disk.page(0, 100, "different", "note").unwrap().total,
            50_000
        );
    }
    #[test]
    fn disk_rejects_duplicate_and_null_custom_keys() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        for p in [&a, &b] {
            let c = Connection::open(p).unwrap();
            c.execute_batch("CREATE TABLE items(id INTEGER PRIMARY KEY,k TEXT); INSERT INTO items VALUES(1,'same'),(2,'same');").unwrap();
        }
        let req = |p: &Path| DbRequest {
            profile: DbProfile {
                path: p.to_str().unwrap().into(),
                ..DbProfile::default()
            },
            secret: None,
            relation: "items".into(),
        };
        let opts = DbOptions {
            keys: vec!["k".into()],
            ..DbOptions::default()
        };
        let flag = AtomicBool::new(false);
        assert!(compare_disk(req(&a), req(&b), opts.clone(), &flag)
            .err()
            .unwrap()
            .contains("Duplicate comparison key"));
        Connection::open(&a)
            .unwrap()
            .execute_batch("UPDATE items SET k=NULL WHERE id=1;")
            .unwrap();
        assert!(compare_disk(req(&a), req(&b), opts, &flag)
            .err()
            .unwrap()
            .contains("NULL"));
    }
    #[test]
    fn disk_index_matches_memory_results_and_pages_and_exports() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.db");
        let b = dir.path().join("b.db");
        for (path, from, to) in [(&a, 0, 8000), (&b, 2000, 10000)] {
            let mut conn = Connection::open(path).unwrap();
            conn.execute_batch("CREATE TABLE items(id INTEGER PRIMARY KEY,note TEXT);")
                .unwrap();
            let tx = conn.transaction().unwrap();
            for i in from..to {
                tx.execute(
                    "INSERT INTO items VALUES(?1,?2)",
                    params![
                        i,
                        if path == &a || i % 2 == 0 {
                            "same"
                        } else {
                            "<changed>"
                        }
                    ],
                )
                .unwrap();
            }
            tx.commit().unwrap();
        }
        let req = |p: &Path| DbRequest {
            profile: DbProfile {
                path: p.to_str().unwrap().into(),
                ..DbProfile::default()
            },
            secret: None,
            relation: "items".into(),
        };
        let flag = AtomicBool::new(false);
        let disk = compare_disk(req(&a), req(&b), DbOptions::default(), &flag).unwrap();
        let mem = compare(req(&a), req(&b), DbOptions::default(), &flag).unwrap();
        assert_eq!(disk.summary.differences, mem.rows.len() as u64);
        assert_eq!(disk.summary.equal_rows, mem.equal_rows);
        let page = disk.page(100, 73, "all", "").unwrap();
        let details = page
            .rows
            .iter()
            .map(|r| disk.detail(r.seq).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            serde_json::to_value(&details).unwrap(),
            serde_json::to_value(&mem.rows[100..173]).unwrap()
        );
        assert_eq!(disk.page(0, 100, "leftOnly", "").unwrap().total, 2000);
        let output = dir.path().join("report.json");
        disk.export(output.to_str().unwrap(), "json", &flag)
            .unwrap();
        let report: Json = serde_json::from_slice(&std::fs::read(&output).unwrap()).unwrap();
        assert_eq!(report["rows"].as_array().unwrap().len(), mem.rows.len());
        assert!(disk
            .export(output.to_str().unwrap(), "json", &flag)
            .is_err());
        let html = dir.path().join("report.html");
        disk.export(html.to_str().unwrap(), "html", &flag).unwrap();
        assert!(!std::fs::read_to_string(html).unwrap().contains("<changed>"));
        assert!(compare_disk(
            req(&a),
            req(&b),
            DbOptions::default(),
            &AtomicBool::new(true)
        )
        .is_err());
        let temp = disk.dir.path().to_path_buf();
        drop(disk);
        assert!(!temp.exists());
    }
}
