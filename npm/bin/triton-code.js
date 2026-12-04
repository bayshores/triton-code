#!/usr/bin/env node
// Starts the Triton Code program built for this computer, and tells it where
// the Codex engine is that npm installed beside it.
"use strict";

const { spawn } = require("node:child_process");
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

const dropEnvVar = (env, target) => {
  const upper = target.toUpperCase();
  for (const key of Object.keys(env)) {
    if (key.toUpperCase() === upper) {
      delete env[key];
    }
  }
};

// TRITON_CODE_INSTALL tells the program it came from npm, so it may update itself.
const env = { ...process.env };
dropEnvVar(env, "TRITON_CODE_INSTALL");
env.TRITON_CODE_INSTALL = "npm";

const hasCodexBinary = (codex) => {
  try {
    require.resolve(`@openai/codex-${folder}/package.json`, { paths: [codex] });
    return true;
  } catch {
    return existsSync(path.join(codex, "vendor"));
  }
};

// Read from process.env directly so lookup stays case-insensitive on Windows.
const customBin = (process.env.TRITON_CODEX_BIN || "").trim();
if (!customBin) {
  dropEnvVar(env, "TRITON_CODEX_BIN");
  dropEnvVar(env, "TRITON_CODEX_ENTRY");
  try {
    const codex = path.dirname(require.resolve("@openai/codex/package.json"));
    const entry = path.join(codex, "bin", "codex.js");
    if (existsSync(entry) && hasCodexBinary(codex)) {
      env.TRITON_CODEX_BIN = process.execPath;
      env.TRITON_CODEX_ENTRY = entry;
    }
  } catch {
    // The engine is not beside this package; the program looks for `codex` itself.
  }
} else if (!/^node(\.exe)?$/i.test(path.basename(customBin))) {
  // Drop an inherited npm codex.js entry when the user points TRITON_CODEX_BIN at their own binary.
  dropEnvVar(env, "TRITON_CODEX_ENTRY");
}

const child = spawn(program, process.argv.slice(2), { stdio: "inherit", env });

// Let the child handle Ctrl+C cleanly; forward termination signals so it is never orphaned.
const ignoreSigint = () => {};
const onSigterm = () => forward("SIGTERM");
const onSighup = () => forward("SIGHUP");
const forward = (signal) => {
  if (child.pid && !child.killed) {
    try {
      child.kill(signal);
    } catch {
      // The child already exited.
    }
  }
};
process.on("SIGINT", ignoreSigint);
process.on("SIGTERM", onSigterm);
process.on("SIGHUP", onSighup);

const detachSignals = () => {
  process.removeListener("SIGINT", ignoreSigint);
  process.removeListener("SIGTERM", onSigterm);
  process.removeListener("SIGHUP", onSighup);
};

child.on("error", (error) => {
  detachSignals();
  console.error(`Cannot start ${program}: ${error.message}`);
  process.exit(1);
});

child.on("exit", (code, signal) => {
  detachSignals();
  if (signal) {
    try {
      process.kill(process.pid, signal);
    } catch {
      process.exit(1);
    }
    return;
  }
  process.exit(code ?? 1);
});
