# Changes

Each version's section becomes its release notes on GitHub. Triton Code shows
the `- ` lines once, on the first start of that version, and `/release-notes`
shows them again.

## 0.8.23

- When the bundled npm `@openai/codex` package is missing its platform binary, Triton Code now falls back to `codex` on `PATH` instead of pointing at the broken bundled copy.
- When the engine stops unexpectedly in fullscreen mode, Triton Code now prints the error from `engine.log` and the log path after leaving the alternate screen and exits with code `1`.

## 0.8.22

- `/model`, `/skills`, `/mcp`, `/plugins`, `/hooks`, `/mode`, `/effort`, `/resume`, `/tui`, and `/notify` now open an interactive picker above the input instead of printing plain text.
- `/model` lets you pick a model with arrow keys and adjust thinking effort with `←` and `→` before saving.
- `/skills` lists all installed skills (on and off), supports `/` search, and toggles skills on or off with `space` or `enter`.
- `/mcp` lists configured MCP servers (including disabled ones) with `/` search, `space` to toggle on or off, and `enter` to view tools, reload, log in, log out, or remove.
- `/plugins` has `Installed`, `Discover`, and `Marketplaces` tabs (`tab` or `←`/`→`) with `/` search to enable, disable, install, or remove plugins.
- `/hooks` lets you trust or untrust hooks right from the list with `space` or `enter`.
- Commands with arguments (such as `/model <name>` or `/mcp add ...`) and `--plain` mode continue to work as before.
- Reliability and bug fixes across core, session handling, terminal rendering, updates, and packaging.

## 0.8.21

- In plan mode, a placeholder plan (empty, a few words, or one `[...]` line) is no longer put to you to approve: the agent is asked once to do its research and write the real plan.

## 0.8.2

- `/update` looks for a newer version now and installs it, saying each step in the conversation.
- The row under the input shows `checking for updates…` and `installing 0.8.1…` while they run.
- `/status` has an `update:` row: the running version, what the last look found and when, and how updates come.
- Triton Code looks for a newer version at most every ten minutes (was half an hour), and once an hour while it runs.

## 0.8.1

- Some gateway models (such as GLM) cannot read a picture that the agent's picture tool shows them, and the conversation got stuck on an error. Triton Code now offers to go on in a copy without the picture, and keeps the picture tool off for that model (`"noToolPictures"` in `triton.json`).

## 0.8.0

- Go back to an earlier message: `esc` twice on an empty input, or `/rewind`. Choose the conversation, the code, or both.
- `/rename <name>` names the conversation; `/resume` and `/status` show the name.
- `/fork` goes on in a copy of the conversation; the original stays and can be resumed.
- `/review` asks the agent to review the uncommitted changes; `/review <what>` names what to review.
- `/add-dir <folder>` and `--add-dir <folder>` let the agent also work in another folder.
- `ctrl+r` searches what you sent before; `enter` puts the match in the input to change.
- `ctrl+g` opens the message in your own text editor (`$VISUAL`, `$EDITOR` or `vi`); its text comes back to the input.
- `/vim` turns vim keys for the input on or off, and the choice is kept for the next start.
- `/bg <command>` runs a shell command in the background while you keep working; `/bg` lists them, `/bg show <n>` and `/bg stop <n>`. Their output goes along with your next message.
- When a turn that ran 10 seconds or more ends, or a question waits, the terminal shows a notification and rings; `/notify on | bell | off`.
- `"statusLine"` in `triton.json` runs a command of yours and shows its first line under the input; `/statusline` explains it.
- `-p` with `--output-format json` prints one JSON object at the end; `stream-json` prints each engine notice as a JSON line too.

## 0.7.1

- On Windows, an image file dragged into the terminal is now attached as a picture: the backslashes in its path are kept.

## 0.7.0

- Triton Code updates itself: at each start it looks for a newer version and, when installed with npm, installs it in the background.
- The row under the input says when an update is installed; restart to use it.
- `triton-code update` looks for a newer version now and installs it.
- `/release-notes` shows what is new in this version, as shown once at its first start.
- Turn the background install off with `TRITON_CODE_DISABLE_AUTOUPDATE=1` or `"autoUpdates": false` in `triton.json`.
- Shift+Return makes a new line; `/terminal-setup` sets it up in VS Code, Cursor and Windsurf.
- Ctrl+V attaches the picture on the clipboard as [Image #n]; a dragged or pasted image file is attached too.
- A line that starts with a path such as /Users/x/shot.png is a message, not an unknown command.
