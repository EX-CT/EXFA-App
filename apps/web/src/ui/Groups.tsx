// Fleet simulation (docs/27 §6): the ships of both sides, what they do to each other, and the result. Ships are cards in
// two lanes (own side / opponents); a relation lives on the card of the ship that causes it. @exfa/format compiles the
// group into one engine batch and adds up the answer; this panel only edits the group and shows numbers.
import { useEffect, useMemo, useRef, useState } from 'react';
import {
  compileGroup, summarizeGroup, type CompiledGroup, type Group, type GroupActor, type GroupBatchResponse, type GroupDiagnostic,
  type GroupRelation, referencedFit,
} from '@exfa/format';
import type { FitDoc, Library } from '../fit/model';
import {
  addGroupActor, ensureItemIds, entityWs, filterWorkspace, newGroupDoc, removeGroup, removeGroupActor,
  removeGroupRelation, setEntityWs, updateGroupActor, updateGroupRelation, upsertGroup, upsertGroupRelation,
} from '../fit/library';
import { countOf, draftRelation, hasBursts, sideOf, sourceItems, type RelationDraft, type Side, type SourceItem } from '../fit/groupItems';
import { metric } from '../fit/metrics';
import { fitName, fitTitle, partName } from '../fit/levels';
import { fmt, InlineEdit, TypeIcon } from './common';
import { engineBatch, type Engine, type FitStats } from '../engine/adapter';
import type { Dataset } from '../data/dataset';
import { t } from '../i18n';

const SIDES: Side[] = ['friendly', 'hostile'];
/** Key stats on a ship card (same stats paths as the compare strip). */
const CARD_METRICS = ['dps', 'ehp', 'tank_sustained', 'speed', 'sig'];

/** "text {name}" with its placeholders filled in; the template itself is what gets translated. */
const fill = (s: string, vars: Record<string, string | number>) => s.replace(/\{(\w+)\}/g, (_, k: string) => String(vars[k] ?? ''));
const seconds = (s: number) => (s < 120 ? `${s.toFixed(0)} s` : `${(s / 60).toFixed(1)} min`);

interface Outcome { compiled: CompiledGroup; response: GroupBatchResponse | null; error: string | null; ms: number }

/** Compiles the group on every change and calculates it when the request really changed. The last result stays
 *  visible while a new one is on its way. */
function useOutcome(lib: Library, group: Group | null, engine: Engine | null): { compiled: CompiledGroup | null; outcome: Outcome | null; busy: boolean } {
  const compiled = useMemo(() => (group ? compileGroup(lib, group) : null), [lib, group]);
  const key = useMemo(() => (compiled ? JSON.stringify([group?.id, compiled.request, compiled.actors]) : ''), [compiled, group?.id]);
  const [state, setState] = useState<{ key: string; group: string; outcome: Outcome } | null>(null);
  const latest = useRef(compiled);
  useEffect(() => { latest.current = compiled; }, [compiled]);
  const groupId = group?.id ?? '';
  useEffect(() => {
    const now = latest.current;
    if (!engine || !now?.request.fits.length) return;
    let live = true;
    const timer = setTimeout(async () => {
      const start = performance.now();
      const done = (response: GroupBatchResponse | null, error: string | null) => {
        if (live) setState({ key, group: groupId, outcome: { compiled: now, response, error, ms: performance.now() - start } });
      };
      try {
        const response = await engineBatch(engine, now.request as unknown as Record<string, unknown>);
        done(response as GroupBatchResponse | null, response ? null : t('This engine cannot calculate groups.'));
      } catch (e) { done(null, (e as Error).message); }
    }, 120);
    return () => { live = false; clearTimeout(timer); };
  }, [key, groupId, engine]);
  const outcome = state && state.group === groupId && compiled?.request.fits.length ? state.outcome : null;
  return { compiled, outcome, busy: !!engine && !!compiled?.request.fits.length && state?.key !== key };
}

/** The compiler's messages name internal ids; say the same with ship and item names, translated. */
function explain(d: GroupDiagnostic, group: Group, name: (id: string) => string, item: (actorId: string, id: string) => string): string {
  const relation = group.relations.find((r) => r.id === d.relation_id);
  const sourceId = relation?.source ?? d.actor_id ?? '';
  const source = sourceId ? name(sourceId) : '';
  const vars = { actor: d.actor_id ? name(d.actor_id) : source, source, items: [...new Set((d.item_ids ?? []).map((i) => item(sourceId, i)))].join(', ') };
  const text = (() => {
    switch (d.code) {
      case 'FIT_MISSING': return t('{actor}: its fit is no longer in the library.');
      case 'VARIANT_MISSING': return t('{actor}: this variant of the fit is no longer there.');
      case 'BAD_COUNT': return t('{actor}: the number of ships must be a whole number from 1.');
      case 'ITEM_MISSING': return t('{source}: a selected item is no longer on the fit.');
      case 'ITEM_OVER_ASSIGNED': return t('{source}: {items} is assigned to more ships than it can act on at once, so the result is too high.');
      case 'ATTACK_OVER_ASSIGNED': return t('{source}: more ships attack than there are in the stack, so the total damage is too high.');
      case 'EFFECTS_COUNTED_TWICE': return t('{source}: its webs or painters count twice, once as a projection and once inside the attack.');
      case 'COMMAND_ACROSS_SIDES': return t('{source}: command bursts do not reach the other side.');
      case 'ATTACK_SAME_SIDE': return t('{source} attacks a ship of its own side.');
      case 'SELF_TARGET': return t('{source}: a single ship cannot act on itself.');
      case 'SOURCE_EFFECTS_NOT_CHAINED': return t('{source}: what others project on it does not change what it projects itself.');
      case 'LINKS_IGNORED': return t('{actor}: boosters and projected fits saved on the fit are not used here; add them to the group instead.');
      default: return d.message;
    }
  })();
  return fill(text, vars);
}

function Num({ value, onCommit, placeholder, min, title, width = 52 }: {
  value: number | null | undefined; onCommit: (v: number | undefined) => void; placeholder?: string; min?: number; title?: string; width?: number;
}) {
  // the text being typed: an emptied field stays empty until it is left, instead of jumping back to a default
  const [draft, setDraft] = useState<string | null>(null);
  return <input type="number" style={{ width }} min={min} title={title} placeholder={placeholder} value={draft ?? value ?? ''}
    onFocus={(e) => e.target.select()} onBlur={() => setDraft(null)}
    onChange={(e) => {
      setDraft(e.target.value);
      const v = e.target.value === '' ? undefined : Number(e.target.value);
      if (v === undefined || (Number.isFinite(v) && (min == null || v >= min))) onCommit(v);
    }} />;
}

function RelationRow({ ds, relation: r, source, group, items, name, dealt, onPatch, onRemove }: {
  ds: Dataset; relation: GroupRelation; source: GroupActor; group: Group; items: SourceItem[]; name: (id: string) => string;
  /** applied damage per second of the whole relation, per target actor */
  dealt: Map<string, number>; onPatch: (p: Partial<GroupRelation>) => void; onRemove: () => void;
}) {
  const [open, setOpen] = useState(false);
  const selected = r.source_item_ids?.length ? items.filter((i) => r.source_item_ids!.includes(i.id)) : items;
  const kind = r.kind === 'attack' ? t('Attack') : r.kind === 'command' ? t('Command') : selected.some((i) => i.use === 'ewar') ? t('Ewar') : t('Support');
  const itemText = [...selected.reduce((m, i) => m.set(i.typeId, (m.get(i.typeId) ?? 0) + i.quantity), new Map<number, number>())]
    .map(([id, n]) => `${n > 1 ? `${n}× ` : ''}${ds.name(id)}`).join(', ');
  const toggle = <T,>(list: T[], v: T) => (list.includes(v) ? list.filter((x) => x !== v) : [...list, v]);
  const stack = countOf(source);
  return (
    <div className={`fleet-rel ${r.kind}${r.enabled === false ? ' off' : ''}`} data-relation={r.id}>
      <div className="fleet-rel-head">
        <input type="checkbox" checked={r.enabled !== false} title={t('On')} onChange={(e) => onPatch({ enabled: e.target.checked })} />
        <button className="fleet-rel-text" aria-expanded={open} onClick={() => setOpen(!open)}>
          <b>{kind}</b> → {r.targets.length ? r.targets.map((id) => name(id) + (dealt.has(id) ? ` (${fmt(dealt.get(id), 0)} DPS)` : '')).join(', ') : t('(no target)')}
          <span className="muted">
            {r.kind === 'project' && ` · ${itemText}`}
            {r.distance_m != null && ` · ${fmt(r.distance_m / 1000, 0)} km`}
            {r.amount != null && r.kind !== 'command' && ` · ${r.amount}/${stack}`}
          </span>
        </button>
        <button className="mini" title={t('Remove relation')} onClick={onRemove}>×</button>
      </div>
      {open && (
        <div className="fleet-rel-edit">
          <div className="chips"><span className="muted">{t('Targets')}</span>
            {group.actors.filter((a) => a.id !== r.source || (stack > 1 && r.kind === 'project')).map((a) => (
              <button key={a.id} className={`${r.targets.includes(a.id) ? 'on ' : ''}${sideOf(a)}`} onClick={() => onPatch({ targets: toggle(r.targets, a.id) })}>{name(a.id)}</button>
            ))}
          </div>
          {r.kind === 'project' && (
            <div className="chips"><span className="muted">{t('Items')}</span>
              {items.map((i) => (
                <button key={i.id} className={selected.includes(i) ? 'on' : ''} title={i.id}
                  onClick={() => { const next = toggle(selected.map((x) => x.id), i.id); if (next.length) onPatch({ source_item_ids: next }); }}>
                  <TypeIcon id={i.typeId} size={16} />{i.quantity > 1 ? ` ${i.quantity}×` : ''} {ds.name(i.typeId)}
                </button>
              ))}
              {!items.length && <span className="muted">{t('This fit has nothing that acts on other ships.')}</span>}
            </div>
          )}
          {r.kind !== 'command' && (
            <div className="row">
              <label>{t('Distance')} <Num min={0} value={r.distance_m == null ? undefined : r.distance_m / 1000} placeholder="0" onCommit={(v) => onPatch({ distance_m: v == null ? undefined : v * 1000 })} /> km</label>
              {stack > 1 && <label title={t('How many ships of the stack act on one target. Empty = all of them.')}>{t('Ships per target')} <Num min={0} value={r.amount} placeholder={String(stack)} onCommit={(v) => onPatch({ amount: v })} /></label>}
              {r.kind === 'attack' && <>
                <label title={t('Speed of the target in percent of its maximum. Empty = standing still.')}>{t('Target speed')} <Num min={0} value={r.params?.tgt_speed_pct as number | undefined} placeholder="0" onCommit={(v) => onPatch({ params: withParam(r, 'tgt_speed_pct', v) })} /> %</label>
                <label title={t('Direction of the target: 0° = away from the attacker, 90° = across its line of fire.')}>{t('Target angle')} <Num value={r.params?.tgt_angle_deg as number | undefined} placeholder="0" onCommit={(v) => onPatch({ params: withParam(r, 'tgt_angle_deg', v) })} />°</label>
              </>}
              {r.kind === 'project' && (r.area || selected.some((i) => i.area)) && (
                <label title={t('Hits every target at once, like a burst projector.')}><input type="checkbox" checked={!!r.area} onChange={(e) => onPatch({ area: e.target.checked || undefined })} /> {t('Area effect')}</label>
              )}
            </div>
          )}
          <input value={r.notes ?? ''} placeholder={t('notes')} onChange={(e) => onPatch({ notes: e.target.value || undefined })} />
        </div>
      )}
    </div>
  );
}
const withParam = (r: GroupRelation, key: string, v: number | undefined) => {
  const params = { ...r.params };
  if (v == null) delete params[key]; else params[key] = v;
  return Object.keys(params).length ? params : undefined;
};

export function Groups({ ds, lib, groupId, wsId, engine, onLib, onSelect, onOpenFit }: {
  ds: Dataset; lib: Library; groupId: string | null; wsId: string; engine: Engine | null;
  onLib: (lib: Library) => void; onSelect: (id: string | null) => void; onOpenFit: (id: string, variant?: string) => void;
}) {
  const group: Group | null = groupId ? lib.groups[groupId] ?? null : null;
  const fits = useMemo(() => Object.values(filterWorkspace(lib, wsId).fits).sort((a, b) => a.name.localeCompare(b.name)), [lib, wsId]);
  const groups = useMemo(() => Object.values(lib.groups ?? {}).filter((g) => entityWs(lib, g.id) === wsId)
    .sort((a, b) => a.name.localeCompare(b.name)), [lib, wsId]);
  const { compiled, outcome, busy } = useOutcome(lib, group, engine);
  const summary = useMemo(() => (outcome?.response ? summarizeGroup(outcome.compiled, outcome.response) : null), [outcome]);
  const rows = useMemo(() => new Map((outcome?.response?.results ?? []).map((r) => [r.id, r as { stats?: FitStats; error?: { code: string; message: string } }])), [outcome]);
  /** relation id -> target actor id -> damage per second that arrives */
  const dealt = useMemo(() => {
    const out = new Map<string, Map<string, number>>();
    for (const a of outcome?.compiled.attacks ?? []) {
      const results = rows.get(a.source)?.stats?.scenario_results as { id: string; dps?: number }[] | undefined;
      const dps = results?.find((s) => s.id === a.scenario_id)?.dps;
      if (dps != null) out.set(a.relation_id, (out.get(a.relation_id) ?? new Map<string, number>()).set(a.target, dps * a.amount));
    }
    return out;
  }, [outcome, rows]);

  const create = () => {
    const g = newGroupDoc(t('New configuration group'));
    onLib(setEntityWs(upsertGroup(lib, g), g.id, wsId));
    onSelect(g.id);
  };
  const del = () => {
    if (!group || !window.confirm(t('Delete this configuration group?'))) return;
    onLib(removeGroup(lib, group.id));
    onSelect(null);
  };

  const actors = new Map((group?.actors ?? []).map((a) => [a.id, a]));
  const name = (id: string) => {
    const a = actors.get(id);
    return a ? `${a.label || (lib.fits[a.fit_id] && fitTitle(lib.fits[a.fit_id], a.variant_id)) || t('(no fit)')}${countOf(a) > 1 ? ` ×${countOf(a)}` : ''}` : t('(removed)');
  };
  const itemName = (actorId: string, id: string) => {
    const typeId = sourceItems(ds, referencedFit(lib, actors.get(actorId)?.fit_id ?? '', actors.get(actorId)?.variant_id)).find((i) => i.id === id)?.typeId;
    return typeId ? ds.name(typeId) : id;
  };
  const addShip = (fitId: string, side: Side) => {
    const doc = lib.fits[fitId];
    if (!group || !doc) return;
    // relations select source items by id, so the fit needs them from now on
    const fixed = ensureItemIds(doc);
    const r = addGroupActor(fixed === doc ? lib : { ...lib, fits: { ...lib.fits, [fixed.id]: fixed } }, group.id, fitId, doc.name);
    onLib(side === 'hostile' ? updateGroupActor(r.lib, group.id, r.actorId, { side }) : r.lib);
  };

  const card = (a: GroupActor) => {
    const g = group!;
    const doc: FitDoc | undefined = lib.fits[a.fit_id];
    const own = referencedFit(lib, a.fit_id, a.variant_id);
    const row = rows.get(a.id);
    const patch = (p: Partial<GroupActor>) => onLib(updateGroupActor(lib, g.id, a.id, p));
    const items = sourceItems(ds, own);
    const engagement = summary?.engagements.find((e) => e.target === a.id);
    const incoming = g.relations.filter((r) => r.enabled !== false && r.kind !== 'attack' && r.targets.includes(a.id));
    const paperDps = row?.stats ? metric('dps')!.get(row.stats) : null;
    const drafts: [RelationDraft, string, boolean][] = [
      ['attack', t('+ Attack'), !!paperDps], ['support', t('+ Support'), items.some((i) => i.use === 'support')],
      ['ewar', t('+ Ewar'), items.some((i) => i.use === 'ewar')], ['command', t('+ Command'), !!own && hasBursts(ds, own)],
    ];
    return (
      <div key={a.id} className="fleet-card" data-actor={a.id}>
        <div className="fleet-card-head">
          <Num min={1} width={44} title={t('Number of identical ships')} value={a.count ?? 1} onCommit={(v) => patch({ count: v === 1 ? undefined : v })} />
          {doc && <TypeIcon id={(own ?? doc).fit.ship.type_id} size={24} render />}
          <InlineEdit className="fleet-name" value={a.label ?? doc?.name ?? ''} placeholder={t('Label')} onCommit={(label) => patch({ label: label || undefined })} />
          {a.role && <span className="fleet-role">{a.role}</span>}
          <span className="right">
            <button className="mini" title={t('Move to the other side')} onClick={() => patch({ side: sideOf(a) === 'hostile' ? undefined : 'hostile' })}>⇄</button>
            <button className="mini" title={t('Open fit')} disabled={!doc} onClick={() => onOpenFit(a.fit_id, a.variant_id)}>↗</button>
            <button className="mini" title={t('Remove ship')} onClick={() => onLib(removeGroupActor(lib, g.id, a.id))}>×</button>
          </span>
        </div>
        <select className="fleet-fit" aria-label={t('Fit')} value={doc ? a.fit_id : ''} onChange={(e) => patch({ fit_id: e.target.value, variant_id: undefined })}>
          {!doc && <option value="">{t('(select fit)')}</option>}
          {fits.map((f) => <option key={f.id} value={f.id}>{ds.name(f.fit.ship.type_id)} · {fitName(f)}</option>)}
          {doc && !fits.includes(doc) && <option value={doc.id}>{ds.name(doc.fit.ship.type_id)} · {fitName(doc)}</option>}
        </select>
        {doc && !!(doc.variants?.length || a.variant_id) && (
          <select className="fleet-variant" aria-label={t('Variant')} value={a.variant_id ?? ''} onChange={(e) => patch({ variant_id: e.target.value || undefined })}>
            {[undefined, ...(doc.variants ?? []).map((v) => v.id)].map((id) => <option key={id ?? ''} value={id ?? ''}>{partName(doc, id)}</option>)}
            {!own && <option value={a.variant_id}>{t('(deleted)')}</option>}
          </select>
        )}
        {row?.error ? <div className="error">{row.error.code}: {row.error.message}</div> : (
          <div className="fleet-stats">
            {CARD_METRICS.map((k) => { const m = metric(k)!; const v = row?.stats ? m.get(row.stats) : null; return (
              <span key={k}><i>{t(m.label)}</i> {v == null ? '—' : fmt(v, m.digits > 1 ? 1 : m.digits)}{m.unit === '%' && v != null ? '%' : ''}</span>
            ); })}
            {row?.stats?.capacitor && (row.stats.capacitor.stable
              ? <span><i>{t('Cap stable at')}</i> {fmt(row.stats.capacitor.stable_percent, 0)}%</span>
              : <span className="fleet-cap-out"><i>{t('Cap lasts')}</i> {row.stats.capacitor.depletes_in_s != null ? seconds(row.stats.capacitor.depletes_in_s) : '—'}</span>)}
          </div>
        )}
        {engagement && (
          <div className={`fleet-hit ${engagement.holds ? 'holds' : 'dies'}`}>
            {fill(t('Takes {dps} DPS, repairs {repair}/s'), { dps: fmt(engagement.dps, 0), repair: fmt(engagement.repair, 0) })}
            <b>{engagement.holds ? t('Holds') : engagement.time_to_kill_s != null ? fill(t('Dies in about {time}'), { time: seconds(engagement.time_to_kill_s) }) : '—'}</b>
          </div>
        )}
        {!!incoming.length && <div className="muted">{t('Affected by')}: {[...new Set(incoming.map((r) => name(r.source)))].join(', ')}</div>}
        {g.relations.filter((r) => r.source === a.id).map((r) => (
          <RelationRow key={r.id} ds={ds} relation={r} source={a} group={g} items={items} name={name} dealt={dealt.get(r.id) ?? new Map()}
            onPatch={(p) => onLib(updateGroupRelation(lib, g.id, r.id, p))} onRemove={() => onLib(removeGroupRelation(lib, g.id, r.id))} />
        ))}
        <div className="chips fleet-add">
          {drafts.filter(([, , can]) => can).map(([draft, label]) => {
            const next = draftRelation(ds, lib, g, a, draft);
            return <button key={draft} className={`mini add-${draft}`} disabled={!next} title={next ? undefined : t('Add a ship that can be its target first.')}
              onClick={() => next && onLib(upsertGroupRelation(lib, g.id, next))}>{label}</button>;
          })}
        </div>
      </div>
    );
  };

  const problems = compiled?.diagnostics.filter((d) => d.severity !== 'info') ?? [];
  const infos = compiled?.diagnostics.filter((d) => d.severity === 'info') ?? [];
  const messages = (list: GroupDiagnostic[]) => [...new Set(list.map((d) => explain(d, group!, name, itemName)))];
  return (
    <div className="groups-panel">
      <div className="row">
        <select className="group-sel" value={group?.id ?? ''} onChange={(e) => onSelect(e.target.value || null)}>
          <option value="">{groups.length ? t('(select group)') : t('(no groups in this workspace)')}</option>
          {groups.map((g) => <option key={g.id} value={g.id}>{g.name}</option>)}
        </select>
        <button className="group-new" onClick={create}>{t('New group')}</button>
        {group && <>
          <input className="group-name" aria-label={t('Name')} value={group.name} onChange={(e) => onLib(upsertGroup(lib, { ...group, name: e.target.value }))} />
          <input style={{ flex: 1, minWidth: 60 }} aria-label={t('Notes')} value={group.notes ?? ''} placeholder={t('notes')} onChange={(e) => onLib(upsertGroup(lib, { ...group, notes: e.target.value || undefined }))} />
          <span className="muted group-status">{busy ? t('Computing…') : outcome ? `${outcome.ms.toFixed(0)} ms` : ''}</span>
          <button className="group-del" onClick={del}>{t('Delete')}</button>
        </>}
      </div>
      {!group ? <p className="muted">{t('Pick a group, or create one. Put your ships on one side and an opponent on the other, then say who boosts, repairs, disrupts or attacks whom.')}</p> : (
        <>
          {outcome?.error && <div className="warnbox">⚠ {outcome.error}</div>}
          {messages(problems).map((s) => <div key={s} className="warnbox">⚠ {s}</div>)}
          <div className="fleet-lanes">
            {SIDES.map((side) => {
              const ships = group.actors.filter((a) => sideOf(a) === side);
              const total = summary?.sides.find((s) => s.side === side);
              return (
                <section key={side} className={`fleet-lane ${side}`}>
                  <h4>{side === 'friendly' ? t('Own fleet') : t('Opponents')}
                    {total && <span className="fleet-total">
                      <span><i>{t('Ships')}</i> {total.ships}</span><span><i>DPS</i> {fmt(total.dps, 0)}</span><span><i>EHP</i> {fmt(total.ehp, 0)}</span>
                      {total.min_speed != null && <span title={t('Speed of the slowest ship')}><i>{t('Slowest')}</i> {fmt(total.min_speed, 0)} m/s</span>}
                    </span>}
                  </h4>
                  {ships.map(card)}
                  <select className="fleet-add-ship" value="" disabled={!fits.length} onChange={(e) => addShip(e.target.value, side)}>
                    <option value="">{fits.length ? (side === 'friendly' ? t('+ Add a ship…') : t('+ Add an opponent…')) : t('No fits in this workspace yet')}</option>
                    {fits.map((f) => <option key={f.id} value={f.id}>{ds.name(f.fit.ship.type_id)} · {fitName(f)}</option>)}
                  </select>
                </section>
              );
            })}
          </div>
          {messages(infos).map((s) => <div key={s} className="hint">{s}</div>)}
          {!!summary?.engagements.length && <div className="hint">{t('Damage counts resistances, range, tracking and signature. The time is an estimate: hit points divided by damage minus sustained repairs. Remote repairs are assumed to keep running, so watch the capacitor of the ships that give them.')}</div>}
        </>
      )}
    </div>
  );
}
