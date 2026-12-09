// Fails when a production npm dependency has a licence that is not
// compatible with commercial distribution (docs/DECISOES.md, answer 1).
import { execSync } from "node:child_process";

const ALLOWED = new Set([
  "MIT",
  "ISC",
  "Apache-2.0",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "0BSD",
  "OFL-1.1",
  "CC0-1.0",
  "Unlicense",
  "MIT OR Apache-2.0",
  "Apache-2.0 OR MIT",
]);

const raw = execSync("pnpm licenses list --prod --json", { encoding: "utf8" });
const byLicense = JSON.parse(raw);
const rejected = [];
let total = 0;
for (const [license, packages] of Object.entries(byLicense)) {
  total += packages.length;
  if (!ALLOWED.has(license)) {
    for (const pkg of packages) rejected.push(`${pkg.name}: ${license}`);
  }
}

if (rejected.length > 0) {
  console.error(`licences not allowed:\n  ${rejected.join("\n  ")}`);
  process.exit(1);
}
console.warn(`npm licences ok (${total} production packages)`);
