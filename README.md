![Token Lens for Windows, drawing with sample numbers](docs/overview.svg)

# Token Lens for Windows

See how many tokens your AI coding tools used today and over the last 30 days, what that would cost at API prices, and how much of each limit is left. In the system tray and on your desktop.

> **Status: just started.** There is no app to download yet. The [command line](docs/cli.md) already counts, the tray app is still an empty window. See the [plan](docs/PLAN.md) and the [open work](https://github.com/emirarslanoglu/token-lens-windows/issues). The picture above is a drawing, not a screenshot.

Looking for the Mac app? That is [Token Lens for macOS](https://github.com/emirarslanoglu/token-lens).

## What it will do

| | |
| --- | --- |
| **Tray** | One click shows today, the last 30 days and the remaining limits of each tool |
| **Overview** | A window with All Time, charts, models, projects, a weekly summary and where the tokens went |
| **Desktop widget** | The same numbers on the desktop, without opening anything |
| **Alerts** | A notification before a limit runs out, if you want it |
| **Command line** | `tokenlens status` for scripts |

It starts with Claude Code, Codex and Antigravity. OpenCode and others follow. The [plan](docs/PLAN.md) has the full list and the order.

## Principles

1. **Correct numbers.** What isn't certain is marked as an estimate or left out.
2. **Private.** It reads files that are already on your PC and sends no usage data anywhere. It never keeps the text of a conversation. See [SECURITY.md](SECURITY.md).
3. **Light.** A few megabytes of memory and close to no CPU while idle. Old sessions are read once.
4. **Readable at a glance.** It fits in with Windows 11, in light and dark.

## Written from scratch

Token Lens for Windows has the same goals as the Mac app and its own code. The Mac app is based on UsageNow. Nothing from UsageNow is used here: no source, no text, no artwork.

## Help

Ideas and problems belong in the [issues](https://github.com/emirarslanoglu/token-lens-windows/issues). [CONTRIBUTING.md](CONTRIBUTING.md) says how to help, with or without a coding agent.

## License

[MIT](LICENSE). Written in Rust, made with [Slint](https://slint.dev). Token Lens is independent of the tools it shows. Their names belong to their owners and only identify the service.
