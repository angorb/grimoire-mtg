//! Versioned schema migrations (ARCH-03).
//!
//! The schema version lives in SQLite's `PRAGMA user_version`. Migrations are an
//! ordered list of SQL batches; migration `i` moves the schema from version `i`
//! to `i + 1`. Before applying any migration to an existing file, the file is
//! copied to `<name>.v<old>.bak`.

use std::path::Path;

use rusqlite::Connection;

use crate::DbError;

/// Reads `PRAGMA user_version`.
pub fn schema_version(conn: &Connection) -> Result<u32, DbError> {
    Ok(conn.pragma_query_value(None, "user_version", |r| r.get(0))?)
}

/// Brings `conn` (opened on `path`) up to `migrations.len()`.
///
/// Returns the version the database had before migrating. A backup copy is made
/// first when the file already holds data (version > 0) and migrations are pending.
pub fn run(
    conn: &mut Connection,
    path: Option<&Path>,
    migrations: &[&str],
) -> Result<u32, DbError> {
    let current = schema_version(conn)?;
    let target = u32::try_from(migrations.len()).unwrap_or(u32::MAX);
    if current > target {
        return Err(DbError::TooNew {
            path: path.map(Path::to_path_buf).unwrap_or_default(),
            found: current,
            supported: target,
        });
    }
    if current == target {
        return Ok(current);
    }
    if let (Some(path), true) = (path, current > 0) {
        backup(conn, path, current)?;
    }
    for (index, sql) in migrations.iter().enumerate().skip(current as usize) {
        let version = i64::try_from(index + 1).unwrap_or(i64::MAX);
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", version)?;
        tx.commit()?;
        tracing::info!(version, "applied migration");
    }
    Ok(current)
}

fn backup(conn: &Connection, path: &Path, version: u32) -> Result<(), DbError> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".v{version}.bak"));
    let dest = path.with_file_name(name);
    // VACUUM INTO writes a consistent copy even if the file is in WAL mode.
    if dest.exists() {
        std::fs::remove_file(&dest).map_err(|source| DbError::Backup {
            path: dest.clone(),
            source,
        })?;
    }
    conn.execute("VACUUM INTO ?1", [dest.to_string_lossy().as_ref()])?;
    tracing::info!(backup = %dest.display(), "backed up database before migrating");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const V1: &str = "CREATE TABLE a (x INTEGER);";
    const V2: &str = "ALTER TABLE a ADD COLUMN y TEXT;";

    #[test]
    fn applies_pending_migrations_once() {
        let mut conn = Connection::open_in_memory().unwrap();
        assert_eq!(run(&mut conn, None, &[V1]).unwrap(), 0);
        assert_eq!(schema_version(&conn).unwrap(), 1);
        assert_eq!(run(&mut conn, None, &[V1, V2]).unwrap(), 1);
        assert_eq!(run(&mut conn, None, &[V1, V2]).unwrap(), 2);
        conn.execute("INSERT INTO a (x, y) VALUES (1, 'ok')", [])
            .unwrap();
    }

    #[test]
    fn backs_up_before_migrating_existing_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("user.sqlite");
        {
            let mut conn = Connection::open(&path).unwrap();
            run(&mut conn, Some(&path), &[V1]).unwrap();
            conn.execute("INSERT INTO a (x) VALUES (42)", []).unwrap();
        }
        let mut conn = Connection::open(&path).unwrap();
        run(&mut conn, Some(&path), &[V1, V2]).unwrap();
        let backup = tmp.path().join("user.sqlite.v1.bak");
        assert!(backup.exists());
        let old = Connection::open(&backup).unwrap();
        assert_eq!(schema_version(&old).unwrap(), 1);
        let x: i64 = old.query_row("SELECT x FROM a", [], |r| r.get(0)).unwrap();
        assert_eq!(x, 42);
    }

    #[test]
    fn fresh_database_needs_no_backup() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("user.sqlite");
        let mut conn = Connection::open(&path).unwrap();
        run(&mut conn, Some(&path), &[V1]).unwrap();
        assert!(!tmp.path().join("user.sqlite.v0.bak").exists());
    }

    #[test]
    fn refuses_newer_schema() {
        let mut conn = Connection::open_in_memory().unwrap();
        run(&mut conn, None, &[V1, V2]).unwrap();
        assert!(matches!(
            run(&mut conn, None, &[V1]),
            Err(DbError::TooNew { .. })
        ));
    }

    #[test]
    fn failed_migration_rolls_back() {
        let mut conn = Connection::open_in_memory().unwrap();
        assert!(run(&mut conn, None, &[V1, "NOT SQL"]).is_err());
        assert_eq!(schema_version(&conn).unwrap(), 1);
    }
}
