# Plan

The goal: what [Token Lens for macOS](https://github.com/emirarslanoglu/token-lens) does, as a native Windows 11 app with its own code. Each step below is a [milestone](https://github.com/emirarslanoglu/token-lens-windows/milestones), its tasks are issues. This file says what and why, the issues say who and when.

## Technology

| Part | Choice | Why |
| --- | --- | --- |
| Language | Rust | No runtime beside the app, and fast enough to read gigabytes of sessions |
| Interface | [Slint](https://slint.dev), drawn by the processor | A tenth of the memory of WinUI, see below |
| Tray | Windows' own `Shell_NotifyIcon` | Tells where the icon is, so the flyout can open above it |
| Databases | SQLite, opened read-only | Codex, Antigravity and OpenCode keep data in it |
| Index | SQLite in `%LOCALAPPDATA%\Token Lens` | Survives a crash while writing, and several programs can use it at once |
| Keys | Windows Credential Manager | Only for providers that need an API key |
| Tests | `cargo test` with made-up records | Runs without the app and without real data |

Every further package needs a reason in its pull request. Windows 11 on x64 first, Arm64 when someone can test it.

### How it was chosen

The same small app, a tray icon with one window, was built five times and measured on one Windows 11 PC in January 2027. Memory is the private working set, the part no other program shares.

| Trial | Window never opened | Opened, then closed | Files to ship |
| --- | --- | --- | --- |
| C#, WinUI 3 | 20 MB | 31 MB | 232 MB |
| C#, WPF | 9 MB | 26 MB | 140 MB |
| Rust, WinUI 3 (`windows-reactor`, a preview) | 15 MB | 27 MB | 59 MB |
| **Rust, Slint** | **2 MB** | **3 MB** | **8 MB** |
| Rust, tray icon only | 1 MB | | 0.3 MB |

None used noticeable processor time while idle. The interface decides, not the language: with WinUI, Rust saves little. A Slint window with a chart, rings, bars and buttons took about 4 MB, so the lead holds with something to show.

What Slint costs us: it imitates Windows controls instead of using them, and has no see-through Mica background. Its [royalty-free license](https://github.com/slint-ui/slint/blob/master/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md) asks for a visible credit, which goes into the app's About page.

The app itself is measured with `scripts/measure-idle.ps1`:

| State | Memory | Processor time |
| --- | --- | --- |
| Flyout never opened | 2.1 MB | 0 ms in 10 min |
| Opened, then closed | 3.1 MB | 63 ms in 10 min |

## Structure

```text
session files, databases, provider APIs
        │  one reader per tool, index, prices
        ▼
totals per tool                      crates/core
        │
        ▼
tray, Overview, Settings, widget     crates/app    token-lens.exe
tokenlens command                    crates/cli    tokenlens.exe
```

`core` knows nothing about the interface and has no `unsafe` code, so all counting can be tested on its own. In `app`, only `tray.rs` and `native.rs` call Windows directly. Views never read files of other tools.

## Where the data is

| Tool | Place | Gives |
| --- | --- | --- |
| Claude Code | `%USERPROFILE%\.claude\projects`, or `CLAUDE_CONFIG_DIR` | Tokens, models, projects, sessions |
| Codex | `%USERPROFILE%\.codex`: `sessions`, `archived_sessions`, `state_5.sqlite`, or `CODEX_HOME` | Tokens, models, projects |
| Codex limits | `codex app-server`, request `account/rateLimits/read` | Remaining limits. Codex signs itself in |
| Antigravity | `%USERPROFILE%\.gemini\antigravity\conversations` | Tokens, models. Meaning of the fields [not certain](FORMATS.md#antigravity) |
| OpenCode | `%USERPROFILE%\.local\share\opencode\opencode.db` | Tokens, models |

Prices are in [prices.json](../crates/core/src/prices.json), each with the provider's official page. Costs use the standard API prices. A price that changes gets a second entry with its first day, so older days keep their cost.

[FORMATS.md](FORMATS.md) describes the records of the first three. Sessions inside WSL are in a different home folder and come later.

## Milestones

### M0 · Foundation

- Trials that decide the language and the interface
- Workspace with core, app, command line and tests. CI builds it on Windows
- Record formats of Claude Code, Codex and Antigravity on Windows, with made-up examples

**Done when** an empty app sits in the tray, CI is green and the memory figure is written down.

### M1 · Numbers you can trust

- Readers for Claude Code, Codex (also compressed sessions) and Antigravity
- Each response counts once, even if it is in several files
- Index: reads only what was added, keeps counts of deleted sessions
- Prices with cache reads, five-minute and one-hour cache writes, long context

**Done when** `tokenlens status` prints today and 30 days, and the totals match an independent count of the same files.

### M2 · Tray app

- Flyout with today, 30 days and each tool
- Limits of Codex and Claude with reset times
- Settings: tools, refresh, start with Windows, appearance

**Done when** it can be used every day.

### M3 · Overview

- All Time, 7 and 30 days, charts, models, comparison of periods
- Projects, where tokens went, weekly summary, subscription value
- CSV export, privacy mode

### M4 · Desktop widget and alerts

- Widget window on the desktop in three sizes
- Notifications for limits, forecast, snooze, weekly summary
- Global shortcut

### M5 · Install and update

- Download, install with one line, update from inside the app
- Releases built by CI from `main`
- Languages: English first, then Turkish and German, then the other languages of the Mac app

**Done when** someone without developer tools can install it. First public version.

### M6 · The rest of the Mac app

- OpenCode, then the other local tools: Gemini CLI, Kiro, Warp, Qoder, Qwen Code, Cline, Grok Build, Mistral Vibe, Windsurf, JetBrains AI
- Connections with a key or sign-in: OpenAI API, Anthropic API, DeepSeek, Kimi, OpenRouter, Ollama, Cursor, GitHub Copilot, Perplexity, ElevenLabs, Z.ai, MiniMax, v0
- Several accounts per tool, account sets
- Windows Widgets board

A tool is added when someone uses it on Windows and can check the result.

## Different from the Mac

| Mac | Windows | Reason |
| --- | --- | --- |
| Menu bar with a number | Tray icon, number in the tooltip and flyout | The tray only has room for an icon |
| WidgetKit widget | Own widget window first, Widgets board later | The board [only accepts packaged apps](https://learn.microsoft.com/en-us/windows/apps/develop/widgets/widget-provider-manifest), and packages must be signed |
| Keychain | Credential Manager | |
| Apple Shortcuts | `tokenlens` command | Nothing equivalent on Windows |

## Open decisions

| Question | Now | Decide by |
| --- | --- | --- |
| How to sign | Unsigned at first. The Microsoft Store [signs packages itself](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/code-signing-options) and is the likely way to the Widgets board | M5 |
| Claude limits | Off until turned on, because it has to use the saved sign-in. Never renews or changes it | M2 |
