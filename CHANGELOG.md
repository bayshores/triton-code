# Changes

Each version's section becomes its release notes on GitHub. Triton Code shows
the `- ` lines once, on the first start of that version, and `/release-notes`
shows them again.

## 0.7.0

- Triton Code updates itself: at each start it looks for a newer version and, when installed with npm, installs it in the background.
- The row under the input says when an update is installed; restart to use it.
- `triton-code update` looks for a newer version now and installs it.
- `/release-notes` shows what is new in this version, as shown once at its first start.
- Turn the background install off with `TRITON_CODE_DISABLE_AUTOUPDATE=1` or `"autoUpdates": false` in `triton.json`.
