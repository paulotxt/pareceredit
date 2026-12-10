// Builds the WebAssembly module of the subtitle engine (crates/ae-subtitles)
// and copies it to src/generated, where the preview imports it. The file is
// generated, never committed: the preview and the export run the same code
// (docs/adr/0014-decisoes-da-sprint-4.md).
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "../../..");
execFileSync(
  "cargo",
  ["build", "--quiet", "--release", "-p", "ae-subtitles", "--target", "wasm32-unknown-unknown"],
  { cwd: root, stdio: "inherit" },
);
const target = process.env.CARGO_TARGET_DIR ?? join(root, "target");
const built = join(target, "wasm32-unknown-unknown", "release", "ae_subtitles.wasm");
const generated = resolve(here, "../src/generated");
mkdirSync(generated, { recursive: true });
copyFileSync(built, join(generated, "ae_subtitles.wasm"));
