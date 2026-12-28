// MCP compute_group: a fleet and its opponents in one call. Ships come in like any other fit (names, EFT, DNA), relations
// say who repairs, disrupts, boosts or attacks whom; @exfa/format turns that into one engine batch and adds up the
// answer (docs/27 §6). Nothing is calculated here.
import { lowerGroup, summarizeGroup, type CompiledGroup, type GroupBatchResponse, type GroupRelation, type GroupSummary } from "#format";
import { codedError } from "./dataset.js";
import { normalizeFit, type Ctx, type FitInput } from "./fit.js";
import { metric, round } from "./metrics.js";

export interface GroupShip extends FitInput { id: string; label?: string; side?: "friendly" | "hostile"; count?: number }
export interface GroupRelationInput {
  id?: string; kind: GroupRelation["kind"]; source: string; targets: string[]; items?: (string | number)[]; amount?: number;
  distance_m?: number; area?: boolean; params?: Record<string, any>; settings?: Record<string, any>; enabled?: boolean;
}
export interface GroupInput { ships: GroupShip[]; relations?: GroupRelationInput[]; skills?: FitInput["skills"] }
export interface PreparedGroup { compiled: CompiledGroup; notes: string[] }

export const GROUP_METRICS = ["dps", "volley", "ehp", "tank", "cap_stability", "speed", "align", "signature", "lock_range", "violations"];

interface Item { id?: string; type_id: number }
/** Items of a request that can act on another ship, each with an id a relation can select ("m0", "d0", "f0" by default). */
function withItemIds(request: Record<string, any>): Item[] {
  const all: Item[] = [];
  for (const [key, prefix] of [["modules", "m"], ["drones", "d"], ["fighters", "f"]] as const) {
    request[key] = (request[key] ?? []).map((item: Item, i: number) => ({ ...item, id: item.id ?? `${prefix}${i}` }));
    all.push(...request[key]);
  }
  return all;
}

export async function prepareGroup(ctx: Ctx, input: GroupInput): Promise<PreparedGroup> {
  const notes: string[] = [];
  const items = new Map<string, Item[]>();
  const actors = await Promise.all(input.ships.map(async ({ id, label, side, count, ...fit }, i) => {
    try {
      const n = await normalizeFit(ctx, { ...fit, skills: fit.skills ?? input.skills });
      notes.push(...n.notes.map((x) => `${id}: ${x}`));
      const request: Record<string, any> = { ...n.request };
      items.set(id, withItemIds(request));
      request.projected ??= [];
      request.fleet = { ...request.fleet, buffs: request.fleet?.buffs ?? [], booster_fits: request.fleet?.booster_fits ?? [] };
      return { id, label: label ?? id, side, count, request: request as never };
    } catch (e: any) {
      if (e && typeof e === "object" && !e.path) e.path = `ships/${i}`;
      throw e;
    }
  }));
  const relations = (input.relations ?? []).map(({ items: wanted, ...relation }, i): GroupRelation => {
    const out = { ...relation, id: relation.id ?? `r${i}` } as GroupRelation;
    const own = items.get(relation.source);
    if (!wanted?.length || !own) return out;
    out.source_item_ids = [...new Set(wanted.flatMap((ref) => {
      const byId = own.filter((item) => item.id === ref);
      if (byId.length) return byId;
      const type = ctx.ds.resolve(ref).id;
      const found = own.filter((item) => item.type_id === type);
      if (!found.length) throw codedError("BAD_REQUEST", `ship '${relation.source}' has no '${ref}' fitted`, `relations/${i}/items`);
      return found;
    }).map((item) => item.id!))];
    return out;
  });
  const compiled = lowerGroup(actors, relations);
  // a relation that cannot be used would silently change the answer, so it is an error here, not a note
  const error = compiled.diagnostics.find((d) => d.severity === "error");
  if (error) throw codedError("BAD_REQUEST", error.message, error.relation_id ? `relations/${relations.findIndex((r) => r.id === error.relation_id)}` : "ships");
  return { compiled, notes };
}

export function groupResult(p: PreparedGroup, response: GroupBatchResponse, metrics: string[], full: boolean) {
  const summary = summarizeGroup(p.compiled, response);
  const rows = new Map((response.results ?? []).map((r) => [r.id, r]));
  return {
    ...summary,
    ships: p.compiled.actors.map((a) => {
      const row = rows.get(a.id);
      const stats = row?.stats as any;
      return {
        ...a,
        ...(row?.error ? { error: row.error } : {}),
        ...(stats ? { metrics: Object.fromEntries(metrics.map((k) => [k, round(metric(k).get(stats), 3)])) } : {}),
        ...(stats?.warnings?.length ? { warnings: stats.warnings } : {}),
        ...(full && stats ? { stats } : {}),
      };
    }),
    diagnostics: p.compiled.diagnostics,
    notes: p.notes,
    provenance: (response as any).provenance,
  };
}

/** Short text view: totals per side, then who dies and how fast. */
export function groupText(p: PreparedGroup, s: GroupSummary): string {
  const n = (v: number | null) => (v === null ? "–" : String(Math.round(v)));
  const label = new Map(p.compiled.actors.map((a) => [a.id, a.count > 1 ? `${a.label} x${a.count}` : a.label]));
  return [
    "| side | ships | DPS | volley | EHP | slowest m/s |", "|---|---|---|---|---|---|",
    ...s.sides.map((x) => `| ${x.side}${x.complete ? "" : " (incomplete)"} | ${x.ships} | ${n(x.dps)} | ${n(x.volley)} | ${n(x.ehp)} | ${n(x.min_speed)} |`),
    ...s.engagements.map((e) => {
      const fate = e.holds ? "holds" : e.time_to_kill_s !== null ? `dies in about ${n(e.time_to_kill_s)} s` : "outcome unknown";
      return `${label.get(e.target)}: takes ${n(e.dps)} DPS from ${e.attackers.map((a) => label.get(a.source)).join(", ")}, repairs ${n(e.repair)}/s, ${fate}${e.complete ? "" : " (incomplete)"}`;
    }),
    ...p.compiled.diagnostics.map((d) => `${d.severity}: ${d.message}`),
  ].join("\n");
}
