// Puts the npm package together in npm/out: the start script, the programs
// built for each kind of computer, the README and the license.
//
//   node npm/pack.mjs <folder with built programs>
//
// The folder holds one folder per computer kind, named like Node names them
// (darwin-arm64, linux-x64, win32-x64, ...), each with the program inside.
// The version comes from Cargo.toml.
import { chmodSync, cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.join(here, "..");
const built = process.argv[2];
if (!built || !existsSync(built)) {
  console.error("usage: node npm/pack.mjs <folder with built programs>");
  process.exit(1);
}

const version = /^version = "([^"]+)"/m.exec(readFileSync(path.join(root, "Cargo.toml"), "utf8"))[1];
const out = path.join(here, "out");
rmSync(out, { recursive: true, force: true });
mkdirSync(path.join(out, "vendor"), { recursive: true });

cpSync(path.join(here, "bin"), path.join(out, "bin"), { recursive: true });
chmodSync(path.join(out, "bin", "triton-code.js"), 0o755);
cpSync(path.join(root, "README.md"), path.join(out, "README.md"));
cpSync(path.join(root, "LICENSE"), path.join(out, "LICENSE"));

const kinds = readdirSync(built).filter((kind) => /^(darwin|linux|win32)-(arm64|x64)$/.test(kind));
for (const kind of kinds) {
  const name = kind.startsWith("win32") ? "triton-code.exe" : "triton-code";
  mkdirSync(path.join(out, "vendor", kind));
  cpSync(path.join(built, kind, name), path.join(out, "vendor", kind, name));
  chmodSync(path.join(out, "vendor", kind, name), 0o755);
}
if (kinds.length === 0) {
  console.error(`no programs found in ${built}`);
  process.exit(1);
}

const manifest = JSON.parse(readFileSync(path.join(here, "package.json"), "utf8"));
manifest.version = version;
writeFileSync(path.join(out, "package.json"), `${JSON.stringify(manifest, null, 2)}\n`);
console.log(`triton-code ${version} for ${kinds.join(", ")} is in ${out}`);
