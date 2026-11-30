//! Conservative one-way SQLite synchronization into a new database copy.
//! Both originals stay read-only. No implicit DDL, deletes, triggers or cascades.
use super::*;
use rusqlite::{params_from_iter, types::Value, Connection, OpenFlags, OptionalExtension};
use std::path::Path;
use std::sync::Arc;
use tempfile::NamedTempFile;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub source: String,
    pub target: String,
    pub relation: String,
    pub inserts: u64,
    pub updates: u64,
    pub retained: u64,
}
pub struct Plan {
    comparison: Arc<disk::DiskResult>,
    source: DbRequest,
    target: DbRequest,
    pub preview: Preview,
    direction: String,
}
fn req(profile: DbProfile, relation: String) -> DbRequest {
    DbRequest {
        profile,
        relation,
        secret: None,
    }
}
fn validate_schema(request: &DbRequest, expected: &[String]) -> Result<DbSchema, String> {
    let mut reader = sqlite::Reader::open(request)?;
    let schema = reader.schema(&request.relation)?;
    if schema.primary_key.is_empty()
        || schema.primary_key != expected
        || schema.columns.iter().any(|c| c.extra != "hidden=0")
    {
        return Err(
            "Copy synchronization requires the real matching primary key and ordinary columns."
                .into(),
        );
    }
    // Refuse triggers and foreign keys touching this table, including incoming
    // references. No unreviewed side effects on other tables in the copy.
    let conn = Connection::open_with_flags(&request.profile.path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(err)?;
    let triggers: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type='trigger' AND tbl_name=?1",
            [&request.relation],
            |r| r.get(0),
        )
        .map_err(err)?;
    let fks:i64=conn.query_row("SELECT count(*) FROM pragma_table_list t JOIN pragma_foreign_key_list(t.name) f WHERE t.schema='main' AND t.type='table' AND (t.name=?1 COLLATE NOCASE OR f.\"table\"=?1 COLLATE NOCASE)",[&request.relation],|r|r.get(0)).map_err(err)?;
    if triggers != 0 || fks != 0 {
        return Err("Tables with triggers or incoming/outgoing foreign keys require manual synchronization.".into());
    }
    Ok(schema)
}
fn orient<'a>(row: &'a DbRowDifference, direction: &str) -> (Option<&'a Row>, Option<&'a Row>) {
    if direction == "leftToRight" {
        (row.left.as_ref(), row.right.as_ref())
    } else {
        (row.right.as_ref(), row.left.as_ref())
    }
}
pub fn prepare(
    comparison: Arc<disk::DiskResult>,
    direction: &str,
    flag: &AtomicBool,
) -> Result<Plan, String> {
    if !["leftToRight", "rightToLeft"].contains(&direction) {
        return Err("Choose a synchronization direction.".into());
    }
    let (left, right, lrel, rrel, options) = comparison.sync_sources();
    if left.engine != "sqlite"
        || right.engine != "sqlite"
        || lrel != rrel
        || options.mode != "both"
        || !options.keys.is_empty()
        || !options.ignore_columns.is_empty()
        || !comparison.summary.data_compared
        || comparison.summary.schema.iter().any(|d| d.status != "same")
    {
        return Err("SQLite copy synchronization requires identical table schemas, both comparison modes, automatic primary keys and no ignored columns.".into());
    }
    if same_file::is_same_file(&left.path, &right.path).map_err(err)? {
        return Err("Select different database files.".into());
    }
    let (source, target) = if direction == "leftToRight" {
        (req(left, lrel), req(right, rrel))
    } else {
        (req(right, rrel), req(left, lrel))
    };
    let sa = validate_schema(&source, &comparison.summary.keys)?;
    let sb = validate_schema(&target, &comparison.summary.keys)?;
    if compare_schema(&sa, &sb)?.iter().any(|d| d.status != "same") {
        return Err("Schema changed. Compare again.".into());
    }
    let mut preview = Preview {
        source: source.profile.path.clone(),
        target: target.profile.path.clone(),
        relation: source.relation.clone(),
        inserts: 0,
        updates: 0,
        retained: 0,
    };
    comparison.visit_differences(flag, |row| {
        match orient(&row, direction) {
            (Some(_), Some(_)) => preview.updates += 1,
            (Some(_), None) => preview.inserts += 1,
            (None, Some(_)) => preview.retained += 1,
            _ => return Err("Invalid difference.".into()),
        }
        Ok(())
    })?;
    if preview.inserts + preview.updates == 0 {
        return Err("No inserts or updates in this direction.".into());
    }
    Ok(Plan {
        comparison,
        source,
        target,
        preview,
        direction: direction.into(),
    })
}
fn from_hex(s: &str) -> Result<Vec<u8>, String> {
    if s.len() % 2 != 0 || !s.is_ascii() {
        return Err("Invalid binary value.".into());
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(err))
        .collect()
}
fn bind(v: &DbValue) -> Result<Value, String> {
    Ok(match v.kind.as_str() {
        "null" => Value::Null,
        "integer" => Value::Integer(v.value.parse().map_err(err)?),
        "real" => Value::Real(f64::from_bits(
            u64::from_str_radix(&v.value, 16).map_err(err)?,
        )),
        "string" => Value::Text(v.value.clone()),
        "binary" => Value::Blob(from_hex(&v.value)?),
        _ => {
            return Err(format!(
                "Unsupported SQLite value for write-back: {}",
                v.kind
            ))
        }
    })
}
fn values(row: &Row, names: &[String]) -> Result<Vec<Value>, String> {
    names
        .iter()
        .map(|n| bind(row.get(n).ok_or_else(|| format!("Missing column: {n}"))?))
        .collect()
}
fn sql_names(names: &[String]) -> Result<String, String> {
    Ok(names
        .iter()
        .map(|n| quote(n, '"'))
        .collect::<Result<Vec<_>, _>>()?
        .join(","))
}
fn sql_markers(n: usize) -> String {
    std::iter::repeat_n("?", n).collect::<Vec<_>>().join(",")
}
fn exact_diffs(
    a: &disk::DiskResult,
    b: &disk::DiskResult,
    flag: &AtomicBool,
) -> Result<(), String> {
    if a.summary.left_rows != b.summary.left_rows
        || a.summary.right_rows != b.summary.right_rows
        || a.summary.equal_rows != b.summary.equal_rows
        || a.summary.differences != b.summary.differences
        || serde_json::to_value(&a.summary.schema).map_err(err)?
            != serde_json::to_value(&b.summary.schema).map_err(err)?
    {
        return Err("Comparison changed. Create a fresh preview.".into());
    }
    a.match_differences(b, flag)
}
pub fn execute(plan: Plan, destination: &str, flag: &AtomicBool) -> Result<Preview, String> {
    cancelled(flag)?;
    let target = Path::new(destination);
    let parent = std::fs::canonicalize(
        target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )
    .map_err(err)?;
    let path = parent.join(
        target
            .file_name()
            .ok_or("Choose a new database filename.")?,
    );
    match std::fs::symlink_metadata(&path) {
        Ok(_) => return Err("Destination exists. Choose a new database filename.".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(err(e)),
    }
    // VACUUM INTO creates a consistent SQLite snapshot including WAL data,
    // rather than copying the main database file without its journal.
    let temp = NamedTempFile::new_in(&parent).map_err(err)?;
    let temp_path = temp
        .path()
        .to_str()
        .ok_or("Non-Unicode output path.")?
        .to_owned();
    {
        let conn = Connection::open_with_flags(
            &plan.target.profile.path,
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .map_err(err)?;
        conn.busy_timeout(std::time::Duration::from_secs(15))
            .map_err(err)?;
        conn.execute("VACUUM INTO ?1", [&temp_path]).map_err(err)?;
    }
    cancelled(flag)?;
    let mut copy = plan.target.clone();
    copy.profile.path = temp_path.clone();
    let fresh = if plan.direction == "leftToRight" {
        disk::compare_disk(
            plan.source.clone(),
            copy.clone(),
            DbOptions::default(),
            flag,
        )?
    } else {
        disk::compare_disk(
            copy.clone(),
            plan.source.clone(),
            DbOptions::default(),
            flag,
        )?
    };
    exact_diffs(&plan.comparison, &fresh, flag)?;
    let schema = validate_schema(&copy, &plan.comparison.summary.keys)?;
    let names = schema
        .columns
        .iter()
        .map(|c| c.name.clone())
        .collect::<Vec<_>>();
    let keys = &schema.primary_key;
    let nonkeys = names
        .iter()
        .filter(|n| !keys.contains(n))
        .cloned()
        .collect::<Vec<_>>();
    let table = quote(&copy.relation, '"')?;
    let insert = format!(
        "INSERT INTO {table} ({}) VALUES ({})",
        sql_names(&names)?,
        sql_markers(names.len())
    );
    let assignments = nonkeys
        .iter()
        .map(|n| quote(n, '"').map(|q| format!("{q}=?")))
        .collect::<Result<Vec<_>, _>>()?
        .join(",");
    let where_clause = keys
        .iter()
        .map(|n| quote(n, '"').map(|q| format!("{q} IS ?")))
        .collect::<Result<Vec<_>, _>>()?
        .join(" AND ");
    let update = format!("UPDATE {table} SET {assignments} WHERE {where_clause}");
    {
        let mut conn = Connection::open_with_flags(&temp_path, OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(err)?;
        conn.execute_batch(
            "PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON; PRAGMA journal_mode=DELETE;",
        )
        .map_err(err)?;
        let tx = conn.transaction().map_err(err)?;
        fresh.visit_differences(flag, |row| {
            cancelled(flag)?;
            let (source, target) = orient(&row, &plan.direction);
            if let Some(source) = source {
                let count = if let Some(old) = target {
                    if nonkeys.is_empty() {
                        return Err("No writable non-key columns.".into());
                    }
                    let mut args = values(source, &nonkeys)?;
                    args.extend(values(old, keys)?);
                    tx.execute(&update, params_from_iter(args)).map_err(err)?
                } else {
                    tx.execute(&insert, params_from_iter(values(source, &names)?))
                        .map_err(err)?
                };
                if count != 1 {
                    return Err("Unexpected affected row count.".into());
                }
            }
            Ok(())
        })?;
        cancelled(flag)?;
        tx.commit().map_err(err)?;
        let valid: String = conn
            .query_row("PRAGMA quick_check", [], |r| r.get(0))
            .map_err(err)?;
        if valid != "ok" {
            return Err(format!("Output database check failed: {valid}"));
        }
        let fk: Option<i64> = conn
            .query_row("SELECT 1 FROM pragma_foreign_key_check LIMIT 1", [], |r| {
                r.get(0)
            })
            .optional()
            .map_err(err)?;
        if fk.is_some() {
            return Err("Output database has foreign-key violations.".into());
        }
    }
    // Check the actual typed data after SQLite affinity/constraint processing.
    let after = disk::compare_disk(plan.source.clone(), copy, DbOptions::default(), flag)?;
    if after.summary.schema.iter().any(|d| d.status != "same")
        || after.summary.left_rows
            != if plan.direction == "leftToRight" {
                fresh.summary.left_rows
            } else {
                fresh.summary.right_rows
            }
        || after.summary.right_rows != after.summary.left_rows + plan.preview.retained
        || after.summary.differences != plan.preview.retained
    {
        return Err("Output verification failed or source changed. No output published.".into());
    }
    // Compare ordered retained rows in one streaming pass.
    fresh.verify_retained(&after, &plan.direction, flag)?;
    cancelled(flag)?;
    temp.as_file().sync_all().map_err(err)?;
    temp.persist_noclobber(&path)
        .map_err(|e| format!("Could not create new database: {}", e.error))?;
    Ok(plan.preview)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sqlite_copy_preserves_originals_and_retains_target_rows() {
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("a.db");
        let b = d.path().join("b.db");
        let out = d.path().join("new.db");
        for (p, data) in [
            (
                &a,
                "INSERT INTO items VALUES(1,'new',X'0102'),(2,'added',NULL)",
            ),
            (
                &b,
                "INSERT INTO items VALUES(1,'old',X'FF'),(3,'keep',NULL)",
            ),
        ] {
            let c = Connection::open(p).unwrap();
            c.execute_batch("CREATE TABLE items(id INTEGER PRIMARY KEY,note TEXT,payload BLOB);")
                .unwrap();
            c.execute_batch(data).unwrap();
        }
        let r = |p: &Path| {
            req(
                DbProfile {
                    path: p.to_str().unwrap().into(),
                    ..DbProfile::default()
                },
                "items".into(),
            )
        };
        let flag = AtomicBool::new(false);
        let comparison =
            Arc::new(disk::compare_disk(r(&a), r(&b), DbOptions::default(), &flag).unwrap());
        let plan = prepare(comparison.clone(), "leftToRight", &flag).unwrap();
        assert_eq!(
            (
                plan.preview.inserts,
                plan.preview.updates,
                plan.preview.retained
            ),
            (1, 1, 1)
        );
        let before = std::fs::read(&b).unwrap();
        execute(plan, out.to_str().unwrap(), &flag).unwrap();
        assert_eq!(std::fs::read(&b).unwrap(), before);
        let result = compare(r(&a), r(&out), DbOptions::default(), &flag).unwrap();
        assert_eq!(result.rows.len(), 1);
        assert_eq!(result.rows[0].status, "rightOnly");
        assert!(execute(
            prepare(comparison.clone(), "leftToRight", &flag).unwrap(),
            out.to_str().unwrap(),
            &flag
        )
        .is_err());
        Connection::open(&a)
            .unwrap()
            .execute("UPDATE items SET note='stale' WHERE id=1", [])
            .unwrap();
        let failed = d.path().join("failed.db");
        assert!(execute(
            prepare(comparison, "leftToRight", &flag).unwrap(),
            failed.to_str().unwrap(),
            &flag
        )
        .is_err());
        assert!(!failed.exists());
    }
    #[test]
    fn reverse_copy_reads_wal_snapshot_and_refuses_schema_hazards() {
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("left.db");
        let b = d.path().join("right.db");
        let out = d.path().join("reverse.db");
        let ca = Connection::open(&a).unwrap();
        let cb = Connection::open(&b).unwrap();
        for c in [&ca, &cb] {
            c.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE items(id INTEGER PRIMARY KEY,note TEXT); CREATE TABLE unrelated(id INTEGER PRIMARY KEY,note TEXT);").unwrap();
        }
        ca.execute_batch("INSERT INTO items VALUES(1,'old'),(2,'keep'); INSERT INTO unrelated VALUES(1,'left WAL');").unwrap();
        cb.execute_batch("INSERT INTO items VALUES(1,'new'),(3,'added'); INSERT INTO unrelated VALUES(1,'right WAL');").unwrap();
        let r = |p: &Path| {
            req(
                DbProfile {
                    path: p.to_str().unwrap().into(),
                    ..DbProfile::default()
                },
                "items".into(),
            )
        };
        let flag = AtomicBool::new(false);
        let comp = Arc::new(disk::compare_disk(r(&a), r(&b), DbOptions::default(), &flag).unwrap());
        let plan = prepare(comp.clone(), "rightToLeft", &flag).unwrap();
        assert_eq!(
            (
                plan.preview.inserts,
                plan.preview.updates,
                plan.preview.retained
            ),
            (1, 1, 1)
        );
        let cancelled = d.path().join("cancelled.db");
        assert!(execute(
            prepare(comp.clone(), "rightToLeft", &flag).unwrap(),
            cancelled.to_str().unwrap(),
            &AtomicBool::new(true)
        )
        .is_err());
        assert!(!cancelled.exists());
        execute(plan, out.to_str().unwrap(), &flag).unwrap();
        let c = Connection::open(&out).unwrap();
        assert_eq!(
            c.query_row("SELECT note FROM unrelated WHERE id=1", [], |r| r
                .get::<_, String>(0))
                .unwrap(),
            "left WAL"
        );
        assert_eq!(
            c.query_row("SELECT count(*) FROM items", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            3
        );
        assert_eq!(
            ca.query_row("SELECT note FROM items WHERE id=1", [], |r| r
                .get::<_, String>(0))
                .unwrap(),
            "old"
        );
        ca.execute_batch(
            "CREATE TABLE dependent(id INTEGER PRIMARY KEY,item INTEGER REFERENCES items(id));",
        )
        .unwrap();
        assert!(prepare(comp.clone(), "rightToLeft", &flag).is_err());
        ca.execute_batch("DROP TABLE dependent; CREATE TRIGGER change_note AFTER UPDATE ON items BEGIN SELECT 1; END;").unwrap();
        assert!(prepare(comp, "rightToLeft", &flag).is_err());
    }
}
