# Record formats on Windows

What Claude Code, Codex and Antigravity write on a Windows 11 PC, seen in January 2027. Found by listing field names, types and how counters relate, without reading conversations. None of these formats is documented as stable, so a reader must expect missing and new fields. All examples are made up.

## Claude Code

`%USERPROFILE%\.claude\projects\<folder>\<session>.jsonl`, or below `CLAUDE_CONFIG_DIR`. Subagents write their own files further down, so search every level. One JSON object per line.

`<folder>` is the working folder with every character except letters and digits replaced by `-`. On Windows it starts with the drive: `C:\Work\demo-app` becomes `C--Work-demo-app`. That can't be turned back into a path. Use `cwd` for the name.

Only lines with `"type": "assistant"` count:

```json
{
  "type": "assistant",
  "timestamp": "2027-01-01T12:00:00.000Z",
  "sessionId": "session-1",
  "requestId": "request-1",
  "cwd": "C:\\Work\\demo-app",
  "isSidechain": false,
  "effort": "medium",
  "message": {
    "id": "message-1",
    "model": "example-model",
    "usage": {
      "input_tokens": 10,
      "output_tokens": 200,
      "cache_read_input_tokens": 5000,
      "cache_creation_input_tokens": 300,
      "cache_creation": {
        "ephemeral_5m_input_tokens": 100,
        "ephemeral_1h_input_tokens": 200
      }
    }
  }
}
```

- **Most responses are on several lines,** one per part of the answer, each with the full usage. Count `message.id` with `requestId` once. Adding up lines gives several times too much.
- The four token counts don't overlap. `cache_creation` splits `cache_creation_input_tokens` by price.
- `isSidechain` and `agentId` mark subagents, `attributionSkill` and `attributionMcpServer` skills and MCP results. They may be missing.
- There are many other line types, and they change. Skip what you don't know.
- `message.content` is the conversation. Don't decode it.

## Codex

`%USERPROFILE%\.codex`, or `CODEX_HOME`. Sessions are in `sessions\<year>\<month>\<day>` and `archived_sessions`, named `rollout-<time>-<id>.jsonl`. Older ones are compressed with Zstandard to `.jsonl.zst`. On the PC looked at, every session was.

Lines have `timestamp`, `type` and `payload`:

| `type` | Use |
| --- | --- |
| `session_meta` | `id`, `cwd`, `parent_thread_id` and `forked_from_id` for copies |
| `turn_context` | `model`, `effort` and `cwd` for what follows |
| `event_msg` with `payload.type` `token_count` | Usage so far and the limits |
| `token_usage_record` | Usage per response with a `response_id`. Only some sessions have it |

```json
{
  "timestamp": "2027-01-01T12:00:00.000Z",
  "type": "event_msg",
  "payload": {
    "type": "token_count",
    "info": {
      "last_token_usage": {
        "input_tokens": 1000,
        "cached_input_tokens": 800,
        "cache_write_input_tokens": 0,
        "output_tokens": 50,
        "reasoning_output_tokens": 20,
        "total_tokens": 1050
      },
      "total_token_usage": {
        "input_tokens": 3000,
        "cached_input_tokens": 2400,
        "cache_write_input_tokens": 0,
        "output_tokens": 150,
        "reasoning_output_tokens": 60,
        "total_tokens": 3150
      }
    },
    "rate_limits": {
      "primary": { "used_percent": 12.0, "window_minutes": 300, "resets_at": 1798812000 },
      "secondary": { "used_percent": 30.0, "window_minutes": 10080, "resets_at": 1799330400 }
    }
  }
}
```

Checked on every record of the PC looked at:

- `total_tokens` is `input_tokens` plus `output_tokens`. **Cached and cache-write tokens are part of the input,** reasoning is part of the output. This differs from Claude Code.
- The same totals can be written twice in a row. Without these repeats, all `last_token_usage` of a session add up to its final `total_token_usage`.
- `info`, `secondary` and single limits can be `null`.
- **A fork repeats the counters of its parent** with new times and no common identifier. Equal `last_token_usage` and `total_token_usage` within one chain of `forked_from_id` are the same response. Subagents have a `parent_thread_id`, but start at zero and are not copies.
- `tokens_used` in the list of threads equals the last `total_tokens` of the session.

`state_5.sqlite` has a table `threads` with `id`, `cwd`, `model`, `tokens_used`, `created_at` and `rollout_path`. The number in the file name has changed before. It also holds `title`, `preview` and `first_user_message`, which are conversation: never select them.

## Antigravity

`%USERPROFILE%\.gemini\antigravity\conversations\<id>.db`, one SQLite database per conversation. The table `gen_metadata` has one row per request. Its `data` is a [protobuf](https://protobuf.dev/programming-guides/encoding/) message without a published description.

Little was there to look at, so this is a **starting point, not a result**:

| Field | Probably |
| --- | --- |
| 1 › 4 › 2 | Input tokens |
| 1 › 4 › 3 | Output tokens |
| 1 › 4 › 5 | Tokens read from the cache. Missing if there were none |
| 1 › 4 › 9 and 10 | Two parts of the output, they add up to field 3 |
| 1 › 4 › 11 | Identifier of the response, different in every row |
| 1 › 19 | Model name |
| 2 | Packed numbers: the steps this request made, `idx` in the table `steps` |

The request has no time. The step has one: `metadata` in `steps`, field 1 › 1, in seconds since 1970.

Open: whether the input already contains the cached tokens, and whether the numbers match what Antigravity shows. Token Lens takes them as separate, because in most requests the cache part was larger than the input. `conversation_summaries.db` beside the folder holds titles and text. It isn't needed.

## The same on all three

- A database whose app was closed can lack its `-wal` and `-shm` files. Test both states.
- Files can be written to while they are read. A last line without a line break isn't finished.
- Windows paths ignore upper and lower case, and appear with `\` and `/`. Compare them accordingly.
