// Copies the built @exfa/format into dist/vendor/format (imported as "#format"). The MCP is released as one tarball that
// installs without git or a build step, so it carries this dependency instead of asking npm to fetch it.
import { copyFileSync, mkdirSync, readdirSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const from = dirname(fileURLToPath(import.meta.resolve("@exfa/format")));
const to = join(dirname(fileURLToPath(import.meta.url)), "..", "dist", "vendor", "format");
rmSync(to, { recursive: true, force: true });
mkdirSync(to, { recursive: true });
for (const f of readdirSync(from)) if (/\.(js|d\.ts)$/.test(f)) copyFileSync(join(from, f), join(to, f));
copyFileSync(join(from, "..", "..", "LICENSE"), join(to, "LICENSE"));
