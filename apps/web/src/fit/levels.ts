// The levels of a fit (docs/levels.md in EXFA-Format): its main and variants, their names and notes, and what the
// collection it is in is called. The app shows and edits one of them at a time as if it were the whole document.
import { listCollections, localized, putLoadout, recordHistory, referencedFit, selectLoadout } from '@exfa/format';
import type { FolderInfo, Translations } from '@exfa/format';
import { t, uiLang } from '../i18n';
import type { FitDoc, Library } from './model';

export type Text = 'name' | 'notes' | 'warning';
type Texts = { name?: string; notes?: string; warning?: string; note?: string; i18n?: Translations };

/** `zh-CN` finds texts marked `zh` as well. */
const language = () => (uiLang() === 'zh' ? 'zh-CN' : 'en');
/** A text in the language of the app, as far as the author wrote it. */
export const textOf = (record: Texts | undefined, field: Text | 'note'): string => {
  const text = record ? localized(record, language())[field] : '';
  return typeof text === 'string' ? text : '';
};
/** Writes a text where `textOf` read it: into the translation when that is what was shown. */
export function withText<T extends Texts>(record: T, field: Text | 'note', value: string): T {
  const key = Object.keys(record.i18n ?? {}).find((tag) => tag.toLowerCase().split('-')[0] === uiLang() && typeof record.i18n![tag]![field] === 'string');
  if (key) return { ...record, i18n: { ...record.i18n, [key]: { ...record.i18n![key], [field]: value } } };
  const next = { ...record, [field]: value };
  if (!value && field !== 'name') delete next[field];
  return next;
}
export const fitName = (doc: FitDoc) => textOf(doc, 'name') || doc.name;

export const hasVariant = (doc: FitDoc | null | undefined, variant: string | null | undefined): variant is string =>
  !!variant && !!doc?.variants?.some((own) => own.id === variant);
/** What there is to say about the main (no variant) or a variant. */
export const partOf = (doc: FitDoc, variant?: string | null): Texts | undefined => (variant ? doc.variants?.find((own) => own.id === variant) : doc.main);
export const partName = (doc: FitDoc, variant?: string | null) => textOf(partOf(doc, variant), 'name') || (variant ? '?' : t('Main'));
export function withPartText(doc: FitDoc, variant: string | null | undefined, field: Text, value: string): FitDoc {
  if (!variant) return { ...doc, main: withText(doc.main ?? {}, field, value) };
  return { ...doc, variants: doc.variants?.map((own) => (own.id === variant ? withText(own, field, value) : own)) };
}
/** `Kite` or `Kite · Budget`. */
export const fitTitle = (doc: FitDoc, variant?: string | null) => (variant ? `${fitName(doc)} · ${partName(doc, variant)}` : fitName(doc));

const OWN = ['fit', 'alternatives', 'branches', 'active_branch', 'history', 'versions'] as const;
/** The document with what is edited as its main; `putOpen` writes it back. */
export const openLoadout = (doc: FitDoc, variant: string | null): FitDoc => (variant ? selectLoadout(doc, { variant }) : doc);
/** Saves a changed `openLoadout`: names, skills and links go to the document, the rest to the main or the variant. The
 *  fit from before goes into the history of the one that was changed. */
export function putOpen(doc: FitDoc, variant: string | null, edited: FitDoc, now = new Date()): FitDoc {
  const recorded = recordHistory(openLoadout(doc, variant), edited, now);
  if (!variant) return { ...recorded, modified: now.toISOString() };
  const shared = { ...recorded };
  for (const key of OWN) { if (doc[key] === undefined) delete shared[key]; else shared[key] = doc[key] as never; }
  if (!hasVariant(shared, variant)) return shared;
  const saved = putLoadout(shared, variant, recorded);
  return { ...saved, modified: now.toISOString(), variants: saved.variants!.map((own) => (own.id === variant ? { ...own, modified: now.toISOString() } : own)) };
}
export const removeVariant = (doc: FitDoc, variant: string): FitDoc => ({ ...doc, variants: doc.variants?.filter((own) => own.id !== variant) });

/** One string for a fit or one of its variants, for lists to choose from. */
export const fitKey = (fit: string, variant?: string | null) => (variant ? `${fit}\n${variant}` : fit);
export const splitKey = (key: string): { fit_id: string; variant_id?: string } => {
  const [fit_id = '', variant_id] = key.split('\n');
  return variant_id ? { fit_id, variant_id } : { fit_id };
};
/** The fit a key means, ready to calculate and named after both; null when it is gone. */
export function fitOfKey(lib: Library, key: string): FitDoc | null {
  const { fit_id, variant_id } = splitKey(key), doc = referencedFit(lib, fit_id, variant_id);
  return doc && { ...doc, name: fitTitle(doc, variant_id) };
}
/** The keys of a fit: its main, then its variants. */
export const keysOf = (doc: FitDoc) => [fitKey(doc.id), ...(doc.variants ?? []).map((own) => fitKey(doc.id, own.id))];

// ---- Collections and sets ----
export interface PlaceText { name: string; notes: string; order: number }
/** Names and descriptions of all collections and sets by folder in lower case. */
export function placesOf(lib: Library): Map<string, PlaceText> {
  const out = new Map<string, PlaceText>();
  const add = (place: { folder: string; name: string; info?: FolderInfo }) => {
    const translated = place.info?.i18n ? localized({ i18n: place.info.i18n } as Texts, language()).name : undefined;
    out.set(place.folder.toLowerCase(), { name: translated || place.name, notes: textOf(place.info, 'notes'), order: out.size });
  };
  for (const collection of listCollections(lib).collections) { add(collection); collection.sets.forEach(add); }
  return out;
}
/** `Incursion / TLA` with the names people gave them. */
export const placeTitle = (places: Map<string, PlaceText>, folder: string | undefined) =>
  (folder ?? '').split('/').filter(Boolean).map((part, i, all) => places.get(all.slice(0, i + 1).join('/').toLowerCase())?.name ?? part).join(' / ');

// ---- Relations ----
const KINDS: Record<string, [own: string, other: string]> = {
  counters: ['Beats', 'Loses to'], supports: ['Supports', 'Supported by'], replaces: ['Replaces', 'Replaced by'], related: ['Related to', 'Related to'],
};
export interface Relative { kind: string; name: string; note: string; target: { kind: string; id: string; variant?: string } }
/** What a fit says about others and what others say about it. */
export function relativesOf(lib: Library, doc: FitDoc): Relative[] {
  const word = (kind: string, side: 0 | 1) => (KINDS[kind] ? t(KINDS[kind][side]) : kind);
  const own = (doc.relations ?? []).flatMap((relation): Relative[] => {
    const { kind, id, variant_id: variant } = relation.target;
    const target = kind === 'fit' ? lib.fits[id] : undefined, name = target ? fitTitle(target, hasVariant(target, variant) ? variant : null) : kind === 'group' ? lib.groups[id]?.name : undefined;
    return name ? [{ kind: word(relation.kind, 0), name, note: relation.note ?? '', target: { kind, id, ...(variant ? { variant } : {}) } }] : [];
  });
  const others = Object.values(lib.fits).filter((fit) => fit.id !== doc.id).flatMap((fit) => (fit.relations ?? [])
    .filter(({ target }) => target.kind === 'fit' && target.id === doc.id)
    .map((relation): Relative => ({ kind: word(relation.kind, 1), name: fitName(fit), note: relation.note ?? '', target: { kind: 'fit', id: fit.id } })));
  return [...own, ...others];
}
