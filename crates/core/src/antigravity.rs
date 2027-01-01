//! Antigravity: one database per conversation. The records are protobuf
//! without a published description, see docs/FORMATS.md.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension};

use crate::database;
use crate::hash::{Hash, hash};
use crate::protobuf::{self, count, message};
use crate::record::{Response, Tokens, Unreadable};

/// Every request of a conversation, and how many could not be read.
pub fn read(path: &Path) -> rusqlite::Result<(Vec<Response>, u64)> {
    let conversation = hash(path.file_stem().unwrap_or_default().as_encoded_bytes());
    let database = database::open(path)?;
    let mut query = database.prepare("SELECT idx, data FROM gen_metadata ORDER BY idx")?;
    let mut rows = query.query([])?;

    let (mut found, mut unreadable) = (Vec::new(), 0);
    while let Some(row) = rows.next()? {
        let index: i64 = row.get(0)?;
        let data: Vec<u8> = row.get(1)?;
        match request(&database, conversation, index, &data)? {
            Ok(Some(response)) => found.push(response),
            Ok(None) => {}
            Err(Unreadable) => unreadable += 1,
        }
    }
    Ok((found, unreadable))
}

type Read<T> = Result<T, Unreadable>;

fn request(
    database: &Connection,
    conversation: i64,
    index: i64,
    data: &[u8],
) -> rusqlite::Result<Read<Option<Response>>> {
    let parsed = match usage(data) {
        Ok(Some(parsed)) => parsed,
        Ok(None) => return Ok(Ok(None)),
        Err(error) => return Ok(Err(error)),
    };
    // The request has no time of its own, but names the steps it made.
    let metadata: Option<Vec<u8>> = database
        .prepare_cached("SELECT metadata FROM steps WHERE idx = ?")?
        .query_row([parsed.step], |row| row.get(0))
        .optional()?
        .flatten();
    let Some(Ok(time)) = metadata.as_deref().map(step_time) else {
        return Ok(Err(Unreadable));
    };

    let id = match parsed.id {
        Some(id) => hash(id),
        None => Hash::new()
            .with(conversation.to_le_bytes())
            .with(index.to_le_bytes())
            .finish(),
    };
    Ok(Ok(Some(Response {
        id,
        time,
        model: parsed.model,
        tokens: parsed.tokens,
        fast: false,
        session: conversation,
        folder: None,
    })))
}

struct Parsed<'a> {
    id: Option<&'a [u8]>,
    step: i64,
    model: String,
    tokens: Tokens,
}

fn usage(data: &[u8]) -> Read<Option<Parsed<'_>>> {
    let Some(details) = message(data, 1)? else {
        return Ok(None);
    };
    let Some(usage) = message(details, 4)? else {
        return Ok(None); // failed before the model answered
    };
    let tokens = Tokens {
        input: count(usage, 2)?,
        cache_read: count(usage, 5)?,
        output: count(usage, 3)?,
        ..Default::default()
    };
    if tokens.total() == 0 {
        return Ok(None);
    }
    let mut steps = message(data, 2)?.ok_or(Unreadable)?;
    let step = i64::try_from(protobuf::number(&mut steps)?).map_err(|_| Unreadable)?;
    let model = message(details, 19)?.map_or("unknown".into(), |name| {
        String::from_utf8_lossy(name).into_owned()
    });
    Ok(Some(Parsed {
        id: message(usage, 11)?.filter(|id| !id.is_empty()),
        step,
        model,
        tokens,
    }))
}

fn step_time(metadata: &[u8]) -> Read<i64> {
    let started = message(metadata, 1)?.ok_or(Unreadable)?;
    match count(started, 1)? {
        0 => Err(Unreadable),
        seconds => i64::try_from(seconds).map_err(|_| Unreadable),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::protobuf::write::{bytes, count};
    use crate::test_folder::TestFolder;

    pub fn conversation(path: &Path, requests: &[(&str, u64)]) {
        let database = Connection::open(path).unwrap();
        database
            .execute_batch(
                "PRAGMA journal_mode=WAL;
                 CREATE TABLE gen_metadata(idx INTEGER, data BLOB);
                 CREATE TABLE steps(idx INTEGER, metadata BLOB);",
            )
            .unwrap();
        for (index, (id, seconds)) in requests.iter().enumerate() {
            let usage = [count(2, 100), count(3, 20), count(5, 3000), bytes(11, id)].concat();
            let details = [bytes(4, usage), bytes(19, "example-model")].concat();
            let step = index as u64 * 2 + 1;
            let data = [bytes(2, [step as u8]), bytes(1, details)].concat();
            database
                .execute(
                    "INSERT INTO gen_metadata VALUES(?, ?)",
                    (index as i64, data),
                )
                .unwrap();
            let metadata = bytes(1, count(1, *seconds));
            database
                .execute("INSERT INTO steps VALUES(?, ?)", (step as i64, metadata))
                .unwrap();
        }
    }

    #[test]
    fn reads_tokens_model_and_time() {
        let folder = TestFolder::new();
        let path = folder.path().join("a.db");
        conversation(&path, &[("one", 1_798_804_800), ("two", 1_798_804_900)]);

        let (found, unreadable) = read(&path).unwrap();
        assert_eq!((found.len(), unreadable), (2, 0));
        let expected = Tokens {
            input: 100,
            cache_read: 3000,
            output: 20,
            ..Default::default()
        };
        assert_eq!(found[1].tokens, expected);
        assert_eq!(found[1].time, 1_798_804_900);
        assert_eq!(found[1].model, "example-model");
    }

    #[test]
    fn a_copied_conversation_has_the_same_requests() {
        let folder = TestFolder::new();
        let (one, two) = (folder.path().join("a.db"), folder.path().join("b.db"));
        conversation(&one, &[("one", 1_798_804_800)]);
        conversation(&two, &[("one", 1_798_804_800)]);
        assert_eq!(read(&one).unwrap().0[0].id, read(&two).unwrap().0[0].id);
    }

    #[test]
    fn a_request_without_time_or_with_damage_is_reported() {
        let folder = TestFolder::new();
        let path = folder.path().join("a.db");
        conversation(&path, &[("one", 1_798_804_800), ("two", 1_798_804_900)]);
        let database = Connection::open(&path).unwrap();
        database
            .execute("DELETE FROM steps WHERE idx = 1", [])
            .unwrap();
        database
            .execute("UPDATE gen_metadata SET data = x'0aff' WHERE idx = 1", [])
            .unwrap();
        drop(database);
        let (found, unreadable) = read(&path).unwrap();
        assert_eq!((found.len(), unreadable), (0, 2));
    }

    #[test]
    fn another_kind_of_database_is_an_error() {
        let folder = TestFolder::new();
        let path = folder.path().join("a.db");
        Connection::open(&path)
            .unwrap()
            .execute_batch("CREATE TABLE t(a)")
            .unwrap();
        assert!(read(&path).is_err());
    }
}
