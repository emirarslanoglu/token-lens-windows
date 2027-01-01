//! Codex: `sessions` and `archived_sessions`, plain or compressed, and the
//! list of threads in `state_<n>.sqlite`. See docs/FORMATS.md.

use std::path::{Path, PathBuf};

use memchr::memmem;
use serde::{Deserialize, Serialize};

use crate::database;
use crate::hash::{Hash, folder_key, hash};
use crate::record::{Response, Tokens, Unreadable, parse_time};

#[derive(Deserialize)]
struct Kind {
    #[serde(rename = "type")]
    kind: Option<String>,
    payload: Option<PayloadKind>,
}

#[derive(Deserialize)]
struct PayloadKind {
    #[serde(rename = "type")]
    kind: Option<String>,
}

#[derive(Deserialize)]
struct Line<T> {
    timestamp: String,
    payload: T,
}

#[derive(Deserialize)]
struct SessionMeta {
    id: String,
    forked_from_id: Option<String>,
    cwd: Option<String>,
}

#[derive(Deserialize)]
struct TurnContext {
    model: Option<String>,
    cwd: Option<String>,
}

#[derive(Deserialize)]
struct TokenCount {
    info: Option<Info>,
}

#[derive(Deserialize)]
struct Info {
    last_token_usage: Usage,
    total_token_usage: Usage,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
struct Usage {
    input_tokens: u64,
    cached_input_tokens: u64,
    cache_write_input_tokens: u64,
    output_tokens: u64,
    reasoning_output_tokens: u64,
    total_tokens: u64,
}

impl Usage {
    fn add_to(self, hash: Hash) -> Hash {
        [
            self.input_tokens,
            self.cached_input_tokens,
            self.cache_write_input_tokens,
            self.output_tokens,
            self.reasoning_output_tokens,
        ]
        .into_iter()
        .fold(hash, |hash, number| hash.with(number.to_le_bytes()))
    }

    /// Codex counts cached input as part of the input. Here nothing overlaps.
    fn tokens(self) -> Tokens {
        let cached = self.cached_input_tokens.min(self.input_tokens);
        let written = self
            .cache_write_input_tokens
            .min(self.input_tokens - cached);
        Tokens {
            input: self.input_tokens - cached - written,
            cache_read: cached,
            cache_write_short: written,
            cache_write_long: 0,
            output: self.output_tokens,
        }
    }
}

/// What has to be remembered between lines, and between two visits to a file
/// that is still growing.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Reader {
    model: Option<String>,
    last_total: Option<Usage>,
    pub session: i64,
    /// The first session of a chain of forks. A fork repeats the counters of
    /// its parent with new times, so copies can only be told by the counters.
    pub root: i64,
    folder: Option<i64>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    /// A session starts. The caller sets `Reader::root` if it is a fork.
    Session {
        forked_from: Option<i64>,
    },
    Response(Response),
}

impl Reader {
    /// Tokens of the whole session so far, as Codex counts them.
    pub fn total(&self) -> u64 {
        self.last_total.map_or(0, |total| total.total_tokens)
    }

    pub fn read_line(&mut self, line: &[u8]) -> Result<Option<Event>, Unreadable> {
        let worth_it = [&b"token_count"[..], b"turn_context", b"session_meta"]
            .iter()
            .any(|word| memmem::find(line, word).is_some());
        if !worth_it {
            return Ok(None);
        }
        let kind: Kind = match serde_json::from_slice(line) {
            Ok(kind) => kind,
            Err(error) if error.is_data() => return Ok(None), // some other record
            Err(_) => return Err(Unreadable),
        };
        let payload = kind.payload.and_then(|payload| payload.kind);
        match (kind.kind.as_deref(), payload.as_deref()) {
            (Some("session_meta"), _) => {
                let meta: Line<SessionMeta> = decode(line)?;
                self.session = hash(meta.payload.id);
                self.root = self.session;
                self.folder = meta.payload.cwd.map(folder_key);
                let forked_from = meta.payload.forked_from_id.map(hash);
                Ok(Some(Event::Session { forked_from }))
            }
            (Some("turn_context"), _) => {
                let turn: Line<TurnContext> = decode(line)?;
                self.model = turn.payload.model.or(self.model.take());
                self.folder = turn.payload.cwd.map(folder_key).or(self.folder);
                Ok(None)
            }
            (Some("event_msg"), Some("token_count")) => {
                let count: Line<TokenCount> = decode(line)?;
                let Some(info) = count.payload.info else {
                    return Ok(None); // only limits
                };
                // The same state is sometimes written twice.
                if self.last_total.replace(info.total_token_usage) == Some(info.total_token_usage) {
                    return Ok(None);
                }
                let tokens = info.last_token_usage.tokens();
                if tokens.total() == 0 {
                    return Ok(None);
                }
                let id = Hash::new().with(self.root.to_le_bytes());
                let id = info
                    .last_token_usage
                    .add_to(info.total_token_usage.add_to(id));
                Ok(Some(Event::Response(Response {
                    id: id.finish(),
                    time: parse_time(&count.timestamp)?,
                    model: self.model.clone().unwrap_or_else(|| "unknown".into()),
                    tokens,
                    fast: false, // not recorded
                    session: self.session,
                    folder: self.folder,
                })))
            }
            _ => Ok(None),
        }
    }
}

fn decode<'a, T: Deserialize<'a>>(line: &'a [u8]) -> Result<T, Unreadable> {
    serde_json::from_slice(line).map_err(|_| Unreadable)
}

/// A thread as Codex lists it. Its session file may be gone.
#[derive(Debug, PartialEq, Eq)]
pub struct Thread {
    pub id: i64,
    pub tokens: u64,
}

pub fn read_threads(home: &Path) -> rusqlite::Result<Vec<Thread>> {
    let Some(path) = newest_state(home) else {
        return Ok(Vec::new());
    };
    let database = database::open(&path)?;
    // Titles and first messages are in the same table. Never select them.
    let mut query =
        database.prepare("SELECT id, tokens_used FROM threads WHERE tokens_used > 0")?;
    query
        .query_map([], |row| {
            Ok(Thread {
                id: hash(row.get_ref(0)?.as_str()?),
                tokens: row.get::<_, i64>(1)?.unsigned_abs(),
            })
        })?
        .collect()
}

fn newest_state(home: &Path) -> Option<PathBuf> {
    let number = |path: &PathBuf| {
        let name = path.file_name()?.to_str()?;
        name.strip_prefix("state_")?
            .strip_suffix(".sqlite")?
            .parse::<u32>()
            .ok()
    };
    std::fs::read_dir(home)
        .ok()?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| number(path).is_some())
        .max_by_key(number)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn meta(id: &str, parent: Option<&str>) -> String {
        let fork = parent.map_or(String::new(), |id| format!(r#","forked_from_id":"{id}""#));
        format!(
            r#"{{"timestamp":"2027-01-01T12:00:00Z","type":"session_meta","payload":{{"id":"{id}"{fork},"cwd":"C:\\Work"}}}}"#
        )
    }

    pub const TURN: &str = r#"{"timestamp":"2027-01-01T12:00:00Z","type":"turn_context","payload":{"model":"example-model"}}"#;

    pub fn count(time: &str, last: u64, total: u64) -> String {
        let usage = |n: u64| {
            format!(
                r#"{{"input_tokens":{},"cached_input_tokens":{},"cache_write_input_tokens":1,"output_tokens":{n},"reasoning_output_tokens":1,"total_tokens":{}}}"#,
                n * 9,
                n * 5,
                n * 10
            )
        };
        format!(
            r#"{{"timestamp":"{time}","type":"event_msg","payload":{{"type":"token_count","info":{{"last_token_usage":{},"total_token_usage":{}}}}}}}"#,
            usage(last),
            usage(total)
        )
    }

    fn responses(lines: &[String]) -> Vec<Response> {
        let mut reader = Reader::default();
        let mut found = Vec::new();
        for line in lines {
            match reader.read_line(line.as_bytes()).unwrap() {
                Some(Event::Session {
                    forked_from: Some(parent),
                }) => reader.root = parent,
                Some(Event::Response(response)) => found.push(response),
                _ => {}
            }
        }
        found
    }

    #[test]
    fn cached_input_is_not_counted_twice() {
        let found = responses(&[
            meta("a", None),
            TURN.into(),
            count("2027-01-01T12:00:01Z", 10, 10),
        ]);
        let expected = Tokens {
            input: 39,
            cache_read: 50,
            cache_write_short: 1,
            cache_write_long: 0,
            output: 10,
        };
        assert_eq!(found[0].tokens, expected);
        assert_eq!(found[0].tokens.total(), 100);
        assert_eq!(found[0].model, "example-model");
    }

    #[test]
    fn a_repeated_state_counts_once() {
        let found = responses(&[
            meta("a", None),
            count("2027-01-01T12:00:01Z", 10, 10),
            count("2027-01-01T12:00:02Z", 10, 10),
            count("2027-01-01T12:00:03Z", 10, 20),
        ]);
        assert_eq!(found.len(), 2);
        assert_ne!(found[0].id, found[1].id);
    }

    #[test]
    fn a_fork_repeats_the_responses_of_its_parent() {
        let parent = responses(&[meta("a", None), count("2027-01-01T12:00:01Z", 10, 10)]);
        let fork = responses(&[
            meta("b", Some("a")),
            count("2027-01-02T12:00:01Z", 10, 10),
            count("2027-01-02T12:00:02Z", 5, 15),
        ]);
        assert_eq!(parent[0].id, fork[0].id);
        assert_ne!(parent[0].id, fork[1].id);
    }

    #[test]
    fn equal_counters_in_unrelated_sessions_are_two_responses() {
        let one = responses(&[meta("a", None), count("2027-01-01T12:00:01Z", 10, 10)]);
        let two = responses(&[meta("b", None), count("2027-01-01T12:00:01Z", 10, 10)]);
        assert_ne!(one[0].id, two[0].id);
    }

    #[test]
    fn limits_without_usage_and_other_records_are_skipped() {
        let found = responses(&[
            r#"{"timestamp":"x","type":"event_msg","payload":{"type":"token_count","info":null}}"#
                .into(),
            r#"{"type":"response_item","payload":["token_count"]}"#.into(),
        ]);
        assert!(found.is_empty());
    }

    #[test]
    fn a_cut_line_is_reported() {
        let line = count("2027-01-01T12:00:01Z", 10, 10);
        assert_eq!(
            Reader::default().read_line(&line.as_bytes()[..90]),
            Err(Unreadable)
        );
    }
}
