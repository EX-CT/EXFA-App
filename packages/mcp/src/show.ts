// MCP show: puts one page in front of the user in EXFA Desktop. The page is a file in the library folder
// (apps/desktop/docs/show.md); the desktop app calculates every number on it and writes back what it could not show.
import { randomUUID } from "node:crypto";
import { mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { codedError } from "./dataset.js";
import { normalizeFit, type Ctx } from "./fit.js";
import { fitInputShape, z } from "./schemas.js";

export const SHOW_METRICS = [
  "dps", "weapon_dps", "drone_dps", "volley", "dps_vs_target", "weapon_range", "tracking", "module_range", "ehp", "tank", "tank_sustained", "cap_delta",
  "cap_stable", "cap_time", "speed", "align", "sig", "lock_range", "scan_res", "cpu_left", "pg_left", "price", "problems",
] as const;

const FitRef = z.string().describe("key of `fits`, or the id or name of a fit in the user's library");
const Text = z.string().optional().describe("Markdown shown with the block");
const Block = z.discriminatedUnion("type", [
  z.object({ type: z.literal("text"), text: z.string().describe("Markdown") }),
  z.object({ type: z.literal("fit"), fit: FitRef, text: Text }).describe("one fit with its modules and main numbers"),
  z.object({
    type: z.literal("compare"), fits: z.array(FitRef).min(2).max(6), text: Text, best: FitRef.optional().describe("the one you recommend"),
    metrics: z.array(z.enum(SHOW_METRICS)).optional().describe("rows (default: the usual ten)"),
  }).describe("fits side by side"),
  z.object({ type: z.literal("graph"), graph: z.enum(["dps", "capacitor", "speed", "lock"]), fits: z.array(FitRef).min(1).max(6), text: Text })
    .describe("dps over distance, capacitor over time, speed over time, or lock time over target signature"),
  z.object({
    type: z.literal("fleet"), text: Text, group: z.string().optional().describe("id of a fleet in the user's library, instead of ships and relations"),
    ships: z.array(z.object({
      id: z.string(), fit: FitRef, label: z.string().optional(), side: z.enum(["friendly", "hostile"]).optional(), count: z.number().int().min(1).optional(),
    })).optional(),
    relations: z.array(z.object({
      kind: z.enum(["project", "command", "attack"]), source: z.string().describe("ship id"), targets: z.array(z.string()).min(1).describe("ship ids"),
      items: z.array(z.union([z.string(), z.number().int()])).optional().describe("modules / drones used, by name or type id (default: all that can be)"),
      amount: z.number().optional(), distance_m: z.number().optional(),
    })).optional(),
  }).describe("a fleet and its opponents, as in compute_group"),
]);

export const showInputShape = {
  title: z.string().min(1).describe("headline of the page, in the user's language"),
  text: z.string().optional().describe("Markdown under the headline: the answer in a few sentences"),
  fits: z.record(z.string(), z.object({
    name: z.string().optional().describe("name shown to the user"),
    id: z.string().optional().describe("a fit of the user's library, instead of eft / dna / fit"),
    eft: fitInputShape.eft, dna: fitInputShape.dna, fit: fitInputShape.fit,
  })).optional().describe("fits used by the blocks, by a key of your choice"),
  blocks: z.array(Block).min(1).describe("shown from top to bottom"),
};
export type ShowInput = z.infer<z.ZodObject<typeof showInputShape>>;

/** The page as the desktop app reads it: fits as EFT text or library ids, items as type ids. */
export async function showPage(ctx: Ctx, input: ShowInput, id: string) {
  const fits: Record<string, { id?: string; eft?: string; name?: string }> = {};
  const notes: string[] = [];
  for (const [key, { name, id: own, ...source }] of Object.entries(input.fits ?? {})) {
    try {
      const given = [own, source.eft, source.dna, source.fit].filter((x) => x !== undefined).length;
      if (given !== 1) throw codedError("BAD_REQUEST", "give exactly one of id, eft, dna, fit");
      if (own !== undefined) fits[key] = { id: own, name };
      else {
        const n = await normalizeFit(ctx, { ...source, skills: 5 }); // the app puts in its own character
        fits[key] = { eft: await ctx.engine.eftExport(n.request, name ?? key), name };
        notes.push(...n.notes.map((x) => `${key}: ${x}`));
      }
    } catch (e: any) {
      if (e && typeof e === "object" && !e.path) e.path = `fits/${key}`;
      throw e;
    }
  }
  const blocks = input.blocks.map((block) => block.type !== "fleet" || !block.relations ? block
    : { ...block, relations: block.relations.map((r) => ({ ...r, items: r.items?.map((item) => ctx.ds.resolve(item).id) })) });
  return { page: { format: "exfa/show@1", id, title: input.title, text: input.text ?? "", fits, blocks }, notes };
}

/** Writes the page and waits a moment for the app's answer. `shown: false`: the app is not running; it shows the page when it starts. */
export async function show(ctx: Ctx, library: string, input: ShowInput, waitMs = 5000) {
  const id = randomUUID();
  const { page, notes } = await showPage(ctx, input, id);
  const dir = join(library, ".exfa");
  mkdirSync(dir, { recursive: true });
  const file = join(dir, "show.json");
  writeFileSync(`${file}.part`, JSON.stringify(page));
  renameSync(`${file}.part`, file); // the app never sees half a page
  for (const end = Date.now() + waitMs; Date.now() < end; await new Promise((r) => setTimeout(r, 100))) {
    let answer: any;
    try {
      answer = JSON.parse(readFileSync(join(dir, "shown.json"), "utf8"));
    } catch {
      continue; // not written yet
    }
    if (answer.id === id) return { shown: true, problems: answer.problems as string[], file, notes };
  }
  return { shown: false, problems: [], file, notes: [...notes, "EXFA Desktop did not answer: it is closed or has another library folder open. The page waits in the file."] };
}
