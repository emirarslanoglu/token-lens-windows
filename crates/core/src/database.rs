//! Databases that belong to other programs. They are never written to.

use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, Error, OpenFlags, ffi};

pub struct Foreign {
    connection: Option<Connection>,
    copy: Option<PathBuf>,
}

impl Deref for Foreign {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        self.connection.as_ref().expect("open until dropped")
    }
}

impl Drop for Foreign {
    fn drop(&mut self) {
        drop(self.connection.take()); // Windows can't delete open files
        if let Some(copy) = &self.copy {
            for end in ["", "-wal", "-shm"] {
                let _ = std::fs::remove_file(beside(copy, end));
            }
        }
    }
}

/// A database in WAL mode is made of up to three files. Which of them exist
/// depends on whether its program runs:
///
/// - `-wal` and `-shm`: it runs, reading normally creates nothing new.
/// - no `-wal`: it was closed. Reading normally would create files beside it,
///   `immutable` doesn't.
/// - only `-wal`: it crashed. Read a copy, because this needs a new `-shm`.
pub fn open(path: &Path) -> rusqlite::Result<Foreign> {
    let wal = std::fs::metadata(beside(path, "-wal")).is_ok_and(|file| file.len() > 0);
    if !wal {
        return connect(path, "mode=ro&immutable=1", None);
    }
    if beside(path, "-shm").exists() {
        return connect(path, "mode=ro", None);
    }

    let name = crate::hash::hash(path.as_os_str().as_encoded_bytes()) as u64;
    let copy = std::env::temp_dir().join(format!("token-lens-{}-{name:x}.db", std::process::id()));
    for end in ["", "-wal"] {
        std::fs::copy(beside(path, end), beside(&copy, end)).map_err(cannot_open)?;
    }
    let source = copy.clone();
    connect(&source, "mode=rw", Some(copy))
}

fn connect(path: &Path, options: &str, copy: Option<PathBuf>) -> rusqlite::Result<Foreign> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_URI;
    let connection = Connection::open_with_flags(address(path, options), flags)?;
    connection.busy_timeout(Duration::from_secs(2))?;
    Ok(Foreign {
        connection: Some(connection),
        copy,
    })
}

/// `C:\a b\x.db` becomes `file:///C:/a%20b/x.db?...`
fn address(path: &Path, options: &str) -> String {
    let mut address = String::from("file:///");
    for byte in path
        .to_string_lossy()
        .replace('\\', "/")
        .trim_start_matches('/')
        .bytes()
    {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b':' | b'.' | b'-' | b'_' => {
                address.push(byte as char);
            }
            _ => address.push_str(&format!("%{byte:02X}")),
        }
    }
    address + "?" + options
}

fn beside(path: &Path, end: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(end);
    name.into()
}

fn cannot_open(error: std::io::Error) -> Error {
    Error::SqliteFailure(
        ffi::Error::new(ffi::SQLITE_CANTOPEN),
        Some(error.to_string()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_folder::TestFolder;

    fn names(folder: &TestFolder) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(folder.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    fn count(path: &Path) -> i64 {
        let database = open(path).unwrap();
        database
            .query_row("SELECT count(*) FROM t", [], |row| row.get(0))
            .unwrap()
    }

    fn filled(path: &Path) -> Connection {
        let owner = Connection::open(path).unwrap();
        owner
            .execute_batch(
                "PRAGMA journal_mode=WAL; CREATE TABLE t(a); INSERT INTO t VALUES(1),(2);",
            )
            .unwrap();
        owner
    }

    #[test]
    fn reads_while_its_program_runs_and_after() {
        let folder = TestFolder::new();
        let path = folder.path().join("ünal 100% #1.db");
        let owner = filled(&path);
        assert_eq!(count(&path), 2);

        drop(owner);
        assert_eq!(names(&folder).len(), 1);
        assert_eq!(count(&path), 2);
        assert_eq!(
            names(&folder).len(),
            1,
            "reading must not leave files behind"
        );
    }

    #[test]
    fn reads_what_a_crash_left() {
        let (running, crashed) = (TestFolder::new(), TestFolder::new());
        let path = running.path().join("x.db");
        let _owner = filled(&path);
        for end in ["", "-wal"] {
            std::fs::copy(
                beside(&path, end),
                crashed.path().join(format!("x.db{end}")),
            )
            .unwrap();
        }
        assert_eq!(count(&crashed.path().join("x.db")), 2);
        assert_eq!(names(&crashed), ["x.db", "x.db-wal"]);
    }

    #[test]
    fn refuses_to_write() {
        let folder = TestFolder::new();
        let path = folder.path().join("x.db");
        drop(filled(&path));
        assert!(open(&path).unwrap().execute("DELETE FROM t", []).is_err());
    }

    #[test]
    fn a_missing_database_is_an_error_and_is_not_created() {
        let folder = TestFolder::new();
        let path = folder.path().join("none.db");
        let result = open(&path).and_then(|db| db.query_row("SELECT 1 FROM t", [], |_| Ok(())));
        assert!(result.is_err());
        assert!(!path.exists());
    }
}
