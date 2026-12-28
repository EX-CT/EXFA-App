// The page for EXFA Desktop: what is written, and what comes back from the app (played by the test).
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import type { Ctx } from "../fit.js";
import { show } from "../show.js";
import { call, callErr, connect, haveEngine, RIFTER_EFT } from "./helpers.js";

const noEngine = { ds: { resolve: (x: unknown) => ({ id: x === "web" ? 527 : 0 }) } } as unknown as Ctx;

/** The app: answers a new page once. */
function app(library: string, problems: string[]) {
  const seen: any[] = [];
  const timer = setInterval(() => {
    try {
      const page = JSON.parse(readFileSync(join(library, ".exfa", "show.json"), "utf8"));
      if (seen.some((p) => p.id === page.id)) return;
      writeFileSync(join(library, ".exfa", "shown.json"), JSON.stringify({ format: "exfa/shown@1", id: page.id, problems }));
      seen.push(page);
    } catch {
      // nothing there yet
    }
  }, 20);
  return { seen, stop: () => clearInterval(timer) };
}

test("mcp.show.answer: writes the page, resolves items and reports what the app says", async () => {
  const library = mkdtempSync(join(tmpdir(), "exfa-show-"));
  const desktop = app(library, ["第 2 块：不行"]);
  try {
    const r = await show(noEngine, library, {
      title: "T", fits: { mine: { id: "abc", name: "N" } },
      blocks: [{ type: "fit", fit: "mine" }, { type: "fleet", ships: [{ id: "a", fit: "mine" }], relations: [{ kind: "project", source: "a", targets: ["a"], items: ["web"] }] }],
    });
    assert.deepEqual([r.shown, r.problems], [true, ["第 2 块：不行"]]);
    const page = desktop.seen[0];
    assert.equal(page.format, "exfa/show@1");
    assert.deepEqual(page.fits.mine, { id: "abc", name: "N" });
    assert.deepEqual(page.blocks[1].relations[0].items, [527]);
  } finally {
    desktop.stop();
    rmSync(library, { recursive: true });
  }
});

test("mcp.show.closed: says so when the app does not answer; a fit needs exactly one source", async () => {
  const library = mkdtempSync(join(tmpdir(), "exfa-show-"));
  try {
    const r = await show(noEngine, library, { title: "T", blocks: [{ type: "text", text: "x" }] }, 150);
    assert.equal(r.shown, false);
    await assert.rejects(show(noEngine, library, { title: "T", fits: { a: {} }, blocks: [{ type: "fit", fit: "a" }] }, 0), (e: any) => e.path === "fits/a");
  } finally {
    rmSync(library, { recursive: true });
  }
});

test("mcp.show.tool: only there with a library folder; fits arrive as EFT", { skip: !haveEngine && "no engine / dataset" }, async () => {
  const library = mkdtempSync(join(tmpdir(), "exfa-show-"));
  const desktop = app(library, []);
  const [without, c] = await Promise.all([connect({ EXFA_LIBRARY: "" }), connect({ EXFA_LIBRARY: library })]);
  try {
    assert.ok(!(await without.listTools()).tools.some((t) => t.name === "show"));
    const r = await call(c, "show", { title: "T", fits: { a: { eft: RIFTER_EFT, name: "裂谷" } }, blocks: [{ type: "fit", fit: "a" }] });
    assert.equal(r.shown, true);
    assert.match(desktop.seen[0].fits.a.eft, /^\[Rifter, 裂谷\]/);
    assert.match(await callErr(c, "show", { title: "T", fits: { a: { eft: "[Nothing, x]" } }, blocks: [{ type: "fit", fit: "a" }] }), /fits\/a/);
  } finally {
    desktop.stop();
    await Promise.all([without.close(), c.close()]);
    rmSync(library, { recursive: true });
  }
});
