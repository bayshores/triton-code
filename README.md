# Triton Code

> **Unofficial.** Not affiliated with or endorsed by UC San Diego, the TritonAI
> team, OpenAI or Anthropic.

A terminal coding agent for UC San Diego's TritonAI gateway, written in Rust.
You type what you want done in a project folder; the agent reads files, runs
commands and edits code, and asks you before it does anything the current mode
does not allow.

Triton Code draws the screen and asks the questions. The open-source
[Codex](https://github.com/openai/codex) engine (Apache-2.0), run as a child
program, talks to the model and runs the tools.

## Install

You need [Node.js](https://nodejs.org) 18 or newer. It works on macOS, Linux
and Windows.

```sh
npm install -g https://github.com/bayshores/triton-code/releases/latest/download/triton-code.tgz
```

This installs the `triton-code` command and, beside it, the Codex engine it was
tested with (`codex-cli 0.169.0`). A Codex you already have is not touched.

### Updates

Installed this way, Triton Code keeps itself up to date. At each start it looks
for a newer release (at most every ten minutes, and once an hour while it runs)
and installs it in the background while you work. The row under the input shows
each step: `checking for updates…`, `installing 0.8.1…`, then
`updated to 0.8.1 · restart to use it`. The next start runs the new version and
shows what is new in it once. `/release-notes` shows that again.

- `/update` looks now and installs a newer version, if there is one, and says each
  step in the conversation. It installs even when automatic updates are off.
- `/status` shows the running version, what the last look found and when, and how
  updates come.
- `triton-code update` does the same as `/update` from a shell (on macOS and
  Linux it installs; on Windows it prints the `npm install -g` command to run).
- To turn the background install off, set `TRITON_CODE_DISABLE_AUTOUPDATE=1` or
  put `"autoUpdates": false` in `~/.triton-code/triton.json`. Triton Code then
  only says when a newer version is out.
- On Windows a running program cannot be replaced, so Triton Code (including
  `triton-code update`) only tells you when a newer version is out: close
  Triton Code, then run the `npm install -g` command from [Install](#install).
- What npm printed during the last install is in `~/.triton-code/update.log`.

## Your key

Triton Code needs a TritonAI API key from UC San Diego in the environment
variable `TRITONAI_API_KEY`. It reads the key from the environment and never
writes it to a file.

| System | Set the key |
|---|---|
| macOS, Linux | add `export TRITONAI_API_KEY="..."` to `~/.zshrc` or `~/.bashrc`, then open a new terminal |
| Windows | run `setx TRITONAI_API_KEY "..."`, then open a new terminal window |

## Run

```sh
cd your-project
triton-code
```

## Build from source

You need Rust 1.85 or newer and the `codex` program (`codex-cli 0.169.0`) on
your `PATH`.

```sh
git clone https://github.com/bayshores/triton-code
cd triton-code
cargo build --release
./target/release/triton-code
```

Other ways to start:

| Command | What it does |
|---|---|
| `triton-code -C <dir>` | work in `<dir>` |
| `triton-code -p "say hi"` | one turn, print the answer, exit (defaults to `supervised` mode unless `--mode` is given) |
| `triton-code -p "say hi" --output-format json` | the same, printed as one JSON object at the end: `result` (the last answer), `status`, `duration_ms`, `tokens`, `thread_id`, `refused` (actions that needed approval) |
| `triton-code -p "say hi" --output-format stream-json` | each engine notice as one JSON line as it arrives, then that same object |
| `triton-code --continue` | continue the most recent conversation in this folder |
| `triton-code --resume <id>` | continue a conversation by its id |
| `triton-code --mode <mode>` | start in a mode (see below) |
| `triton-code --model <name>` | use another gateway model (default `api-deepseek-4.1-flash`) |
| `triton-code --plain` | plain lines, no live interface (also used when input is piped) |
| `triton-code --add-dir <dir>` | let the agent also work in `<dir>`; give it again for more folders |

## Modes

`shift+tab` switches between auto, supervised, edits and plan. `/mode full`
switches to full.

| Mode | What asks first |
|---|---|
| `supervised` | the agent may read; a change, or a command that changes something, asks first |
| `edits` | changes and commands inside this folder run without a question; the network and other folders ask |
| `auto` (default) | like edits, but a reviewer model answers the questions instead of you |
| `plan` | the agent reads and writes a plan; nothing is changed until you approve it |
| `full` | nothing asks, and nothing is fenced in |

## Keys

| Key | What it does |
|---|---|
| `/` | list the commands (`/help` shows all of them) |
| `$` | list the installed skills |
| `@` | name a file; `tab` fills it in |
| `↑` `↓` | walk through what you sent before |
| `ctrl+r` | search what you sent before: type to narrow it, `ctrl+r` again for an older match, `enter` or `tab` puts it in the input, `esc` leaves |
| `ctrl+g` | write the message in your own text editor (`$VISUAL`, else `$EDITOR`, else `vi`; `notepad` on Windows). Save and close it to come back |
| `!` | run a shell command yourself; the agent sees the output |
| `\` then `enter` | new line |
| `↓` then `enter`, or click a name | open a helper's or teammate's chat; see [Talking to an agent](#talking-to-an-agent) |
| `esc` | stop what is working, teammates too; twice clears the input, or on an empty input goes back to an earlier message. In an agent's chat: go back |
| `ctrl+o` | show everything in full: thinking, steps, results. `/` searches |
| `pgup` `pgdn` | scroll the conversation; the mouse wheel works too |
| click | open or close a step or a group of steps |
| drag | select text and copy it |
| `ctrl+c` | clear what is typed; else stop what is working; else press it again to exit |
| `ctrl+d` | exit |

The interface takes the whole screen. `/tui default` keeps the conversation in
the terminal's own scrollback instead; `/tui fullscreen` switches back.

### Vim keys

`/vim` turns vim keys for the input on, and `/vim` again turns them off. The
choice is saved in `triton.json` (`"editorMode": "vim"`). The row under the
input then shows `INSERT` or `NORMAL`.

- In insert mode you type as usual; `esc` goes to normal mode.
- In normal mode: `h` `l` `0` `$` `w` `b` `e` move, `j` `k` walk through what
  you sent before, `x` `dd` `dw` `D` delete, `cc` `cw` `C` change, `i` `a` `I` `A`
  `o` `O` start typing, `u` takes back the last change, and `enter` sends.
- In normal mode `esc` does what it always does: it stops a turn, and twice
  clears the input or goes back to an earlier message.

## Background commands

`/bg <command>` runs a shell command in the background, for example a dev
server or a long test run, and the input stays free. It runs in the working
folder, under the same sandbox as the agent's commands in the current mode.
The row under the input says how many run.

| Command | What it does |
|---|---|
| `/bg <command>` | start one |
| `/bg` | list them: number, command, running or exit code, last line of output |
| `/bg show <n>` | print its output (the last 200 lines) |
| `/bg stop <n>` | end it |

When one ends, a line says so with its exit code. The next message you send
carries the output of the commands that ended since your last message (the
last 50 lines of each), so the agent can use it. They all end when Triton Code
exits.

## Notifications

When a turn that ran 10 seconds or more ends, or a question waits for your
answer, Triton Code tells the terminal: a desktop notification (in terminals
that show one, such as iTerm2, WezTerm, Ghostty and kitty) and the bell. When the
terminal reports that its window has focus, nothing is sent. `/notify on`,
`/notify bell` (the bell only) or `/notify off` changes it; the choice is kept
as `"notify"` in `triton.json`.

## Status line

Set `"statusLine"` in `triton.json` to a shell command, and the first line it
prints is shown in the row under the input, colors kept:

```json
{ "statusLine": "echo \"$(git rev-parse --short HEAD 2>/dev/null)\"" }
```

It runs in the working folder after each turn, and at most once every few
seconds. It reads a JSON object on its input: `model`, `mode`, `cwd`,
`context_percent`, `turn_tokens`, `git_branch`, `thread_id`, `version`. When it
fails or takes longer than 2 seconds, nothing is shown. `/statusline` shows the
setting.

## Pictures and models

Some models of the gateway cannot read a picture that the agent opens with its
picture tool; the request fails, and every later one too. When that happens,
Triton Code asks whether to go on in a copy of the conversation that ends just
before your message, which comes back to the input. The model is then listed
under `"noToolPictures"` in `triton.json`, and its picture tool stays off.
Pictures you attach yourself (`ctrl+v`, a dragged file) still go with your message.

## Going back

`esc` twice on an empty input, or `/rewind`, lists your messages, newest first.
Pick one, then pick what goes back to just before it:

- **Conversation and code**: the later turns are removed, the files the agent
  changed since are put back, and your message returns to the input.
- **Conversation only**: the files stay as they are now.
- **Code only**: the conversation stays.

Only the agent's own file edits are put back. What a shell command changed, and
edits made outside Triton Code, stay. In a resumed conversation the turns from
before the resume go back without their files.

## Conversations

| You type | What happens |
| --- | --- |
| `/rename <name>` | give this conversation a name; `/resume` lists it by that name, and `/status` shows it |
| `/fork` | go on in a copy of this conversation; the original stays as it was, and `/resume <id>` goes back to it |
| `/review` | the agent reviews the uncommitted changes and lists what it found, most important first |
| `/review <what>` | the agent reviews what you name, for example `/review the parser, for typos` |
| `/add-dir <folder>` | let the agent also work in another folder, from the next message on; `/add-dir` lists them |

`/fork` and `/review` work between turns; `esc` stops a review like a turn. An
added folder can be written without a question in the `edits` and `auto` modes;
in `supervised` mode a change there asks first, like any change.

## Questions

When a choice is yours to make, the agent can ask, in every mode: up to four
questions, each with two to four choices and a line that explains each one.

- `↑` `↓` choose and `enter` picks. Where several can be picked, `space` ticks
  them and `Done` confirms.
- The last row, **Type your own answer**, sends your words instead.
- A choice with a drawing or code shows it under the list.
- With several questions, `←` `→` move between them; **Send answers** sends.
- `esc` does not answer: the agent stops.
- If you are typing when a question appears, your letters stay in the message
  box, and nothing is answered until you press `↑` or `↓`.
- With `--plain`, type the number, numbers with commas, or your own words.
- With `-p` or piped input the agent cannot ask. Helpers and teammates cannot
  ask either. A conversation saved by an earlier version gets this after
  `/clear`.

## Models and effort

The default model is `api-deepseek-4.1-flash`. `/model` lists the models of the
gateway and `/model <name>` switches.

Effort is how long a model thinks before it answers. `/effort` shows the choice
and what your model takes; `/effort low`, `/effort high` and `/effort default`
change it. `default` sends nothing. The choice is saved, shown under the input,
and used by `-p` too. A saved choice is sent only to a model that takes it.

| Model | Effort levels | What was measured (2026-11-28) |
|---|---|---|
| `api-deepseek-4.1-flash` | `low`, `high` | `low` thinks less than `high`; the gateway refuses `medium` and `max` |
| `api-glm-5.3-flash` | `low`, `high` | `default` thinks far longer than `high` |
| `api-glm-5.3` | `low`, `high` | not in the gateway's model list |
| `api-muse-glimmer-30b` | none | the setting changes nothing |

Another model gets no effort level.

## Helper agents

A helper agent does one task in a conversation of its own and reports back.
`general` is built in; your plugins can bring more. `/agents` lists them and the
model and effort each would use.

- **You start one** with `/agent <name> <task>`. Its report is shown, and it
  reaches the agent with your next message, marked as a tool's result.
- **The agent starts one** when it finds it useful, or when you ask: "have a
  general helper on GLM Flash, low effort, count the test files".
- **Model and effort.** A helper uses what the agent asks for. Without that, it
  uses the `model` and `effort` lines of its plugin file, where the model is
  DeepSeek, GLM Flash or Muse by its full name (`sonnet` or `inherit` mean your
  model); else your model. Your effort goes only to a helper on your model. The
  agent can give a helper one of those three models, or yours.
- **While it works** it shows as one step with its model, counting what it does.
  It works in the same folder and the same mode, and a question it has for you
  names it. `esc` stops it. At most three helpers and teammates work at once; a
  helper cannot start helpers. `/usage` counts their tokens on a line of its
  own.
- **Permission.** A task the agent writes goes into the helper's instructions,
  not into a message from you, so auto mode's reviewer does not take it for
  your permission.
- With `-p` (one turn, then exit) there are no helper agents.

## Talking to an agent

Once there is a helper or a teammate, a row above the input names every agent
and what it is doing:

```text
  [main]   ada: working   bo: idle   general: done   ↓ choose
```

- **Open one.** Click its name, or press `↓`, choose with `←` `→` and press
  `enter`. `/team <name>` does it too. The chat on screen is in brackets.
- **Write to it.** In its chat, what you type goes to that agent, also after a
  helper has finished its task. Each chat keeps its own unsent text.
- **Go back.** `esc` goes back to your conversation and stops nothing. `ctrl+c`
  clears what is typed, or stops only that agent.
- **Commands.** A `/` command or a `!` line typed there runs in your own
  conversation. `/copy` and `/export` act on the chat you are in.
- **What your agent hears.** Work it handed out still reports by itself. What
  you say to an agent that is idle or done reaches your agent with your next
  message.
- With `/tui default`, an agent's chat takes the whole screen until you go back.
- `/clear`, `/resume` to another conversation and quitting end every agent.

## Teams

A team is your conversation, called the **lead**, and up to three teammates. A
teammate is another agent with a conversation of its own. It stays open, works
at the same time as the lead, and sends messages. Ask for one in plain words:
"start a teammate called ada to check the tests, and one called bo to read the
docs".

| You type | What happens |
|---|---|
| `/team` | list the teammates: model, state, steps and tokens |
| `/team <name>` | open its chat; `esc` goes back (with `--plain` it is printed) |
| `/tell <name> <message>` | write to it, or to a helper, from your conversation |
| `/team stop <name>` | end it |
| `esc` | stop all work now; teammates stay, and their messages wait until you write |

- **Messages.** Teammates write to each other and to the lead. You see each one
  as a row such as `ada → lead: ...`. When a teammate finishes, the lead gets its
  answer or its error.
- **Permission.** A message from an agent arrives as a tool's result, never as
  your words, so it approves nothing. What you type to a teammate, in its chat
  or with `/tell`, is your own words; see
  [Talking to an agent](#talking-to-an-agent) for when the lead hears of it.
- **Mode, folder and model.** Teammates work in the same folder and the same
  mode as you, and a question one has for you carries its name. You can ask for
  a model, an effort level or a helper agent's instructions for each.
- **Limits.** Three teammates. Three helpers and teammates work at once; the
  rest wait. After 20 turns that team messages started without a message from
  you, the messages wait. With `-p` or piped input there are no teams.
- **The end.** `/clear`, going to another conversation with `/resume`, and
  quitting end the team. Teammates are not saved. A conversation saved by an
  earlier version cannot start a team; `/clear` starts one that can.
- **Cost.** Each teammate is a whole conversation, so a team uses much more
  gateway credit. `/usage` counts teammates on a line of its own.
- **Not built:** a shared to-do list, split panes, teammates inside teammates,
  bringing teammates back after quitting, hooks for teams, a mode per teammate.

## MCP servers, plugins and hooks

An MCP server is a program, or an address on the web, that gives the agent
more tools. A plugin is a package of skills, MCP servers, hooks, slash
commands and helper agents. A hook is a command that a plugin runs by itself
at a certain moment, for example each time you send a message. A marketplace is
a folder or a Git repository that lists plugins.

| Command | What it does |
|---|---|
| `/mcp` | list the MCP servers and their tools |
| `/mcp add <name> <command> [arguments]` | add a program on this computer |
| `/mcp add <name> <https address>` | add a server on the web |
| `/mcp remove <name>` | remove one |
| `/mcp login <name>` | log in to a server on the web, in your browser |
| `/mcp logout <name>` | forget that login |
| `/plugins` | list the plugins; `/plugins <word>` looks for one by name |
| `/plugins market add <source>` | add a marketplace: a folder, `owner/repo`, or a Git address |
| `/plugins add <name>` | install a plugin |
| `/plugins remove <name>` | remove one |
| `/hooks` | list the hooks, each with its number |
| `/hooks trust <number>` | let a hook run |
| `/hooks untrust <number>` | stop it again |
| `/agents` | list the helper agents |
| `/agent <name> <task>` | run a helper agent on one task |

- **Secrets stay in your environment.** `/mcp add docs --env DOCS_KEY node server.js`
  hands the program your variable `DOCS_KEY`; `--token-env NAME` before an
  address names the variable that holds its access token. Only the name is
  written down, never the value.
- **Login in a browser.** A server on the web that wants a login is listed
  with `needs a login`. `/mcp login <name>` opens your browser (or the program
  named in `BROWSER`) and prints the address too. The server's login token is
  kept in `~/.triton-code/codex/.credentials.json` (on macOS, where this was
  measured, readable by you only), and not in the system keychain. `/mcp logout <name>` deletes it. Your TritonAI
  key is still never written anywhere.
- **Tools ask first.** In `supervised`, `edits` and `plan` mode a tool of an
  MCP server asks before it runs; you can allow it once, for the session, or
  for good. In `auto` and `full` mode it runs without asking you.
- **A server can ask you something.** It can send a form, which is asked one
  field at a time, or ask to open a web address, which is opened only when you
  say yes and only when it starts with `http://` or `https://`. `esc` cancels.
  In `full` mode the engine declines these itself and you are not asked.
- **Hooks run only when you trust them.** A new hook does not run. `/hooks`
  shows its command; read it, then `/hooks trust <number>`. A change counts
  for conversations started afterwards (`/clear` starts one). A hook that
  changed after you trusted it stops until you trust it again.
- **Both plugin formats load.** Marketplaces written for Codex
  (`.agents/plugins/marketplace.json`) and for Claude Code
  (`.claude-plugin/marketplace.json`) both work.
- **A plugin's slash commands work.** A file in a plugin's `commands/` folder
  becomes a command: `commands/commit.md` is `/commit`. It is listed when you
  type `/` and in `/help`, with its plugin's name. When two plugins, or a
  plugin and Triton Code, use the same name, type `/plugin:name`. The file's
  text is sent to the agent, with what you typed after the command put in
  where the file says `$ARGUMENTS` (or `$1` to `$9`), or added at the end.
- **A command's shell lines are not run behind your back.** Where a command
  file has a shell command written as `` !`git status` ``, the agent is told to
  run it first. It does so under the rules of the mode you are in, so in
  `supervised` mode a command that changes something asks first.
- **A plugin's helper agents work.** A file in a plugin's `agents/` folder is
  a helper agent; see [Helper agents](#helper-agents).
- **Not carried over from a plugin's files.** A command's `allowed-tools` and
  `model` lines and a helper agent's `tools` line: the mode and `/model` decide
  instead. A file named with `@` in a command is not put in; the agent reads it
  itself. With `-p` (one turn, then exit) a plugin's commands are not
  available.

## Settings and files

| Variable | Meaning | Default |
|---|---|---|
| `TRITONAI_API_KEY` | your key | none; required |
| `TRITON_MODEL` | the model | `api-deepseek-4.1-flash` |
| `TRITON_BASE_URL` | the gateway | `https://tritonai-api.ucsd.edu` |
| `TRITON_CODE_HOME` | where Triton Code keeps its files | `~/.triton-code` |
| `TRITON_CODEX_BIN` | the engine program | `codex`; the npm install sets it |
| `TRITON_CODE_DISABLE_AUTOUPDATE` | `1` turns the background install off | not set |

Triton Code keeps its files in `~/.triton-code`: `triton.json` (the saved mode,
model, effort, view, notifications and status line; `/config` explains each value), the inputs you typed, and
`codex/`, the engine's own folder with the saved conversations, the MCP
servers, their logins, the plugins and the trusted hooks. It does not read or
change `~/.codex`.

The agent reads an `AGENTS.md` file in your project at the start of each
conversation; `/init` asks it to write one.

## Status, said plainly

- **Early.** Built and tried by one person on macOS. On Linux and Windows it
  is checked by automated tests only: they install it and start it.
- **Name and trident.** "Triton" and the trident are used without UC San
  Diego's permission. This is a personal project, not a university product.
- **Your data.** Everything the agent reads is sent to the TritonAI gateway.
  Follow UC San Diego's rules for it; never give it Protection Level 4 data.
- **Codex updates do not reach it.** Installed with npm, Triton Code brings
  its own Codex engine (`codex-cli 0.169.0`) and uses only that one, so
  updating your own Codex changes nothing. A newer engine arrives only with a
  new Triton Code release, after it was tested. Built from source, it uses the
  `codex` on your `PATH`; when that is another version, it says so in one line
  at the start, and `/status` shows the engine's version.
- **Skills.** The engine also loads skills from `~/.agents/skills` if you have
  that folder; their names and descriptions are sent to the model.
- **Plugins are other people's programs.** A plugin's MCP servers run on your
  computer when a conversation starts, and a hook you trusted runs without
  asking. Install only what you trust. The engine
  also downloads OpenAI's public plugin catalog, which `/plugins` lists as
  `openai-api-curated`.
- **Auto mode.** A second model decides what may run. It can be wrong.
- **Files in your folder.** In `auto` and `edits` mode the agent and its
  teammates change files there without asking, and a model can overwrite a file
  you did not mean it to touch. For work you cannot undo, use `supervised` or
  keep the folder in Git.

## Develop

```sh
./check.sh
```

It runs the formatter, the linter with warnings as errors, and the tests. The
rules for changes are in [AGENTS.md](AGENTS.md).

## License

MIT, see [LICENSE](LICENSE). The Codex engine is a separate program under its
own Apache-2.0 license and is not part of this repository.
