// What a fit can do to other ships, read from the dataset: which of its items a `project` relation can select, which
// side they are meant for, and the relation a click on "add" should start with (docs/27 §6).
import { referencedFit } from '@exfa/format';
import type { Dataset } from '../data/dataset';
import { uid, type FitDoc, type Group, type GroupActor, type GroupRelation, type Library } from './model';

/** `support` helps the target (repairs, boosters), `ewar` harms it. */
export type ItemUse = 'support' | 'ewar';
export type Side = 'friendly' | 'hostile';
export type RelationDraft = 'support' | 'ewar' | 'command' | 'attack';

const SUPPORT = /^(shipModule(Ancillary)?Remote|ShipModuleRemote|npcEntityRemote|remoteSensorBoost)/;
const EWAR = new RegExp('^(energyNeutralizer|energyNosferatu|structureEnergyNeutralizer|entityEnergyNeutralizer|entityECM|remoteECM|remoteSensorDamp'
  + '|remoteTargetPaint|remoteWebifier|npcEntityWeaponDisruptor|shipModule(Guidance|Tracking)Disruptor|structureModuleEffect|structureWarpScramble'
  + '|warpDisrupt$|warpScramble|doomsdayAOE|fighterAbility(ECM|EnergyNeutralizer|StasisWebifier|WarpDisruption|Tackle)$)');
const AREA = /^doomsdayAOE/;

const effects = (ds: Dataset, typeId: number) => (ds.type(typeId)?.effects ?? []).map(([e]) => ds.raw.effects[e]?.name ?? '');
export function itemUse(ds: Dataset, typeId: number): ItemUse | null {
  const names = effects(ds, typeId);
  return names.some((n) => SUPPORT.test(n)) ? 'support' : names.some((n) => EWAR.test(n)) ? 'ewar' : null;
}
/** Acts on every ship in range at once instead of on one target (burst projectors). */
export const isArea = (ds: Dataset, typeId: number) => effects(ds, typeId).some((n) => AREA.test(n));
export const hasBursts = (ds: Dataset, doc: FitDoc) =>
  doc.fit.modules.some((m) => effects(ds, m.type_id).some((n) => n.startsWith('moduleBonusWarfareLink')));

export interface SourceItem { id: string; typeId: number; quantity: number; use: ItemUse; area: boolean }
/** Modules, drones and fighters of a fit that act on another ship. */
export function sourceItems(ds: Dataset, doc: FitDoc | null | undefined): SourceItem[] {
  if (!doc) return [];
  const out: SourceItem[] = [];
  const add = (i: { id?: string; type_id: number }, quantity: number) => {
    const use = itemUse(ds, i.type_id);
    if (i.id && use) out.push({ id: i.id, typeId: i.type_id, quantity, use, area: isArea(ds, i.type_id) });
  };
  for (const m of doc.fit.modules) add(m, 1);
  for (const d of doc.fit.drones) add(d, d.active ?? d.quantity);
  for (const f of doc.fit.fighters) add(f, f.quantity);
  return out;
}

export const sideOf = (a: GroupActor): Side => (a.side === 'hostile' ? 'hostile' : 'friendly');
export const countOf = (a: GroupActor) => Math.max(1, Math.trunc(a.count ?? 1) || 1);

/** The relation "add support / ewar / command / attack" starts with, or null when nobody can receive it. Support and
 *  commands go to the own side, ewar and attacks to the other one. */
export function draftRelation(ds: Dataset, lib: Library, group: Group, source: GroupActor, draft: RelationDraft): GroupRelation | null {
  const own = draft === 'support' || draft === 'command';
  const others = group.actors.filter((a) => a.id !== source.id && (sideOf(a) === sideOf(source)) === own);
  if (!others.length) return null;
  const base = { id: uid(), source: source.id, enabled: true };
  if (draft === 'command') return { ...base, kind: 'command', targets: others.map((a) => a.id) };
  const targets = [others[0].id];
  if (draft === 'attack') return { ...base, kind: 'attack', targets };
  const items = sourceItems(ds, referencedFit(lib, source.fit_id, source.variant_id)).filter((i) => i.use === draft);
  if (!items.length) return null;
  const area = items.every((i) => i.area);
  return { ...base, kind: 'project', targets: area ? others.map((a) => a.id) : targets, source_item_ids: items.map((i) => i.id), ...(area ? { area } : {}) };
}
