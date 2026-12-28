// MCP co-pilot: works on a fit in EXFA Desktop, in front of the user. This side writes the steps, the app plays them on a draft and
// calculates them; only the user takes a version over. The two files are described in apps/desktop/docs/copilot.md.
import { randomUUID } from "node:crypto";
import { mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { codedError } from "./dataset.js";
import type { Ctx } from "./fit.js";
import { z } from "./schemas.js";

const Item = z.union([z.string(), z.number().int()]).describe("name (English or Chinese) or type id");
const Count = z.number().int().min(1).optional().describe("default: all of them");
const State = z.enum(["offline", "online", "active", "overheated"]);
const Change = z.discriminatedUnion("op", [
  z.object({ op: z.literal("swap"), out: Item, into: Item, count: Count }).describe("replace a fitted module, drone, implant … by another of the same slot; ammo stays when it still fits"),
  z.object({ op: z.literal("add"), item: Item, count: z.number().int().min(1).optional().describe("default 1"), charge: Item.optional(), state: State.optional() }),
  z.object({ op: z.literal("remove"), item: Item, count: Count }),
  z.object({ op: z.literal("load"), item: Item.describe("the module"), charge: Item.nullable().describe("ammo or script; null unloads") }).describe("load every module of this type"),
  z.object({ op: z.literal("state"), item: Item, state: State, count: Count }),
  z.object({ op: z.literal("quantity"), item: Item, count: z.number().int().min(1), active: z.number().int().min(0).optional().describe("drones in space") }).describe("how many drones, fighters or cargo items"),
  z.object({ op: z.literal("mode"), item: Item }).describe("tactical mode of a tactical destroyer"),
  z.object({ op: z.literal("fit"), eft: z.string() }).describe("everything at once, as EFT text; prefer single changes, the user can follow them"),
]);

export const stepInputShape = {
  goal: z.string().optional().describe("what you are after, in one sentence and in the user's language; needed when you begin"),
  fit: z.string().optional().describe("id or name of a fit in the library, when you begin (default: the one the user has open)"),
  variant: z.string().optional().describe("id or name of a variant of `fit`, when you begin (default: its main; without `fit`, what the user has open)"),
  ship: Item.optional().describe("instead of `fit`: a hull, to build a fit from nothing"),
  restart: z.boolean().optional().describe("give up what is on screen and begin again"),
  options: z.array(z.object({
    key: z.string().min(1).describe("short, e.g. A"),
    name: z.string().min(1).describe("what the user reads: a few words on what it is good at"),
    text: z.string().optional().describe("one sentence on what it gains and what it costs"),
    from: z.string().optional().describe("key of an earlier option to go on from (default: the original)"),
  })).max(5).optional().describe("the versions you work on; give new ones when you begin them, the others stay. Two or three to choose from are better than one"),
  steps: z.array(z.object({
    option: z.string().min(1).describe("key of the option it belongs to"),
    text: z.string().describe("why, in a short sentence for the user"),
    changes: z.array(Change).min(1),
  })).optional().describe("one idea per step"),
};
export type StepInput = z.infer<z.ZodObject<typeof stepInputShape>>;

export const askInputShape = {
  text: z.string().min(1).describe("the question, with the trade-off in a sentence"),
  best: z.string().optional().describe("key of the option you recommend"),
  wait_s: z.number().min(0).max(600).optional().describe("how long to wait for the user (default 50). Ask again with the same text when it is over"),
};
export type AskInput = z.infer<z.ZodObject<typeof askInputShape>>;

/** What the app says about itself; null when it is not running. */
export function readDesktop(library: string): any | null {
  try {
    const state = JSON.parse(readFileSync(join(library, ".exfa", "desktop.json"), "utf8"));
    if (state.format !== "exfa/desktop@1") return null;
    process.kill(state.pid, 0); // throws when there is no such process
    return state;
  } catch (e: any) {
    return e?.code === "EPERM" ? JSON.parse(readFileSync(join(library, ".exfa", "desktop.json"), "utf8")) : null;
  }
}

const NOT_THERE = "EXFA Desktop is not running, or has another library folder open. Ask the user to start it.";

/** One agent at the user's side. Holds what it has written so far. */
export class Copilot {
  private doc: any = null;
  /** messages of the user already passed on */
  private heard = 0;

  constructor(private ctx: Ctx, private library: string, private agent = "Claude") {}

  private item(x: string | number): number {
    return this.ctx.ds.resolve(x).id;
  }

  private change(c: any) {
    const out: any = { ...c };
    for (const key of ["item", "out", "into", "charge"]) if (out[key] !== undefined && out[key] !== null) out[key] = this.item(out[key]);
    return out;
  }

  private open(): any {
    const state = readDesktop(this.library);
    if (!state) throw codedError("NOT_RUNNING", NOT_THERE);
    return state;
  }

  /** The app's word on our session; undefined when it does not have it (yet). */
  private session(state: any) {
    return this.doc && state?.copilot?.session === this.doc.session ? state.copilot : undefined;
  }

  private async write(waitMs: number) {
    this.doc.id = randomUUID();
    const dir = join(this.library, ".exfa");
    mkdirSync(dir, { recursive: true });
    const file = join(dir, "copilot.json");
    writeFileSync(`${file}.part`, JSON.stringify(this.doc));
    renameSync(`${file}.part`, file);
    for (const end = Date.now() + waitMs; Date.now() < end; await new Promise((r) => setTimeout(r, 100))) {
      const state = readDesktop(this.library);
      if (state?.problem?.call === this.doc.id) {
        this.doc = null;
        throw codedError("BAD_REQUEST", state.problem.text);
      }
      const own = this.session(state);
      if (own?.call === this.doc.id) return own;
    }
    throw codedError("NOT_RUNNING", NOT_THERE);
  }

  private news(own: any): string[] {
    const messages = ((own?.messages ?? []) as string[]).slice(this.heard);
    this.heard += messages.length;
    return messages;
  }

  private answer(own: any) {
    const messages = this.news(own);
    return { original: own.original, options: own.options ?? [], failed: own.failed ?? [], showing: own.showing, messages, done: own.done ?? null };
  }

  state() {
    const { pid, format, copilot, ...rest } = this.open();
    const own = this.session({ copilot });
    return { ...rest, copilot: own ? this.answer(own) : null };
  }

  async step(input: StepInput, waitMs = 8000) {
    const state = this.open();
    const over = this.session(state)?.done;
    // The user ended it: that is the answer, unless this call begins something new.
    if (this.doc && over && input.goal === undefined && !input.restart) return this.answer(this.session(state));
    if (!this.doc || over || input.restart) {
      if (!input.goal) throw codedError("BAD_REQUEST", "say what you are after in `goal`");
      const doc: any = { format: "exfa/copilot@1", session: randomUUID(), agent: this.agent, goal: input.goal, options: [], steps: [], ask: null };
      if (input.ship !== undefined) doc.ship = this.item(input.ship);
      else {
        const named = (state.fits as any[]).filter((f) => f.id === input.fit || f.name === input.fit);
        if (input.fit !== undefined && named.length !== 1) throw codedError("NOT_FOUND", named.length ? `${named.length} fits are called ${input.fit}, use an id` : `there is no fit ${input.fit} in the library`);
        const fit = input.fit === undefined ? state.fit : named[0];
        if (!fit) throw codedError("BAD_REQUEST", "the user has no fit open; name one in `fit`, or a hull in `ship`");
        doc.fit = fit.id;
        if (input.variant !== undefined) {
          const own = (fit.variants ?? []).filter((v: any) => v.id === input.variant || v.name === input.variant);
          if (own.length !== 1) throw codedError("NOT_FOUND", own.length ? `${own.length} variants of ${fit.name} are called ${input.variant}, use an id` : `${fit.name} has no variant ${input.variant}`);
          doc.variant = own[0].id;
        } else if (input.fit === undefined && fit.variant) doc.variant = fit.variant;
      }
      this.doc = doc;
      this.heard = 0;
    }
    const steps = (input.steps ?? []).map((s) => ({ ...s, changes: s.changes.map((c) => this.change(c)) }));
    if (input.goal) this.doc.goal = input.goal;
    for (const option of input.options ?? []) {
      const at = this.doc.options.findIndex((o: any) => o.key === option.key);
      if (at < 0) this.doc.options.push(option);
      else this.doc.options[at] = { ...this.doc.options[at], ...option };
    }
    this.doc.steps.push(...steps);
    this.doc.ask = null;
    return this.answer(await this.write(waitMs));
  }

  async ask(input: AskInput, waitMs = 8000) {
    if (!this.doc) throw codedError("BAD_REQUEST", "there is nothing to choose from yet; use copilot_step first");
    const before = this.session(this.open());
    if (before?.done) return { waiting: false, ...this.answer(before) };
    if (input.best && !this.doc.options.some((o: any) => o.key === input.best)) throw codedError("BAD_REQUEST", `there is no option ${input.best}`);
    const ask = { text: input.text, best: input.best };
    let own = before;
    if (JSON.stringify(this.doc.ask) !== JSON.stringify(ask)) {
      this.doc.ask = ask;
      own = await this.write(waitMs);
    }
    for (const end = Date.now() + (input.wait_s ?? 50) * 1000; Date.now() < end; await new Promise((r) => setTimeout(r, 250))) {
      own = this.session(this.open()) ?? own;
      if (own.done || (own.messages ?? []).length > this.heard) return { waiting: false, ...this.answer(own) };
    }
    return { waiting: true, ...this.answer(own) };
  }
}

const KEY = ["dps", "ehp", "tank", "speed", "cap_stable", "cpu_left", "pg_left", "price"];

/** The answer as text: what the model needs to go on. */
export function describe(r: any): string {
  const numbers = (x: any) => KEY.filter((k) => x?.numbers?.[k] !== undefined).map((k) => `${k} ${x.numbers[k]}`).join(", ");
  const problems = (x: any) => (x?.problems?.length ? ` — PROBLEMS: ${x.problems.join("; ")}` : "");
  const lines: string[] = [];
  if (r.done) {
    lines.push(r.done.what === "kept" ? `The user kept option ${r.done.option}. It is in the fit now.` : r.done.what === "taken" ? `The user took over from option ${r.done.option} and goes on alone.`
      : r.done.what === "saved" ? "The user saved all options as variants of the fit; the original is unchanged." : "The user kept the original. Nothing was changed.");
  } else if (r.waiting) lines.push("The user has not chosen yet. Call copilot_ask again with the same text to go on waiting, or carry on in the chat.");
  for (const m of r.messages ?? []) lines.push(`The user says: ${m}`);
  for (const f of r.failed ?? []) lines.push(`step ${f.step} did not work: ${f.problems.join("; ")}`);
  if (r.original) lines.push(`original: ${numbers(r.original)}${problems(r.original)}`);
  for (const o of r.options ?? []) lines.push(`${o.key} (${o.name}): ${numbers(o)}${problems(o)}`);
  return lines.join("\n");
}
