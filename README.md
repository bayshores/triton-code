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
| `triton-code -p "say hi"` | one turn, print the answer, exit |
| `triton-code --continue` | continue the most recent conversation in this folder |
| `triton-code --resume <id>` | continue a conversation by its id |
| `triton-code --mode <mode>` | start in a mode (see below) |
| `triton-code --model <name>` | use another gateway model (default `api-glm-5.3`) |
| `triton-code --plain` | plain lines, no live interface (also used when input is piped) |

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
| `!` | run a shell command yourself; the agent sees the output |
| `\` then `enter` | new line |
| `esc` | stop the turn; twice clears the input |
| `ctrl+o` | show everything in full: thinking, steps, results. `/` searches |
| `pgup` `pgdn` | scroll the conversation; the mouse wheel works too |
| click | open or close a step or a group of steps |
| drag | select text and copy it |
| `ctrl+c` twice, or `ctrl+d` | exit |

The interface takes the whole screen. `/tui default` keeps the conversation in
the terminal's own scrollback instead; `/tui fullscreen` switches back.

## MCP servers and plugins

An MCP server is a program, or an address on the web, that gives the agent
more tools. A plugin is a package of skills and MCP servers. A marketplace is
a folder or a Git repository that lists plugins.

| Command | What it does |
|---|---|
| `/mcp` | list the MCP servers and their tools |
| `/mcp add <name> <command> [arguments]` | add a program on this computer |
| `/mcp add <name> <https address>` | add a server on the web |
| `/mcp remove <name>` | remove one |
| `/plugins` | list the plugins; `/plugins <word>` looks for one by name |
| `/plugins market add <source>` | add a marketplace: a folder, `owner/repo`, or a Git address |
| `/plugins add <name>` | install a plugin |
| `/plugins remove <name>` | remove one |

- **Secrets stay in your environment.** `/mcp add docs --env DOCS_KEY node server.js`
  hands the program your variable `DOCS_KEY`; `--token-env NAME` before an
  address names the variable that holds its access token. Only the name is
  written down, never the value.
- **Tools ask first.** In `supervised` and `edits` mode a tool of an MCP
  server asks before it runs; you can allow it once, for the session, or for
  good. In `auto` and `full` mode it runs without asking you.
- **Both plugin formats load.** Marketplaces written for Codex
  (`.agents/plugins/marketplace.json`) and for Claude Code
  (`.claude-plugin/marketplace.json`) both work. From a plugin, its skills and
  its MCP servers are used.
- **Not built yet:** MCP servers that want a login in a browser. They are
  listed, but their tools are not there.

## Settings and files

| Variable | Meaning | Default |
|---|---|---|
| `TRITONAI_API_KEY` | your key | none; required |
| `TRITON_MODEL` | the model | `api-glm-5.3` |
| `TRITON_BASE_URL` | the gateway | `https://tritonai-api.ucsd.edu` |
| `TRITON_CODE_HOME` | where Triton Code keeps its files | `~/.triton-code` |
| `TRITON_CODEX_BIN` | the engine program | `codex`; the npm install sets it |

Triton Code keeps its files in `~/.triton-code`: `triton.json` (the saved mode,
model and view; `/config` explains each value), the inputs you typed, and
`codex/`, the engine's own folder with the saved conversations, the MCP
servers and the plugins. It does not read or change `~/.codex`.

The agent reads an `AGENTS.md` file in your project at the start of each
conversation; `/init` asks it to write one.

## Status, said plainly

- **Early.** Built and tried by one person on macOS. On Linux and Windows it
  is checked by automated tests only: they install it and start it.
- **Name and trident.** "Triton" and the trident are used without UC San
  Diego's permission. This is a personal project, not a university product.
- **Your data.** Everything the agent reads is sent to the TritonAI gateway.
  Follow UC San Diego's rules for it; never give it Protection Level 4 data.
- **The engine's interface is experimental.** Codex marks `codex app-server`
  as experimental, so a Codex update can break Triton Code. The tested version
  is named above.
- **Skills.** The engine also loads skills from `~/.agents/skills` if you have
  that folder; their names and descriptions are sent to the model.
- **Plugins are other people's programs.** A plugin's MCP servers run on your
  computer when a conversation starts. Install only what you trust. The engine
  also downloads OpenAI's public plugin catalog, which `/plugins` lists as
  `openai-api-curated`.
- **Auto mode.** A second model decides what may run. It can be wrong. Use
  `supervised` or `edits` for work you cannot undo.

## Develop

```sh
./check.sh
```

It runs the formatter, the linter with warnings as errors, and the tests. The
rules for changes are in [AGENTS.md](AGENTS.md).

## License

MIT, see [LICENSE](LICENSE). The Codex engine is a separate program under its
own Apache-2.0 license and is not part of this repository.
