//! Brings the index up to date with what the tools wrote since the last time.

use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::hash::{Hash, hash};
use crate::index::{Change, Index, Progress};
use crate::tool::Tool;
use crate::{antigravity, claude, codex};

const TAIL: u64 = 64;

/// What could not be read. A total with problems may be too low, and whoever
/// shows it has to say so.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Problems {
    pub files: u64,
    pub records: u64,
}

impl Problems {
    pub fn any(self) -> bool {
        self != Self::default()
    }
}

/// Reads what is new in `home`, the folder of the tool. None if the tool has
/// no data there.
pub fn sync(index: &mut Index, tool: Tool, home: &Path) -> rusqlite::Result<Option<Problems>> {
    let mut problems = Problems::default();
    let files = match tool {
        Tool::ClaudeCode => find(&[home.join("projects")], &is_jsonl, &mut problems),
        Tool::Codex => {
            let folders = [home.join("sessions"), home.join("archived_sessions")];
            find(&folders, &is_rollout, &mut problems)
        }
        Tool::Antigravity => find(&conversation_folders(home), &is_database, &mut problems),
    };
    let Some(mut files) = files else {
        return Ok(None);
    };
    // The name of a Codex session starts with its time, so parents come before
    // their forks.
    files.sort_by(|a, b| a.file_name().cmp(&b.file_name()));

    for path in files {
        let name = path.strip_prefix(home).unwrap_or(&path);
        let name = name.to_string_lossy().to_lowercase();
        let key = Hash::new().with(tool.name()).with(name).finish();
        let result = match tool {
            Tool::Antigravity => conversation(index, key, &path),
            _ => session(index, tool, key, &path),
        };
        match result {
            Ok(unreadable) => problems.records += unreadable,
            Err(Failure::File) => problems.files += 1,
            Err(Failure::Index(error)) => return Err(error),
        }
    }

    if tool == Tool::Codex {
        match codex::read_threads(home) {
            Ok(threads) => {
                index.change(|change| {
                    threads
                        .iter()
                        .try_for_each(|one| change.set_codex_thread(one))
                })?;
            }
            Err(_) => problems.files += 1,
        }
    }
    Ok(Some(problems))
}

enum Failure {
    /// This file can't be read now. The others still can.
    File,
    Index(rusqlite::Error),
}

impl From<io::Error> for Failure {
    fn from(_: io::Error) -> Self {
        Self::File
    }
}

impl From<rusqlite::Error> for Failure {
    fn from(error: rusqlite::Error) -> Self {
        Self::Index(error)
    }
}

enum Reader {
    Claude,
    Codex(Box<codex::Reader>),
}

impl Reader {
    fn new(tool: Tool, state: &str) -> Self {
        match tool {
            Tool::Codex => Self::Codex(serde_json::from_str(state).unwrap_or_default()),
            _ => Self::Claude,
        }
    }

    fn state(&self) -> String {
        match self {
            Self::Claude => String::new(),
            Self::Codex(reader) => serde_json::to_string(reader).unwrap_or_default(),
        }
    }

    /// True if the line should have been readable but was not.
    fn read_line(&mut self, change: &Change, line: &[u8]) -> rusqlite::Result<bool> {
        match self {
            Self::Claude => match claude::read_line(line) {
                Ok(Some(response)) => change.add(Tool::ClaudeCode, &response)?,
                Ok(None) => {}
                Err(_) => return Ok(true),
            },
            Self::Codex(reader) => match reader.read_line(line) {
                Ok(Some(codex::Event::Response(response))) => change.add(Tool::Codex, &response)?,
                Ok(Some(codex::Event::Session {
                    forked_from: Some(parent),
                })) => {
                    reader.root = change.codex_root(parent)?;
                }
                Ok(_) => {}
                Err(_) => return Ok(true),
            },
        }
        Ok(false)
    }
}

/// Reads a session file from where the last visit ended.
fn session(index: &mut Index, tool: Tool, key: i64, path: &Path) -> Result<u64, Failure> {
    let (size, modified) = stamp(path)?;
    let before = index.progress(key)?.unwrap_or_default();
    if (before.size, before.modified) == (size, modified) {
        return Ok(before.unreadable);
    }

    let mut file = File::open(path)?;
    let compressed = path.extension().is_some_and(|end| end == "zst");
    let goes_on = !compressed
        && before.offset > 0
        && before.offset <= size
        && tail(&mut file, before.offset)? == before.tail;
    let (start, unreadable) = if goes_on {
        (before.offset, before.unreadable)
    } else {
        (0, 0)
    };
    let mut reader = Reader::new(tool, if goes_on { &before.state } else { "" });
    file.seek(SeekFrom::Start(start))?;

    index_lines(
        index,
        key,
        &mut reader,
        (start, unreadable),
        (size, modified),
        |work| {
            if compressed {
                work(
                    &mut BufReader::new(zstd::stream::read::Decoder::new(&file)?),
                    true,
                )
            } else {
                work(&mut BufReader::with_capacity(1 << 16, &file), false)
            }
        },
        path,
    )
}

type Work<'a> = &'a mut dyn FnMut(&mut dyn BufRead, bool) -> io::Result<()>;

fn index_lines(
    index: &mut Index,
    key: i64,
    reader: &mut Reader,
    (start, unreadable): (u64, u64),
    (size, modified): (u64, i64),
    open: impl FnOnce(Work) -> io::Result<()>,
    path: &Path,
) -> Result<u64, Failure> {
    let (mut offset, mut unreadable) = (start, unreadable);
    let mut file_failed = false;
    index.change(|change| {
        let mut index_failed = None;
        let result = open(&mut |input, compressed| {
            let mut line = Vec::new();
            loop {
                line.clear();
                let length = input.read_until(b'\n', &mut line)?;
                // A last line without an end is still being written. In a
                // compressed file nothing follows any more.
                if length == 0 || (line.last() != Some(&b'\n') && !compressed) {
                    return Ok(());
                }
                match reader.read_line(change, &line) {
                    Ok(bad) => unreadable += u64::from(bad),
                    Err(error) => {
                        index_failed = Some(error);
                        return Ok(());
                    }
                }
                offset += length as u64;
                line.shrink_to(1 << 20); // some lines hold whole pictures
            }
        });
        if let Some(error) = index_failed {
            return Err(error);
        }
        // What was read before a failure is right and stays. Without progress
        // the next visit starts here again.
        file_failed = result.is_err();
        if let Reader::Codex(codex) = &*reader
            && codex.session != 0
        {
            change.set_codex_session(codex.session, codex.root, codex.total())?;
        }
        if !file_failed {
            let tail = File::open(path).and_then(|mut file| tail(&mut file, offset));
            change.set_progress(
                key,
                &Progress {
                    size,
                    modified,
                    offset,
                    unreadable,
                    tail: tail.unwrap_or_default(),
                    state: reader.state(),
                },
            )?;
        }
        Ok(())
    })?;
    if file_failed {
        Err(Failure::File)
    } else {
        Ok(unreadable)
    }
}

/// Reads a whole conversation again if its database changed.
fn conversation(index: &mut Index, key: i64, path: &Path) -> Result<u64, Failure> {
    let (mut size, mut modified) = stamp(path)?;
    let mut wal = path.as_os_str().to_owned();
    wal.push("-wal");
    if let Ok((more, later)) = stamp(Path::new(&wal)) {
        size += more;
        modified = modified.max(later);
    }
    let before = index.progress(key)?.unwrap_or_default();
    if (before.size, before.modified) == (size, modified) {
        return Ok(before.unreadable);
    }
    let (responses, unreadable) = antigravity::read(path).map_err(|_| Failure::File)?;
    index.change(|change| {
        responses
            .iter()
            .try_for_each(|one| change.add(Tool::Antigravity, one))?;
        change.set_progress(
            key,
            &Progress {
                size,
                modified,
                unreadable,
                ..Default::default()
            },
        )
    })?;
    Ok(unreadable)
}

fn stamp(path: &Path) -> io::Result<(u64, i64)> {
    let file = fs::metadata(path)?;
    let modified = file
        .modified()?
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    Ok((file.len(), modified.as_millis() as i64))
}

fn tail(file: &mut File, end: u64) -> io::Result<i64> {
    let start = end.saturating_sub(TAIL);
    let mut bytes = Vec::new();
    file.seek(SeekFrom::Start(start))?;
    file.take(end - start).read_to_end(&mut bytes)?;
    Ok(hash(bytes))
}

/// All matching files below the folders, or None if there is no such folder.
fn find(
    folders: &[PathBuf],
    wanted: &dyn Fn(&str) -> bool,
    problems: &mut Problems,
) -> Option<Vec<PathBuf>> {
    let mut open: Vec<PathBuf> = folders
        .iter()
        .filter(|path| path.is_dir())
        .cloned()
        .collect();
    if open.is_empty() {
        return None;
    }
    let mut found = Vec::new();
    while let Some(folder) = open.pop() {
        let Ok(entries) = fs::read_dir(&folder) else {
            problems.files += 1;
            continue;
        };
        for entry in entries.flatten() {
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => open.push(entry.path()),
                Ok(kind) if kind.is_file() && wanted(&entry.file_name().to_string_lossy()) => {
                    found.push(entry.path());
                }
                _ => {} // links could lead in circles
            }
        }
    }
    Some(found)
}

fn is_jsonl(name: &str) -> bool {
    name.ends_with(".jsonl")
}

fn is_rollout(name: &str) -> bool {
    name.starts_with("rollout-") && (name.ends_with(".jsonl") || name.ends_with(".jsonl.zst"))
}

fn is_database(name: &str) -> bool {
    name.ends_with(".db")
}

/// `antigravity\conversations`, and the same beside it for other editions.
fn conversation_folders(home: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(home) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("antigravity")
        })
        .map(|entry| entry.path().join("conversations"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codex::tests::{TURN, count, meta};
    use crate::prices::Prices;
    use crate::test_folder::TestFolder;

    struct Setup {
        home: TestFolder,
        index: Index,
        _data: TestFolder,
    }

    impl Setup {
        fn new() -> Self {
            let data = TestFolder::new();
            let index = Index::open(&data.path().join("index.db")).unwrap();
            Self {
                home: TestFolder::new(),
                index,
                _data: data,
            }
        }

        fn sync(&mut self, tool: Tool) -> Problems {
            sync(&mut self.index, tool, self.home.path())
                .unwrap()
                .unwrap()
        }

        fn total(&self, tool: Tool) -> (u64, u64) {
            let total = self.index.total(tool, 0, &Prices::default()).unwrap();
            (total.responses, total.tokens.total())
        }
    }

    fn answer(id: &str, output: u64) -> String {
        format!(
            r#"{{"type":"assistant","timestamp":"2027-01-01T12:00:00Z","requestId":"r","message":{{"id":"{id}","model":"m","usage":{{"input_tokens":1,"output_tokens":{output}}}}}}}"#
        ) + "\n"
    }

    fn rollout(lines: &[String]) -> String {
        lines.iter().map(|line| line.clone() + "\n").collect()
    }

    #[test]
    fn reads_only_what_was_added() {
        let mut setup = Setup::new();
        let first = answer("a", 9);
        let path = setup.home.write("projects/x/one.jsonl", &first);
        assert!(!setup.sync(Tool::ClaudeCode).any());
        assert_eq!(setup.total(Tool::ClaudeCode), (1, 10));

        // A damaged first line would be noticed if it were read again. The end
        // of the part that was read has to stay as it was.
        let damaged = first.replacen("\"assistant\"", "\"assistant ", 1);
        assert_eq!(damaged.len(), first.len());
        fs::write(&path, damaged + &answer("b", 19)).unwrap();
        assert!(!setup.sync(Tool::ClaudeCode).any());
        assert_eq!(setup.total(Tool::ClaudeCode), (2, 30));
    }

    #[test]
    fn waits_for_the_end_of_a_line() {
        let mut setup = Setup::new();
        let (one, two) = (answer("a", 9), answer("b", 19));
        let path = setup
            .home
            .write("projects/x/one.jsonl", one.clone() + &two[..60]);
        assert!(!setup.sync(Tool::ClaudeCode).any());
        assert_eq!(setup.total(Tool::ClaudeCode), (1, 10));
        fs::write(&path, one + &two).unwrap();
        assert!(!setup.sync(Tool::ClaudeCode).any());
        assert_eq!(setup.total(Tool::ClaudeCode), (2, 30));
    }

    #[test]
    fn a_rewritten_file_is_read_from_the_start() {
        let mut setup = Setup::new();
        let path = setup
            .home
            .write("projects/x/one.jsonl", answer("a", 9) + &answer("b", 9));
        setup.sync(Tool::ClaudeCode);
        fs::write(&path, answer("c", 9) + &answer("d", 9) + &answer("e", 9)).unwrap();
        setup.sync(Tool::ClaudeCode);
        assert_eq!(setup.total(Tool::ClaudeCode).0, 5);
    }

    #[test]
    fn copies_count_once_and_deleted_sessions_stay() {
        let mut setup = Setup::new();
        let path = setup
            .home
            .write("projects/x/one.jsonl", answer("a", 5) + &answer("a", 9));
        setup.home.write(
            "projects/x/one/subagents/two.jsonl",
            answer("a", 9) + &answer("b", 9),
        );
        setup.sync(Tool::ClaudeCode);
        assert_eq!(setup.total(Tool::ClaudeCode), (2, 20));
        fs::remove_file(path).unwrap();
        setup.sync(Tool::ClaudeCode);
        assert_eq!(setup.total(Tool::ClaudeCode), (2, 20));
    }

    #[test]
    fn damage_is_reported_and_the_rest_still_counts() {
        let mut setup = Setup::new();
        let bad = answer("a", 9).replace("2027-01-01T12:00:00Z", "yesterday");
        setup
            .home
            .write("projects/x/one.jsonl", bad + &answer("b", 9));
        let problems = setup.sync(Tool::ClaudeCode);
        assert_eq!(
            problems,
            Problems {
                files: 0,
                records: 1
            }
        );
        assert_eq!(setup.total(Tool::ClaudeCode), (1, 10));
        assert_eq!(
            setup.sync(Tool::ClaudeCode),
            problems,
            "the problem must not disappear"
        );
    }

    #[test]
    fn a_tool_that_is_not_there_is_not_zero() {
        let mut setup = Setup::new();
        for tool in Tool::ALL {
            assert_eq!(
                sync(&mut setup.index, tool, setup.home.path()).unwrap(),
                None
            );
        }
    }

    #[test]
    fn a_codex_session_counts_once_plain_compressed_and_archived() {
        let mut setup = Setup::new();
        let first = [
            meta("a", None),
            TURN.into(),
            count("2027-01-01T12:00:01Z", 10, 10),
        ];
        let mut text = rollout(&first);
        let path = setup
            .home
            .write("sessions/2027/01/01/rollout-1-a.jsonl", &text);
        setup.sync(Tool::Codex);
        assert_eq!(setup.total(Tool::Codex), (1, 100));

        // Goes on: model and session are remembered between two visits.
        text += &rollout(&[count("2027-01-01T12:00:02Z", 5, 15)]);
        fs::write(&path, &text).unwrap();
        setup.sync(Tool::Codex);
        assert_eq!(setup.total(Tool::Codex), (2, 150));

        let compressed = zstd::stream::encode_all(text.as_bytes(), 3).unwrap();
        setup
            .home
            .write("sessions/2027/01/01/rollout-1-a.jsonl.zst", &compressed);
        setup
            .home
            .write("archived_sessions/rollout-1-a.jsonl.zst", &compressed);
        assert!(!setup.sync(Tool::Codex).any());
        assert_eq!(setup.total(Tool::Codex), (2, 150));
    }

    #[test]
    fn a_fork_of_a_fork_adds_only_what_is_new() {
        let mut setup = Setup::new();
        let (one, two, three) = (
            count("2027-01-01T12:00:01Z", 10, 10),
            count("2027-01-02T12:00:01Z", 5, 15),
            count("2027-01-03T12:00:01Z", 1, 16),
        );
        let moved = |line: &str| {
            line.replace("2027-01-01", "2027-01-05")
                .replace("2027-01-02", "2027-01-05")
        };
        setup.home.write(
            "sessions/rollout-1-a.jsonl",
            rollout(&[meta("a", None), one.clone()]),
        );
        setup.home.write(
            "sessions/rollout-2-b.jsonl",
            rollout(&[meta("b", Some("a")), moved(&one), two.clone()]),
        );
        setup.home.write(
            "sessions/rollout-3-c.jsonl",
            rollout(&[meta("c", Some("b")), moved(&one), moved(&two), three]),
        );
        setup.sync(Tool::Codex);
        assert_eq!(setup.total(Tool::Codex), (3, 160));
    }

    #[test]
    fn a_cut_archive_is_reported_and_read_again_later() {
        let mut setup = Setup::new();
        let text = rollout(&[meta("a", None), count("2027-01-01T12:00:01Z", 10, 10)]);
        let compressed = zstd::stream::encode_all(text.as_bytes(), 3).unwrap();
        let path = setup.home.write(
            "sessions/rollout-1-a.jsonl.zst",
            &compressed[..compressed.len() / 2],
        );
        assert_eq!(setup.sync(Tool::Codex).files, 1);
        assert_eq!(
            setup.sync(Tool::Codex).files,
            1,
            "the problem must not disappear"
        );
        fs::write(path, compressed).unwrap();
        assert!(!setup.sync(Tool::Codex).any());
        assert_eq!(setup.total(Tool::Codex), (1, 100));
    }

    #[test]
    fn threads_without_a_session_are_a_separate_estimate() {
        let mut setup = Setup::new();
        setup.home.write(
            "sessions/rollout-1-a.jsonl",
            rollout(&[meta("a", None), count("2027-01-01T12:00:01Z", 10, 10)]),
        );
        for (name, lost) in [("state_4.sqlite", 9999), ("state_12.sqlite", 70)] {
            let threads = rusqlite::Connection::open(setup.home.path().join(name)).unwrap();
            threads
                .execute_batch(&format!(
                    "CREATE TABLE threads(id TEXT, tokens_used INTEGER, title TEXT);
                     INSERT INTO threads VALUES('a', 100, 'x'), ('gone', {lost}, 'x');"
                ))
                .unwrap();
        }
        setup.sync(Tool::Codex);
        assert_eq!(setup.total(Tool::Codex), (1, 100));
        assert_eq!(setup.index.codex_tokens_without_details().unwrap(), 70);
    }

    #[test]
    fn reads_antigravity_and_reports_a_foreign_database() {
        let mut setup = Setup::new();
        let folder = setup.home.path().join("antigravity").join("conversations");
        fs::create_dir_all(&folder).unwrap();
        antigravity::tests::conversation(&folder.join("a.db"), &[("one", 1_798_804_800)]);
        assert!(!setup.sync(Tool::Antigravity).any());
        setup
            .home
            .write("antigravity/conversations/b.db", "no database");
        assert_eq!(setup.sync(Tool::Antigravity).files, 1);
        assert_eq!(setup.total(Tool::Antigravity), (1, 3120));
    }
}
