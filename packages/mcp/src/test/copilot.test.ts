// MCP co-pilot: `EXFA_LIBRARY` names a library folder; the desktop app is played by this file.
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { Copilot, describe } from "../copilot.js";
import type { Ctx } from "../fit.js";
import { connect, haveEngine } from "./helpers.js";

const items: Record<string, number> = { web: 527, gun: 2889, ammo: 21898 };
const ctx = { ds: { resolve: (x: string | number) => ({ id: typeof x === "number" ? x : items[x] }) } } as unknown as Ctx;

/** The app: takes every call, and lets the test change what it says. */
function app(problem?: string) {
  const library = mkdtempSync(join(tmpdir(), "exfa-copilot-"));
  mkdirSync(join(library, ".exfa"));
  const seen: any[] = [];
  const say: any = { messages: [], done: null };
  const write = () => {
    const doc = seen.at(-1);
    writeFileSync(join(library, ".exfa", "desktop.json"), JSON.stringify({
      format: "exfa/desktop@1", pid: process.pid, fit: { id: "a", name: "Mine", ship: "Rifter", variant: "v", variant_name: "Budget" }, fits: [{ id: "a", name: "Mine", variants: [{ id: "v", name: "Budget" }] }, { id: "b", name: "Twin" }, { id: "c", name: "Twin" }], collections: [],
      problem: problem && doc ? { call: doc.id, text: problem } : null,
      copilot: doc && !problem ? { session: doc.session, call: doc.id, original: { numbers: { dps: 1 }, problems: [] }, options: doc.options.map((o: any) => ({ ...o, numbers: { dps: 2 }, problems: ["too much CPU"] })), failed: [], showing: "A", ...say } : null,
    }));
  };
  write();
  const timer = setInterval(() => {
    try {
      const doc = JSON.parse(readFileSync(join(library, ".exfa", "copilot.json"), "utf8"));
      if (seen.at(-1)?.id !== doc.id) seen.push(doc);
      write();
    } catch {
      // nothing there yet
    }
  }, 20);
  return { library, seen, say, stop: () => { clearInterval(timer); rmSync(library, { recursive: true }); } };
}

const options = [{ key: "A", name: "More guns" }];

test("mcp.copilot.steps: go on in one session, with items as type ids", async () => {
  const desktop = app();
  const own = new Copilot(ctx, desktop.library);
  try {
    await assert.rejects(own.step({ steps: [] }), /goal/);
    const r = await own.step({ goal: "G", options, steps: [{ option: "A", text: "t", changes: [{ op: "swap", out: "web", into: "gun" }, { op: "load", item: "gun", charge: null }] }] });
    assert.deepEqual([r.original.numbers.dps, r.options[0].numbers.dps, r.done], [1, 2, null]);
    assert.match(describe(r), /A \(More guns\): dps 2 — PROBLEMS: too much CPU/);
    desktop.say.messages = ["cheaper please"];
    await own.step({ options: [{ key: "B", name: "Cheap", from: "A" }], steps: [{ option: "B", text: "u", changes: [{ op: "add", item: "web", charge: "ammo" }] }] });
    const [first, last] = [desktop.seen[0], desktop.seen.at(-1)];
    assert.equal(first.session, last.session);
    assert.deepEqual([last.fit, last.goal, last.options.length, last.steps.length], ["a", "G", 2, 2]);
    assert.deepEqual(last.steps[0].changes, [{ op: "swap", out: 527, into: 2889 }, { op: "load", item: 2889, charge: null }]);
    assert.deepEqual(last.steps[1].changes, [{ op: "add", item: 527, charge: 21898 }]);
  } finally {
    desktop.stop();
  }
});

test("mcp.copilot.ask: waits for a choice or a message, and tells each message once", async () => {
  const desktop = app();
  const own = new Copilot(ctx, desktop.library);
  try {
    await assert.rejects(own.ask({ text: "?" }), /copilot_step first/);
    await own.step({ goal: "G", options });
    await assert.rejects(own.ask({ text: "?", best: "Z" }), /no option Z/);
    const waiting = await own.ask({ text: "?", best: "A", wait_s: 0.3 });
    assert.deepEqual([waiting.waiting, desktop.seen.at(-1).ask], [true, { text: "?", best: "A" }]);
    setTimeout(() => { desktop.say.messages = ["cheaper please"]; }, 100);
    assert.deepEqual((await own.ask({ text: "?", best: "A" })).messages, ["cheaper please"]);
    setTimeout(() => { desktop.say.done = { what: "kept", option: "A" }; }, 100);
    const r = await own.ask({ text: "?", best: "A" });
    assert.deepEqual([r.waiting, r.messages, r.done], [false, [], { what: "kept", option: "A" }]);
    // the session is over: more steps get the same answer, a new goal begins another
    const calls = desktop.seen.length;
    assert.equal((await own.step({ steps: [] })).done.option, "A");
    assert.equal(desktop.seen.length, calls);
    desktop.say.done = null;
    await own.step({ goal: "H", ship: 587, restart: true });
    assert.deepEqual([desktop.seen.at(-1).ship, desktop.seen.at(-1).fit, desktop.seen.at(-1).session === desktop.seen[0].session], [587, undefined, false]);
  } finally {
    desktop.stop();
  }
});

test("mcp.copilot.variants: what the user has open, or the one that is named; a fit by name is its main", async () => {
  const desktop = app();
  try {
    const begun = async (input: { fit?: string; variant?: string }) => {
      await new Copilot(ctx, desktop.library).step({ goal: "G", ...input });
      return [desktop.seen.at(-1).fit, desktop.seen.at(-1).variant];
    };
    assert.deepEqual([await begun({}), await begun({ fit: "Mine" }), await begun({ fit: "a", variant: "Budget" })], [["a", "v"], ["a", undefined], ["a", "v"]]);
    await assert.rejects(begun({ fit: "b", variant: "Budget" }), /no variant Budget/);
  } finally {
    desktop.stop();
  }
});

test("mcp.copilot.problems: no app, no such fit, or the app cannot read it", async () => {
  const empty = mkdtempSync(join(tmpdir(), "exfa-copilot-"));
  const [desktop, refusing] = [app(), app("no such thing")];
  try {
    await assert.rejects(new Copilot(ctx, empty).step({ goal: "G" }), /not running/);
    const own = new Copilot(ctx, desktop.library);
    await assert.rejects(own.step({ goal: "G", fit: "nobody" }), /no fit nobody/);
    await assert.rejects(own.step({ goal: "G", fit: "Twin" }), /2 fits/);
    await assert.rejects(new Copilot(ctx, refusing.library).step({ goal: "G" }), /no such thing/);
  } finally {
    for (const own of [desktop, refusing]) own.stop();
    rmSync(empty, { recursive: true });
  }
});

test("mcp.copilot.tools: only there with a library folder", { skip: !haveEngine && "no engine / dataset" }, async () => {
  const library = mkdtempSync(join(tmpdir(), "exfa-copilot-"));
  const [without, c] = await Promise.all([connect({ EXFA_LIBRARY: "" }), connect({ EXFA_LIBRARY: library })]);
  try {
    const names = async (x: typeof c) => (await x.listTools()).tools.map((t) => t.name).filter((n) => /^(copilot|desktop)_/.test(n)).sort();
    assert.deepEqual([await names(without), await names(c)], [[], ["copilot_ask", "copilot_step", "desktop_state"]]);
  } finally {
    await Promise.all([without.close(), c.close()]);
    rmSync(library, { recursive: true });
  }
});
