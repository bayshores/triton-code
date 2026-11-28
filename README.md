# Triton Code

> **Unofficial.** Not affiliated with or endorsed by UC San Diego, the TritonAI
> team, OpenAI or Anthropic.

A terminal coding agent for UC San Diego's TritonAI gateway, written in Rust. It
draws the screen and asks for approvals; the open-source
[Codex](https://github.com/openai/codex) engine, run as a child program, talks to
the model and runs the tools.

**Status: being built. Not usable yet.**

## Build

```sh
cargo test
cargo run
```

## License

MIT, see [LICENSE](LICENSE).
