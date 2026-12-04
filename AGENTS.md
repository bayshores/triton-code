# Working on Triton Code

Rules for anyone, person or agent, who changes this repository. `./check.sh`
enforces most of them; the build servers run it on macOS, Linux and Windows.

## Before you say a change is done

Run `./check.sh`. It runs `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`
and `cargo test`. All three must pass with no warning.

## Rules

1. **Tests first.** Write the test, see it fail, then write the code.
2. **Every source module has a test module.** `src/x.rs` goes with
   `tests/suite/x.rs` and a `mod x;` line in `tests/suite/main.rs`.
3. **Functions are at most 30 lines.** Split them; do not silence the lint.
4. **No shortcuts in `src/`:** no `unwrap()`, no `#[allow(...)]`, no `todo!`,
   no `dbg!`, no leftover notes to do something later. Handle the case, or use
   `expect("why this cannot fail")`.
5. **A doc comment on every public item**, saying what it is for.
6. **Two libraries only** (`crossterm`, `serde_json`). A new one needs a reason
   in the commit message and a change to the test that lists them.
7. **No `unsafe`.** The compiler refuses it.
8. **Nothing private:** no key or token, no real home folder path, no email
   address. The API key is read from the environment and never written to a file.
9. **Own look.** Symbols and wording are Triton Code's own (`src/look.rs`);
   do not copy another product's.
10. **Measure, do not assume.** How the engine or the gateway behaves is
    checked by running it. Recorded engine messages are in `tests/fixtures`.

## Layout

- `src/` the program. `src/main.rs` starts it; everything else is the library.
- `tests/suite/` every test, one file per source module. `house.rs` checks these rules.
- `npm/` the npm package: the start script and the script that assembles it.
- `.github/workflows/` the checks on every push, and the release on a version tag.

## Releasing

1. Set `version` in `Cargo.toml` (use strict semver patch ordering — after `0.8.21`, the next version must be `0.8.22` or higher, never `0.8.3`, or auto-updates treat it as older).
2. Add a `## <version>` section with `- ` bullet lines to `CHANGELOG.md` and run `./check.sh` (which also updates `Cargo.lock`).
3. Commit, then `git tag v<version>` and push the tag.
4. The Release workflow verifies the tag, changelog, and `./check.sh`, builds for six kinds of computer, and publishes the npm package file.
