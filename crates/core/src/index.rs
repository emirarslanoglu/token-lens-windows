//! What was already read, in our own small database.
//!
//! It holds counts, times, model names and hashes. No text, titles, folder or
//! file names. Responses stay when the tool deletes their session: nothing
//! else remembers them, so never delete or rebuild this file without need.

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, params};

use crate::codex::Thread;
use crate::prices::{Price, Prices};
use crate::record::{Response, Tokens};
use crate::tool::Tool;

const VERSION: i64 = 1;

const SCHEMA: &str = "
CREATE TABLE file(
    key INTEGER PRIMARY KEY, size INTEGER NOT NULL, modified INTEGER NOT NULL,
    offset INTEGER NOT NULL, tail INTEGER NOT NULL, unreadable INTEGER NOT NULL,
    state TEXT NOT NULL);
CREATE TABLE model(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE);
CREATE TABLE response(
    tool INTEGER NOT NULL, id INTEGER NOT NULL, time INTEGER NOT NULL,
    model INTEGER NOT NULL, fast INTEGER NOT NULL, total INTEGER NOT NULL,
    input INTEGER NOT NULL, cache_read INTEGER NOT NULL,
    cache_write_short INTEGER NOT NULL, cache_write_long INTEGER NOT NULL,
    output INTEGER NOT NULL, session INTEGER NOT NULL, folder INTEGER,
    PRIMARY KEY(tool, id)) WITHOUT ROWID;
CREATE INDEX response_time ON response(tool, time);
CREATE TABLE codex_session(id INTEGER PRIMARY KEY, root INTEGER NOT NULL, total INTEGER NOT NULL);
CREATE TABLE codex_thread(id INTEGER PRIMARY KEY, tokens INTEGER NOT NULL);
";

/// `%LOCALAPPDATA%\Token Lens\index.db`, or in the folder `TOKENLENS_DATA`.
pub fn default_index_path(variable: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let set = |name| {
        variable(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    let folder = set("TOKENLENS_DATA").or_else(|| Some(set("LOCALAPPDATA")?.join("Token Lens")))?;
    Some(folder.join("index.db"))
}

#[derive(Debug)]
pub enum IndexError {
    /// Written by a newer version of Token Lens. It is left alone.
    Newer,
    Database(rusqlite::Error),
    File(std::io::Error),
}

impl fmt::Display for IndexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Newer => f.write_str("The index was written by a newer version of Token Lens."),
            Self::Database(error) => write!(f, "The index can't be used: {error}"),
            Self::File(error) => write!(f, "The index can't be opened: {error}"),
        }
    }
}

impl std::error::Error for IndexError {}

impl From<rusqlite::Error> for IndexError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(error)
    }
}

impl From<std::io::Error> for IndexError {
    fn from(error: std::io::Error) -> Self {
        Self::File(error)
    }
}

/// How far a file was read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub size: u64,
    /// Milliseconds since 1970.
    pub modified: i64,
    pub offset: u64,
    /// Hash of the last bytes before `offset`, to notice a rewritten file.
    pub tail: i64,
    /// Records in it that could not be read.
    pub unreadable: u64,
    /// What the reader has to remember.
    pub state: String,
}

/// Sum over many responses.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Total {
    pub tokens: Tokens,
    pub responses: u64,
    /// US dollars at API prices, without the unpriced tokens.
    pub cost: f64,
    /// Tokens of models without a known price.
    pub unpriced: u64,
}

pub struct Index {
    connection: Connection,
    /// The old index was damaged and is kept under this name.
    pub damaged: Option<PathBuf>,
}

impl Index {
    pub fn open(path: &Path) -> Result<Self, IndexError> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        match Self::connect(path) {
            Err(IndexError::Database(error)) if is_damage(&error) => {
                let kept = set_aside(path)?;
                let mut index = Self::connect(path)?;
                index.damaged = Some(kept);
                Ok(index)
            }
            result => result,
        }
    }

    fn connect(path: &Path) -> Result<Self, IndexError> {
        let mut connection = Connection::open(path)?;
        connection.busy_timeout(Duration::from_secs(10))?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;

        let change =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let version: i64 = change.pragma_query_value(None, "user_version", |row| row.get(0))?;
        match version {
            0 => {
                change.execute_batch(SCHEMA)?;
                change.pragma_update(None, "user_version", VERSION)?;
            }
            // A later version changes older tables here, step by step. It must
            // not start over: deleted sessions are only in this file.
            VERSION => {}
            _ => return Err(IndexError::Newer),
        }
        change.commit()?;
        // Notices damage in any page that the totals depend on.
        connection.query_row("SELECT count(*), sum(total) FROM response", [], |_| Ok(()))?;
        Ok(Self {
            connection,
            damaged: None,
        })
    }

    /// Everything inside happens completely or not at all.
    pub fn change<T>(
        &mut self,
        work: impl FnOnce(&Change) -> rusqlite::Result<T>,
    ) -> rusqlite::Result<T> {
        let change = Change(self.connection.transaction()?);
        let result = work(&change)?;
        change.0.commit()?;
        Ok(result)
    }

    pub fn progress(&self, key: i64) -> rusqlite::Result<Option<Progress>> {
        self.connection
            .prepare_cached(
                "SELECT size, modified, offset, tail, unreadable, state FROM file WHERE key = ?",
            )?
            .query_row([key], |row| {
                Ok(Progress {
                    size: row.get::<_, i64>(0)? as u64,
                    modified: row.get(1)?,
                    offset: row.get::<_, i64>(2)? as u64,
                    tail: row.get(3)?,
                    unreadable: row.get::<_, i64>(4)? as u64,
                    state: row.get(5)?,
                })
            })
            .optional()
    }

    /// All responses of a tool from `since` on, priced one by one, because the
    /// price depends on the day and on the length of each prompt.
    pub fn total(&self, tool: Tool, since: i64, prices: &Prices) -> rusqlite::Result<Total> {
        let mut query = self.connection.prepare_cached(
            "SELECT time, name, fast, input, cache_read, cache_write_short, cache_write_long, output
             FROM response JOIN model ON model.id = response.model
             WHERE tool = ? AND time >= ?",
        )?;
        let mut rows = query.query(params![number(tool), since])?;
        let mut sum = Total::default();
        while let Some(row) = rows.next()? {
            let count = |column| row.get::<_, i64>(column).map(|count| count as u64);
            let tokens = Tokens {
                input: count(3)?,
                cache_read: count(4)?,
                cache_write_short: count(5)?,
                cache_write_long: count(6)?,
                output: count(7)?,
            };
            sum.tokens += tokens;
            sum.responses += 1;
            let model = row.get_ref(1)?.as_str()?;
            match prices.price(model, row.get(0)?, row.get(2)?, &tokens) {
                Price::Dollars(dollars) => sum.cost += dollars,
                Price::Unknown => sum.unpriced += tokens.total(),
            }
        }
        Ok(sum)
    }

    /// Tokens that Codex lists for its threads beyond what their sessions
    /// explain, usually because the session file was deleted. Only an estimate:
    /// without the file nobody knows the day, and a fork repeats its parent.
    pub fn codex_tokens_without_details(&self) -> rusqlite::Result<u64> {
        self.connection.query_row(
            "SELECT coalesce(sum(max(0, tokens - coalesce(total, 0))), 0)
             FROM codex_thread LEFT JOIN codex_session USING(id)",
            [],
            |row| row.get::<_, i64>(0).map(|sum| sum as u64),
        )
    }
}

pub struct Change<'a>(rusqlite::Transaction<'a>);

impl Change<'_> {
    /// Adds a response, or completes the copy that is already there: it keeps
    /// its first day and gets the largest numbers.
    pub fn add(&self, tool: Tool, response: &Response) -> rusqlite::Result<()> {
        let tokens = &response.tokens;
        let tool = number(tool);
        self.0
            .prepare_cached(
                "INSERT INTO response VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)
                 ON CONFLICT DO UPDATE SET
                    model = excluded.model, fast = excluded.fast, total = excluded.total,
                    input = excluded.input, cache_read = excluded.cache_read,
                    cache_write_short = excluded.cache_write_short,
                    cache_write_long = excluded.cache_write_long, output = excluded.output
                 WHERE excluded.total > response.total",
            )?
            .execute(params![
                tool,
                response.id,
                response.time,
                self.model(&response.model)?,
                response.fast,
                tokens.total() as i64,
                tokens.input as i64,
                tokens.cache_read as i64,
                tokens.cache_write_short as i64,
                tokens.cache_write_long as i64,
                tokens.output as i64,
                response.session,
                response.folder,
            ])?;
        self.0
            .prepare_cached(
                "UPDATE response SET time = ?3, session = ?4, folder = ?5
                 WHERE tool = ?1 AND id = ?2 AND time > ?3",
            )?
            .execute(params![
                tool,
                response.id,
                response.time,
                response.session,
                response.folder,
            ])?;
        Ok(())
    }

    fn model(&self, name: &str) -> rusqlite::Result<i64> {
        self.0
            .prepare_cached("INSERT OR IGNORE INTO model(name) VALUES(?)")?
            .execute([name])?;
        self.0
            .prepare_cached("SELECT id FROM model WHERE name = ?")?
            .query_row([name], |row| row.get(0))
    }

    pub fn set_progress(&self, key: i64, progress: &Progress) -> rusqlite::Result<()> {
        self.0
            .prepare_cached("INSERT OR REPLACE INTO file VALUES(?, ?, ?, ?, ?, ?, ?)")?
            .execute(params![
                key,
                progress.size as i64,
                progress.modified,
                progress.offset as i64,
                progress.tail,
                progress.unreadable as i64,
                progress.state,
            ])?;
        Ok(())
    }

    /// The first session of the chain of forks that `session` is in.
    pub fn codex_root(&self, session: i64) -> rusqlite::Result<i64> {
        let root = self
            .0
            .prepare_cached("SELECT root FROM codex_session WHERE id = ?")?
            .query_row([session], |row| row.get(0))
            .optional()?;
        Ok(root.unwrap_or(session))
    }

    pub fn set_codex_session(&self, id: i64, root: i64, total: u64) -> rusqlite::Result<()> {
        self.0
            .prepare_cached(
                "INSERT INTO codex_session VALUES(?, ?, ?)
                 ON CONFLICT DO UPDATE SET root = excluded.root, total = max(total, excluded.total)",
            )?
            .execute(params![id, root, total as i64])?;
        Ok(())
    }

    pub fn set_codex_thread(&self, thread: &Thread) -> rusqlite::Result<()> {
        self.0
            .prepare_cached(
                "INSERT INTO codex_thread VALUES(?, ?)
                 ON CONFLICT DO UPDATE SET tokens = max(tokens, excluded.tokens)",
            )?
            .execute(params![thread.id, thread.tokens as i64])?;
        Ok(())
    }
}

/// These numbers are in the file. Don't change them.
fn number(tool: Tool) -> i64 {
    match tool {
        Tool::ClaudeCode => 1,
        Tool::Codex => 2,
        Tool::Antigravity => 3,
    }
}

fn is_damage(error: &rusqlite::Error) -> bool {
    use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
    matches!(
        error.sqlite_error_code(),
        Some(DatabaseCorrupt | NotADatabase)
    )
}

fn set_aside(path: &Path) -> std::io::Result<PathBuf> {
    let kept = (1..)
        .map(|number| path.with_extension(format!("damaged-{number}.db")))
        .find(|name| !name.exists())
        .expect("there is always a free number");
    std::fs::rename(path, &kept)?;
    for end in ["-wal", "-shm"] {
        let side = |path: &Path| {
            let mut name = path.as_os_str().to_owned();
            name.push(end);
            PathBuf::from(name)
        };
        let _ = std::fs::rename(side(path), side(&kept));
    }
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_folder::TestFolder;

    fn response(id: i64, time: i64, output: u64) -> Response {
        Response {
            id,
            time,
            model: "example-model".into(),
            tokens: Tokens {
                output,
                ..Default::default()
            },
            fast: false,
            session: 1,
            folder: Some(crate::hash::folder_key(r"C:\Work\Secret-Name")),
        }
    }

    fn output(index: &Index, since: i64) -> u64 {
        let total = index
            .total(Tool::ClaudeCode, since, &Prices::default())
            .unwrap();
        assert_eq!(total.unpriced, total.tokens.total());
        total.tokens.output
    }

    fn add(index: &mut Index, responses: &[Response]) {
        index
            .change(|change| {
                responses
                    .iter()
                    .try_for_each(|one| change.add(Tool::ClaudeCode, one))
            })
            .unwrap();
    }

    #[test]
    fn a_copy_counts_once_on_its_first_day_with_its_final_numbers() {
        let folder = TestFolder::new();
        for copies in [
            [(200, 50), (100, 5), (300, 50)],
            [(100, 5), (300, 50), (200, 50)],
        ] {
            let mut index = Index::open(
                &folder
                    .path()
                    .join(format!("{copies:?}.db").replace(['[', '(', ' '], "")),
            )
            .unwrap();
            add(
                &mut index,
                &copies.map(|(time, tokens)| response(7, time, tokens)),
            );
            assert_eq!(output(&index, 0), 50);
            assert_eq!(output(&index, 101), 0);
        }
    }

    #[test]
    fn stays_after_it_was_closed() {
        let folder = TestFolder::new();
        let path = folder.path().join("new folder").join("index.db");
        add(&mut Index::open(&path).unwrap(), &[response(1, 100, 5)]);
        let index = Index::open(&path).unwrap();
        assert_eq!(output(&index, 0), 5);
        assert_eq!(index.damaged, None);
    }

    #[test]
    fn holds_no_folder_names() {
        let folder = TestFolder::new();
        let path = folder.path().join("index.db");
        add(&mut Index::open(&path).unwrap(), &[response(1, 100, 5)]);
        let bytes = std::fs::read(&path).unwrap();
        assert!(memchr::memmem::find(&bytes, b"example-model").is_some());
        assert!(memchr::memmem::find(&bytes, b"Secret").is_none());
    }

    #[test]
    fn a_damaged_index_is_kept_and_a_new_one_starts() {
        let folder = TestFolder::new();
        let path = folder.write("index.db", vec![7; 5000]);
        let mut index = Index::open(&path).unwrap();
        let kept = index.damaged.clone().unwrap();
        assert_eq!(std::fs::read(kept).unwrap(), vec![7; 5000]);
        add(&mut index, &[response(1, 100, 5)]);
        assert_eq!(output(&index, 0), 5);
    }

    #[test]
    fn a_newer_index_is_left_alone() {
        let folder = TestFolder::new();
        let path = folder.path().join("index.db");
        drop(Index::open(&path).unwrap());
        let newer = Connection::open(&path).unwrap();
        newer
            .pragma_update(None, "user_version", VERSION + 1)
            .unwrap();
        drop(newer);
        assert!(matches!(Index::open(&path), Err(IndexError::Newer)));
        assert!(path.exists());
    }
}
