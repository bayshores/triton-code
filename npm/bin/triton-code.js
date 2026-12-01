#!/usr/bin/env node
// Starts the Triton Code program built for this computer, and tells it where
// the Codex engine is that npm installed beside it.
"use strict";

const { spawnSync } = require("node:child_process");
const { existsSync } = require("node:fs");
const path = require("node:path");

const folder = `${process.platform}-${process.arch}`;
const name = process.platform === "win32" ? "triton-code.exe" : "triton-code";
const program = path.join(__dirname, "..", "vendor", folder, name);

if (!existsSync(program)) {
  console.error(`Triton Code has no program for this computer (${folder}).`);
  console.error("Build it from source instead: https://github.com/bayshores/triton-code#build-from-source");
  process.exit(1);
}

// TRITON_CODE_INSTALL tells the program it came from npm, so it may update itself.
const env = { ...process.env, TRITON_CODE_INSTALL: "npm" };
if (!env.TRITON_CODEX_BIN) {
  try {
    const codex = path.dirname(require.resolve("@openai/codex/package.json"));
    env.TRITON_CODEX_BIN = process.execPath;
    env.TRITON_CODEX_ENTRY = path.join(codex, "bin", "codex.js");
  } catch {
    // The engine is not beside this package; the program looks for `codex` itself.
  }
}

const result = spawnSync(program, process.argv.slice(2), { stdio: "inherit", env });
if (result.error) {
  console.error(`Cannot start ${program}: ${result.error.message}`);
  process.exit(1);
}
process.exit(result.status ?? 1);
