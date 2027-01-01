# Plan

The goal: what [Token Lens for macOS](https://github.com/emirarslanoglu/token-lens) does, as a native Windows 11 app with its own code. Each step below is a [milestone](https://github.com/emirarslanoglu/token-lens-windows/milestones), its tasks are issues. This file says what and why, the issues say who and when.

## Technology

Proposed. The first milestone tests these choices before anything is built on them.

| Part | Choice | Why |
| --- | --- | --- |
| Language | C# on .NET 10 | Long-term support [until November 2028](https://dotnet.microsoft.com/platform/support/policy/dotnet-core) |
| Interface | WinUI 3 (Windows App SDK) | The look of Windows 11, and the SDK that Windows widgets use. If it needs too much memory while idle: WPF |
| Tray | Windows' own `Shell_NotifyIcon` | WinUI has no tray icon of its own |
| Databases | SQLite, opened read-only | Codex, Antigravity and OpenCode keep data in it |
| Keys | Windows Credential Manager | Only for providers that need an API key |
| Tests | xUnit with made-up records | Runs without the app and without real data |

Every further package needs a reason in its pull request. Windows 11 on x64 first, Arm64 when someone can test it.

## Structure

```text
session files, databases, provider APIs
        │  one reader per tool       TokenLens.Core/Providers
        ▼
snapshot per provider                TokenLens.Core/Domain
        │  refresh, index, alerts    TokenLens.Core/Services
        ▼
tray, Overview, Settings, widget     TokenLens.App
tokenlens command                    TokenLens.Cli
```

`TokenLens.Core` knows nothing about the interface, so all counting can be tested on its own. Views never read files of other tools.

## Where the data is

| Tool | Place | Gives |
| --- | --- | --- |
| Claude Code | `%USERPROFILE%\.claude\projects`, or `CLAUDE_CONFIG_DIR` | Tokens, models, projects, sessions |
| Codex | `%USERPROFILE%\.codex`: `sessions`, `archived_sessions`, `state_5.sqlite`, or `CODEX_HOME` | Tokens, models, projects |
| Codex limits | `codex app-server`, request `account/rateLimits/read` | Remaining limits. Codex signs itself in |
| Antigravity | Below `%USERPROFILE%\.gemini` and `%APPDATA%\Antigravity` | Tokens. Exact databases still to be checked |
| OpenCode | `%USERPROFILE%\.local\share\opencode\opencode.db` | Tokens, models |

These places exist on a Windows PC with the tools installed. Whether the records inside look the same as on a Mac is a task of its own. Sessions inside WSL are in a different home folder and come later.

## Milestones

### M0 · Foundation

- Small trial: tray icon, flyout window and idle memory with WinUI 3
- Solution with Core, App, Cli and tests. CI builds it on Windows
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
| WinUI 3 or WPF | WinUI 3 | M0, after measuring |
| How to sign | Unsigned at first. The Microsoft Store [signs packages itself](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/code-signing-options) and is the likely way to the Widgets board | M5 |
| Claude limits | Off until turned on, because it has to use the saved sign-in. Never renews or changes it | M2 |
