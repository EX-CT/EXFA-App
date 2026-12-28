// Items of a fit that others may stand in for, and why (docs/levels.md §4 in EXFA-Format).
import { addAlternative, applyPicks } from '@exfa/format';
import type { Alternative, AlternativeOption, Picks } from '@exfa/format';
import type { Dataset } from '../data/dataset';
import { t } from '../i18n';
import type { FitDoc, MarketSelection } from './model';
import { allowedStates, defaultState } from './states';

type At = NonNullable<MarketSelection>;

/** Why somebody takes the other item. Other words are shown as they are written. */
export const REASONS = ['budget', 'skills', 'upgrade', 'situation'] as const;
export const reasonName = (reason: string): string =>
  ({ budget: t('Cheaper'), skills: t('Lower skills'), upgrade: t('Better'), situation: t('Depends') } as Record<string, string>)[reason] ?? reason;

export function typeAt(doc: FitDoc, at: At | null): number | null {
  if (!at) return null;
  const item = doc.fit[at.list][at.index];
  return typeof item === 'number' ? item : item?.type_id ?? null;
}
/** The alternatives of a row. Implants and boosters carry no id; the list and the item say which one is meant. */
export function alternativeAt(doc: FitDoc, at: At | null): Alternative | null {
  if (!at) return null;
  if (at.list === 'implants' || at.list === 'boosters') {
    const id = typeAt(doc, at);
    return doc.alternatives.find((own) => own.list === at.list && own.options.some((option) => option.type_id === id)) ?? null;
  }
  const id = doc.fit[at.list][at.index]?.alt_id;
  return (id && doc.alternatives.find((own) => own.id === id)) || null;
}
/** Whether an item could be there instead: the same slot, or the same kind of thing. */
export function couldBe(ds: Dataset, doc: FitDoc, at: At | null, typeId: number): boolean {
  const own = typeAt(doc, at);
  if (!at || own == null || own === typeId) return false;
  if (at.list === 'modules') return ds.slot(typeId) != null && ds.slot(typeId) === ds.slot(own);
  if (at.list === 'cargo') return !ds.isShip(typeId);
  return ds.kind(typeId) === ds.kind(own);
}
/** Lets an item stand in for the row. Ammo that does not work with it is left out. */
export function addOption(ds: Dataset, doc: FitDoc, at: At, typeId: number): FitDoc {
  const option: AlternativeOption = { type_id: typeId };
  const charge = at.list === 'modules' ? doc.fit.modules[at.index]?.charge_type_id : null;
  if (charge && !ds.chargesFor(typeId).includes(charge)) option.charge_type_id = null;
  return addAlternative(doc, at, [option]);
}
/** Fits the chosen options. A module that comes in is switched on the way it usually is, unless the one before was off. */
export function choose(ds: Dataset, doc: FitDoc, picks: Picks): FitDoc {
  const next = applyPicks(doc, picks);
  const modules = next.fit.modules.map((module, i) => {
    const before = doc.fit.modules[i];
    if (!before || before.type_id === module.type_id || before.state !== module.state || module.state === 'offline') return module;
    const usual = module.state === defaultState(ds, before.type_id) || !allowedStates(ds, module.type_id).includes(module.state);
    return usual ? { ...module, state: defaultState(ds, module.type_id) } : module;
  });
  return { ...next, fit: { ...next.fit, modules } };
}
export function patchOption(doc: FitDoc, id: string, index: number, change: (option: AlternativeOption) => AlternativeOption): FitDoc {
  return { ...doc, alternatives: doc.alternatives.map((own) => (own.id === id ? { ...own, options: own.options.map((option, i) => (i === index ? change(option) : option)) } : own)) };
}
/** An option in words: item, number, ammo. */
export function optionName(ds: Dataset, option: AlternativeOption): string {
  const count = option.quantity != null && option.quantity > 1 ? `${option.quantity}× ` : '';
  return `${count}${ds.name(option.type_id)}${option.charge_type_id ? ` + ${ds.name(option.charge_type_id)}` : ''}`;
}
