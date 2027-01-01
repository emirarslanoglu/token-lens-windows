# Security

## Report a problem

Please don't open a public issue. Use the [private form](https://github.com/emirarslanoglu/token-lens-windows/security/advisories/new) and say what happens, how to see it and which version you used.

There is no released version yet. Later, only the newest one gets security fixes.

## What the app may do

These rules are fixed before the first line of code. Changing one needs an issue labelled `ready`.

- **Usage data stays on the PC.** There is no server and no telemetry.
- **Files of other tools are read only.** They are never changed, moved or deleted.
- **Only counts are kept:** time, identifiers, model names, token numbers. Prompts, answers, tool output and session titles are never stored, shown or logged.
- **Folder names** are used for the project list, stay in memory and are never exported.
- **Sign-ins:** Codex is asked through its own app-server, its credentials are never opened. Claude limits are off until you turn them on. Then the access token is only read, kept in memory and sent only to Anthropic. It is never renewed.
- **API keys** you enter are stored in Windows Credential Manager and sent only to their provider, over HTTPS, without following redirects.
- **No administrator rights.**

Each new provider adds a line here that says exactly what it reads:

- **Claude Code:** session files. Taken from them: time, identifiers, model, mode, token numbers, working folder.
- **Codex:** session files, and identifiers and token numbers from its list of threads. Taken from them: the same as above.
- **Antigravity:** conversation databases. Taken from them: time, identifier, model, token numbers.

Token Lens keeps this in `%LOCALAPPDATA%\Token Lens\index.db`. Identifiers, file names and folders are only in it as hashes. A database left behind by a crash is read from a copy in the temporary folder, which is deleted right after.
