# Command line

`tokenlens.exe` shows the same numbers as the app. It works without the app running.

```text
> tokenlens status
                             Today          Last 30 days              All time
Claude Code           1.2M  $3.40         25.0M  $61.20        80.3M  $190.75
Codex                          –           4.1M  $2.85         9.6M  ≥ $6.10

A ≥ or "no price" means that some models have no known API price.
```

Days follow the clock of the PC. "Last 30 days" includes today. Costs are what the same tokens would cost at the provider's standard API prices, not what a subscription costs. Codex doesn't record its faster mode, so that is counted at the standard price.

The first call reads everything, later ones only what was added. If something can't be read, a line below the table says so, because the numbers may then be too low.

## For scripts

`tokenlens status --json` prints an object with `schemaVersion` and `tools`. The version only goes up when a field is removed or changes its meaning. New fields can appear at any time.

| Field of a tool | |
| --- | --- |
| `name` | `Claude Code`, `Codex` or `Antigravity`. Tools without data are left out |
| `today`, `last30Days`, `allTime` | See below |
| `tokensWithoutDetails` | Tokens Codex lists for sessions that no longer exist. Not part of the other numbers |
| `unreadableFiles`, `unreadableRecords` | Above 0, the numbers may be too low |

| Field of a period | |
| --- | --- |
| `responses` | Answers of a model |
| `tokens` | Sum of the next five, which don't overlap |
| `input`, `cacheRead`, `cacheWriteShort`, `cacheWriteLong`, `output` | `Short` and `Long` are the cheaper and the more expensive kind of cache write |
| `costUSD` | Without the tokens in `unpricedTokens` |
| `unpricedTokens` | Tokens of models without a known price |

The exit code is 0, or 1 if the index can't be used, or 2 for unknown arguments.

## Files

What was read is remembered in `%LOCALAPPDATA%\Token Lens\index.db`. It holds counts, times, model names and hashes, and it is the only place that still knows sessions a tool has deleted. Set `TOKENLENS_DATA` to use another folder.
