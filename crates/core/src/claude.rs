//! Claude Code: `projects/**/*.jsonl`. See docs/FORMATS.md.

use memchr::memmem;
use serde::Deserialize;

use crate::hash::{Hash, folder_key, hash};
use crate::record::{Response, Tokens, Unreadable, parse_time};

#[derive(Deserialize)]
struct Kind<'a> {
    #[serde(rename = "type", borrow)]
    kind: Option<std::borrow::Cow<'a, str>>,
}

// Fields that hold conversation are left out on purpose: serde skips them.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    timestamp: String,
    request_id: Option<String>,
    session_id: Option<String>,
    cwd: Option<String>,
    message: Message,
}

#[derive(Deserialize)]
struct Message {
    id: Option<String>,
    model: Option<String>,
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct Usage {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
    cache_creation: Option<CacheCreation>,
    speed: Option<String>,
}

#[derive(Deserialize)]
struct CacheCreation {
    ephemeral_1h_input_tokens: Option<u64>,
}

pub fn read_line(line: &[u8]) -> Result<Option<Response>, Unreadable> {
    // Most lines are something else. This is much faster than decoding them.
    if memmem::find(line, b"\"usage\"").is_none() || memmem::find(line, b"assistant").is_none() {
        return Ok(None);
    }
    let kind: Kind = serde_json::from_slice(line).map_err(|_| Unreadable)?;
    if kind.kind.as_deref() != Some("assistant") {
        return Ok(None);
    }
    let line: Line = serde_json::from_slice(line).map_err(|_| Unreadable)?;
    let Some(usage) = line.message.usage else {
        return Ok(None);
    };

    let written = usage.cache_creation_input_tokens.unwrap_or(0);
    let long = usage
        .cache_creation
        .and_then(|creation| creation.ephemeral_1h_input_tokens)
        .unwrap_or(0)
        .min(written);
    let tokens = Tokens {
        input: usage.input_tokens.unwrap_or(0),
        cache_read: usage.cache_read_input_tokens.unwrap_or(0),
        cache_write_short: written - long,
        cache_write_long: long,
        output: usage.output_tokens.unwrap_or(0),
    };
    // Error messages are written like answers, without tokens.
    if tokens.total() == 0 {
        return Ok(None);
    }

    let id = line.message.id.ok_or(Unreadable)?;
    let request = line.request_id.unwrap_or_default();
    Ok(Some(Response {
        id: Hash::new().with(id).with(request).finish(),
        time: parse_time(&line.timestamp)?,
        model: line.message.model.unwrap_or_else(|| "unknown".into()),
        tokens,
        fast: usage.speed.as_deref() == Some("fast"),
        session: hash(line.session_id.unwrap_or_default()),
        folder: line.cwd.map(folder_key),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &str = r#"{"type":"assistant","timestamp":"2027-01-01T12:00:00.000Z",
        "sessionId":"s","requestId":"r","cwd":"C:\\Work\\demo-app","effort":"medium",
        "message":{"id":"m","model":"example-model","content":[{"type":"text","text":"\"usage\""}],
        "usage":{"input_tokens":10,"output_tokens":200,"cache_read_input_tokens":5000,
        "cache_creation_input_tokens":300,"speed":"standard",
        "cache_creation":{"ephemeral_5m_input_tokens":100,"ephemeral_1h_input_tokens":200}}}}"#;

    #[test]
    fn reads_every_kind_of_token() {
        let response = read_line(LINE.as_bytes()).unwrap().unwrap();
        let expected = Tokens {
            input: 10,
            cache_read: 5000,
            cache_write_short: 100,
            cache_write_long: 200,
            output: 200,
        };
        assert_eq!(response.tokens, expected);
        assert_eq!(response.time, 1_798_804_800);
        assert_eq!(response.model, "example-model");
        assert_eq!(response.folder, Some(folder_key(r"C:\Work\demo-app")));
        assert!(!response.fast);
    }

    #[test]
    fn older_records_without_the_split_count_as_short_writes() {
        let line = LINE.replace(
            r#""ephemeral_5m_input_tokens":100,"ephemeral_1h_input_tokens":200"#,
            "",
        );
        let tokens = read_line(line.as_bytes()).unwrap().unwrap().tokens;
        assert_eq!(
            (tokens.cache_write_short, tokens.cache_write_long),
            (300, 0)
        );
    }

    #[test]
    fn a_person_writing_about_usage_is_not_an_answer() {
        let line = r#"{"type":"user","message":"the \"usage\" of an assistant","usage":1}"#;
        assert_eq!(read_line(line.as_bytes()), Ok(None));
    }

    #[test]
    fn an_answer_without_tokens_does_not_count() {
        let line = r#"{"type":"assistant","timestamp":"2027-01-01T12:00:00Z",
            "message":{"id":"m","usage":{"input_tokens":0,"output_tokens":0}}}"#;
        assert_eq!(read_line(line.as_bytes()), Ok(None));
    }

    #[test]
    fn a_damaged_answer_is_reported() {
        assert_eq!(read_line(&LINE.as_bytes()[..300]), Err(Unreadable));
    }
}
