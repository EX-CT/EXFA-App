import { useCallback, useEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent } from 'react';
import { loadSdePresets } from './data/sdePresets';
import { setUiLang, t } from './i18n';
import { Dataset } from './data/dataset';
import { createEngine, enginePricesLoad, type Engine, type FitStats } from './engine/adapter';
import { fetchLatestSnapshot, loadPriceSettings, savePriceSettings, PRICE_REFRESH_MS, SNAPSHOT_URL, type PriceSettings } from './data/prices';
import { importFit, setEngineFormatsRpc } from './formats';
import { addVariant, releaseVersion } from '@exfa/format';
import { applyMarketPick, newFit, patchFit, requestFor, uid, type FitDoc, type Library, type MarketMode, type MarketSelection, type ModState } from './fit/model';
import { setDocWs, workspacesOf } from './fit/library';
import { addOption } from './fit/alternatives';
import { fitKey, fitName, hasVariant, keysOf, openLoadout, partName, putOpen, removeVariant, splitKey } from './fit/levels';
import { useAppState } from './store';
import { CharacterEditor } from './ui/Character';
import { Fitting } from './ui/Fitting';
import { Graphs } from './ui/Graphs';
import { Compare } from './ui/Compare';
import { CompareStrip, type StripTab } from './ui/CompareStrip';
import { ImportExport } from './ui/ImportExport';
import { ItemInfo, Market, type InfoCtx } from './ui/Market';
import { FitBrowser } from './ui/FitBrowser';
import { Groups } from './ui/Groups';
import { PriceBox, type SnapshotState } from './ui/PriceBox';
import { Profiles } from './ui/Profiles';
import { Scenarios } from './ui/Scenarios';
import { About, type BuildInfo } from './ui/About';
import { Stats } from './ui/Stats';
import { Popover, Tabs } from './ui/common';
import { notify, ToastViewport } from './ui/notify';

const DEMO_EFT = `[Rifter, Demo Rifter]
Gyrostabilizer II
200mm Steel Plates II
Small Armor Repairer II

1MN Afterburner II
Warp Scrambler II
Stasis Webifier II

200mm AutoCannon II, Republic Fleet EMP S
200mm AutoCannon II, Republic Fleet EMP S
200mm AutoCannon II, Republic Fleet EMP S
[Empty High slot]

Small Projectile Burst Aerator I
Small Projectile Collision Accelerator I
[Empty Rig slot]
`;

export default function App() {
  const [state, update, storeStatus] = useAppState();
  const [ds, setDs] = useState<Dataset | null>(null);
  const [loadMsg, setLoadMsg] = useState(t('loading…'));
  const [engineStatus, setEngineStatus] = useState(t('starting engine…'));
  const engineRef = useRef<Engine | null>(null);
  const [engineReady, setEngineReady] = useState(0);
  const [datasetMs, setDatasetMs] = useState<number | null>(null);
  const [engineMs, setEngineMs] = useState<number | null>(null);
  const [firstCalcMs, setFirstCalcMs] = useState<number | null>(null);
  const firstCalcSeen = useRef(false);
  const [stats, setStats] = useState<FitStats | null>(null);
  const [calcErr, setCalcErr] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [ms, setMs] = useState<number | null>(null);
  const [left, setLeft] = useState<'market' | 'fits' | 'char' | 'profiles'>('market');
  const [dockTab, setDockTab] = useState<'strip' | 'graphs' | 'compare' | 'import-export' | 'groups'>('strip');
  const [groupId, setGroupId] = useState<string | null>(null);
  const [stripTab, setStripTab] = useState<StripTab>('variations');
  const [sel, setSel] = useState<MarketSelection>(null);
  const [candidateId, setCandidateId] = useState<number | null>(null);
  const [infoState, setInfoState] = useState<{ id: number; ctx?: InfoCtx } | null>(null);
  const [fitted, setFitted] = useState<Record<string, number> | null | undefined>(undefined);
  const [fittedNote, setFittedNote] = useState<string | undefined>(undefined);
  const setInfo = (id: number | null, ctx?: InfoCtx) => setInfoState(id == null ? null : { id, ctx });
  const [locate, setLocate] = useState<{ id: number; n: number } | null>(null);
  // Pyfa-parity: a click on a fitted/market item fills the info pane AND reveals it in the
  // market tree (left column switches to Market, group expanded, row highlighted).
  const locateType = (id: number, ctx?: InfoCtx) => { setInfo(id, ctx); setLeft('market'); setLocate({ id, n: Date.now() }); };
  /** Swap the fitted module named by the info ctx to another variation (all group members). */
  const swapInfoType = (v: number) => {
    const ctx = infoState?.ctx;
    if (!fit || ctx?.module == null) return;
    const cur = fit.fit.modules[ctx.module];
    const members = cur?.group != null
      ? new Set(fit.fit.modules.map((m, i) => (m.group === cur.group ? i : -1)).filter((i) => i >= 0))
      : new Set([ctx.module]);
    setFit(patchFit(fit, { modules: fit.fit.modules.map((m, i) => (members.has(i) ? { ...m, type_id: v, mutation: null } : m)) }));
    setInfo(v, ctx);
  };
  const [build, setBuild] = useState<BuildInfo | null>(null);
  useEffect(() => { fetch(`${import.meta.env.BASE_URL}build-info.json`).then((r) => (r.ok ? r.json() : null)).then(setBuild, () => {}); }, []);
  // SDE-derived NPC damage / target profiles (EXFA-Data presets.json) join the built-in profiles (not persisted).
  useEffect(() => { loadSdePresets().then((p) => update((s) => ({ ...s, lib: { ...s.lib,
    damage_patterns: { ...s.lib.damage_patterns, ...Object.fromEntries(p.damage.map((d) => [d.id, d])) },
    target_profiles: { ...s.lib.target_profiles, ...Object.fromEntries(p.targets.map((t) => [t.id, t])) } } }))); }, [update]);
  const [addProjected, setAddProjected] = useState(false);
  // prices (engine price block, docs/23): local "my prices" overrides + optional injected latest market snapshot
  const [priceSet, setPriceSetState] = useState<PriceSettings>(() => loadPriceSettings());
  const setPriceSet = useCallback((s: PriceSettings) => { savePriceSettings(s); setPriceSetState(s); }, []);
  const [snapState, setSnapState] = useState<SnapshotState>({ state: 'off' });
  const [pricesVer, setPricesVer] = useState(0);
  const injectedSnapId = useRef<string | null>(null);
  const { lib, settings } = state;
  // `doc` is the whole document; `fit` the same with the open variant as its main, which is what the rest of the page
  // shows and changes. `setFit` writes it back to where it belongs, `saveDoc` replaces a whole document.
  const doc = settings.activeFitId ? lib.fits[settings.activeFitId] ?? null : null;
  const variant = hasVariant(doc, settings.activeVariant) ? settings.activeVariant : null;
  const fit = useMemo(() => doc && openLoadout(doc, variant), [doc, variant]);
  const openFit = useCallback((id: string | null, own: string | null = null) => update((s) => ({ ...s, settings: { ...s.settings, activeFitId: id, activeVariant: own } })), [update]);
  // Active workspace (docs/27 §5.4): falls back to 'default' when the saved id was deleted.
  const wsId = workspacesOf(lib).some((w) => w.id === settings.activeWorkspace) ? settings.activeWorkspace : 'default';
  const openGroup = (id: string) => { setGroupId(id); setDockTab('groups'); };
  useEffect(() => { setSel(null); setCandidateId(null); setStripTab('variations'); }, [fit?.id, variant]);

  // Dataset and Engine initialize independently so the shell can report each startup phase.
  useEffect(() => {
    const started = performance.now();
    Dataset.load(settings.engine.datasetUrl, setLoadMsg).then((d) => {
      d.lang = settings.lang;
      setDatasetMs(performance.now() - started);
      setDs(d);
    }, (e) => setLoadMsg(`${t('failed to load dataset')}: ${e.message}`));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // The single Engine WASM worker owns calc, graph, price and format RPCs.
  const ecfg = settings.engine;
  useEffect(() => {
    const eng = createEngine(ecfg);
    engineRef.current = eng;
    const started = performance.now();
    let alive = true;
    setEngineStatus(t('starting engine…'));
    eng.init().then((s) => {
      if (!alive) return;
      setEngineMs(performance.now() - started);
      setEngineStatus(`${t('Ready')}: ${s}`);
      if (eng.rpcRaw) setEngineFormatsRpc((method, params) => eng.rpcRaw!(method, params));
      setEngineReady((n) => n + 1);
      (window as any).__eveEngine = eng;
    }, (e) => alive && setEngineStatus(`${t('Error')}: ${eng.info.id}: ${e.message}`));
    return () => { alive = false; eng.dispose(); };
  }, [ecfg.datasetUrl, ecfg.wasmUrl]);

  const setLib = useCallback((l: Library) => update((s) => ({ ...s, lib: l })), [update]);
  // undo / redo per fit (rapid changes such as slider drags are coalesced)
  const stateRef = useRef(state); stateRef.current = state;
  const hist = useRef<Record<string, { past: FitDoc[]; future: FitDoc[]; at: number }>>({});
  const [, setHistTick] = useState(0);
  const store = useCallback((id: string, change: (doc: FitDoc | undefined) => FitDoc, checkpoint = false) => {
    const prev = stateRef.current.lib.fits[id];
    const h = (hist.current[id] ??= { past: [], future: [], at: 0 });
    const now = Date.now();
    if (prev && (checkpoint || now - h.at > 400)) { h.past.push(prev); if (h.past.length > 100) h.past.shift(); }
    h.at = now; h.future = [];
    update((s) => ({ ...s, lib: { ...s.lib, fits: { ...s.lib.fits, [id]: change(s.lib.fits[id]) } } }));
    setHistTick((x) => x + 1);
  }, [update]);
  // Every save keeps the fit from before in the history of the main or variant (format recordHistory groups rapid edits).
  const saveDoc = useCallback((f: FitDoc, checkpoint = true) => store(f.id, (held) => (held ? putOpen(held, null, f) : f), checkpoint), [store]);
  const setFit = useCallback((f: FitDoc, checkpoint = false) => {
    const { activeVariant } = stateRef.current.settings;
    store(f.id, (held) => (held ? putOpen(held, hasVariant(held, activeVariant) ? activeVariant : null, f) : f), checkpoint);
  }, [store]);
  const undoRedo = useCallback((dir: 'undo' | 'redo') => {
    const id = stateRef.current.settings.activeFitId;
    const cur = id ? stateRef.current.lib.fits[id] : null;
    const h = id ? hist.current[id] : null;
    if (!cur || !h) return;
    const from = dir === 'undo' ? h.past : h.future, to = dir === 'undo' ? h.future : h.past;
    const f = from.pop();
    if (!f) return;
    to.push(cur); h.at = 0;
    update((s) => ({ ...s, lib: { ...s.lib, fits: { ...s.lib.fits, [f.id]: { ...f, modified: new Date().toISOString() } } } })); setHistTick((x) => x + 1);
  }, [update]);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const typing = (e.target as HTMLElement)?.closest?.('input, textarea, select, [contenteditable=true]');
      if (e.key === 'Escape') { setSel(null); return; }
      if (!typing && !(e.ctrlKey || e.metaKey)) {
        const modes: Record<string, MarketMode> = { q: 'smart', w: 'replace', e: 'add' };
        const mode = modes[e.key.toLowerCase()];
        if (mode) { update((s) => ({ ...s, settings: { ...s.settings, marketMode: mode } })); return; }
      }
      if (!(e.ctrlKey || e.metaKey) || typing) return;
      const k = e.key.toLowerCase();
      if (k === 'z' && !e.shiftKey) { e.preventDefault(); undoRedo('undo'); }
      else if (k === 'y' || (k === 'z' && e.shiftKey)) { e.preventDefault(); undoRedo('redo'); }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [undoRedo, update]);
  const addFit = useCallback((f: FitDoc) => { const now = new Date().toISOString(); f = { ...f, created: f.created ?? now, modified: f.modified ?? now }; update((s) => ({ ...s, lib: { ...s.lib, fits: { ...s.lib.fits, [f.id]: setDocWs(f, s.settings.activeWorkspace) } }, settings: { ...s.settings, activeFitId: f.id, activeVariant: null } })); }, [update]);

  // First visit / share link: format input is parsed by the Engine worker before the first calc.
  useEffect(() => {
    if (!ds || !engineReady || storeStatus.kind === 'loading') return;
    let alive = true;
    void (async () => {
      const q = new URLSearchParams(location.search);
      try {
        if (q.get('dna')) { const imported = await importFit(ds, q.get('dna')!, 'dna'); if (alive) addFit(imported); return; }
        if (q.get('eft')) { const imported = await importFit(ds, q.get('eft')!, 'eft'); if (alive) addFit(imported); return; }
        const current = stateRef.current;
        if (!Object.keys(current.lib.fits).length) { const demo = await importFit(ds, DEMO_EFT, 'eft'); if (alive) addFit(demo); }
        else if (!current.settings.activeFitId || !current.lib.fits[current.settings.activeFitId]) {
          update((s) => ({ ...s, settings: { ...s.settings, activeFitId: Object.keys(s.lib.fits)[0], activeVariant: null } }));
        }
      } catch (e) {
        if (alive) setLoadMsg(`${t('failed to load fit')}: ${(e as Error).message}`);
      }
    })();
    return () => { alive = false; };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ds, engineReady, storeStatus.kind]);

  const request = useMemo(() => {
    if (!fit) return null;
    const r = requestFor(lib, fit);
    return { ...r, options: { ...(r.options as object), price: true }, ...(priceSet.mine.length ? { price_overrides: priceSet.mine } : {}) };
  }, [fit, lib, priceSet.mine]);
  const reqJson = useMemo(() => JSON.stringify(request), [request]);

  // stateless calc on every change (debounced, latest wins)
  const seq = useRef(0);
  useEffect(() => {
    const my = ++seq.current;
    if (!request) {
      setStats(null); setCalcErr(null); setBusy(false); setMs(0);
      (window as any).__lastStats = null; (window as any).__lastStatsFit = null; (window as any).__lastRequest = null;
      return;
    }
    if (!engineReady || !engineRef.current) return;
    const fitId = settings.activeFitId;
    const t = setTimeout(() => {
      setBusy(true);
      const t0 = performance.now();
      Promise.resolve(engineRef.current!.calc(request)).then((r) => {
        if (my !== seq.current) return;
        const elapsed = performance.now() - t0;
        setStats(r as FitStats); setCalcErr(null); setMs(elapsed); setBusy(false);
        if (!firstCalcSeen.current) { firstCalcSeen.current = true; setFirstCalcMs(elapsed); }
        (window as any).__lastStats = r; (window as any).__lastStatsFit = fitId; (window as any).__lastRequest = request;
      }, (e) => { if (my === seq.current) { setCalcErr(e.message); setBusy(false); } });
    }, 60);
    return () => clearTimeout(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [reqJson, engineReady, settings.activeFitId, pricesVer]);

  // "update prices": inject the latest EXFA-Data snapshot into the engine session (prices_load); off = the
  // snapshot embedded in the engine. While enabled the deployed snapshot is re-fetched hourly and re-injected
  // when it changed; a failed re-poll keeps the previously injected snapshot.
  useEffect(() => {
    const eng = engineRef.current;
    if (!engineReady || !eng) { setSnapState({ state: 'off' }); return; }
    let alive = true;
    if (!priceSet.update) {
      setSnapState({ state: 'off' });
      injectedSnapId.current = null;
      enginePricesLoad(eng, null).then(() => alive && setPricesVer((v) => v + 1), () => {});
      return () => { alive = false; };
    }
    const pull = async (fresh: boolean) => {
      try {
        const snap = await fetchLatestSnapshot(SNAPSHOT_URL, fresh);
        if (!alive) return;
        const changed = snap.id !== injectedSnapId.current;
        if (changed && !(await enginePricesLoad(eng, snap.data))) throw new Error(t('this engine cannot load prices'));
        injectedSnapId.current = snap.id;
        setSnapState({ state: 'loaded', snap, at: Date.now() });
        if (changed) setPricesVer((v) => v + 1);
      } catch (e) {
        if (alive) setSnapState((s) => (s.state === 'loaded' ? { ...s, err: (e as Error).message } : { state: 'error', error: (e as Error).message }));
      }
    };
    setSnapState((s) => (s.state === 'loaded' ? s : { state: 'loading' }));
    pull(false);
    const iv = setInterval(() => pull(true), PRICE_REFRESH_MS);
    return () => { alive = false; clearInterval(iv); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [engineReady, priceSet.update]);

  // "Show info" on a fitted item: one extra calc with include_attributes=all
  useEffect(() => {
    const ctx = infoState?.ctx;
    if (!ctx || !request || !engineRef.current) { setFitted(undefined); return; }
    setFitted(null); setFittedNote(undefined);
    (window as any).__lastInfoCtx = ctx;
    const req = { ...request, options: { ...(request as { options: object }).options, include_attributes: 'all' } };
    let live = true;
    engineRef.current.calc(req).then((r) => {
      if (!live) return;
      const a = (r as { attributes?: { ship?: Record<string, number>; modules?: { module_index?: number; attributes?: Record<string, number> }[]; drones?: { drone_index?: number; attributes?: Record<string, number> }[] } }).attributes;
      let v: Record<string, number> | undefined;
      if (ctx.ship) v = a?.ship;
      else if (ctx.module != null) v = (a?.modules ?? []).find((m, i) => (m.module_index ?? i) === ctx.module)?.attributes;
      else if (ctx.drone != null) v = (a?.drones ?? []).find((m, i) => (m.drone_index ?? i) === ctx.drone)?.attributes;
      if (v) setFitted(v); else { setFitted(null); setFittedNote(t('this engine did not return fitted attribute values')); }
    }, (e) => { if (live) { setFitted(null); setFittedNote(`${t('fitted values unavailable')}: ${e.message}`); } });
    return () => { live = false; };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [infoState, reqJson]);

  const previewPick = (id: number) => {
    setCandidateId(id);
    setDockTab('strip');
  };
  const pick = (id: number, mode: MarketMode = settings.marketMode) => {
    if (!ds) return;
    if (!fit) {
      if (ds.isShip(id)) addFit(newFit(id, `${ds.name(id, 'en')} fit`));
      else setInfo(id);
      setCandidateId(null);
      return;
    }
    const result = applyMarketPick(ds, fit, sel, id, mode);
    if (result.note?.kind === 'warning') {
      const messages: Record<string, string> = {
        'select-same-slot': 'Select a same-slot module first.',
        'slot-mismatch': 'Slot mismatch; this module cannot replace the selection.',
        'cannot-fit': 'This item cannot be added to the fit.',
      };
      notify({ kind: 'warn', text: t(messages[result.note.reason]) });
      return;
    }
    if (result.note?.kind === 'new-ship') addFit({ ...result.fit, id: uid() });
    else if (result.fit !== fit) setFit(result.fit, true);
    setSel(result.sel);
    let message = '';
    if (result.note?.kind === 'replaced') {
      message = `${t('Replaced')} ×${result.note.count} ${ds.name(result.note.from)} → ${ds.name(result.note.to)} · ${t('Ctrl+Z to undo')}`;
    } else if (result.note?.kind === 'added') message = `${t('Added')} ${ds.name(result.note.typeId)}`;
    else if (result.note?.kind === 'loaded') message = `${t('Loaded')} ${ds.name(result.note.typeId)}`;
    else if (result.note?.kind === 'new-ship') message = `${t('New fit')}: ${ds.name(id)}`;
    if (message) notify({ kind: 'ok', text: message, action: result.note?.kind === 'new-ship' ? undefined : { label: t('Undo'), onClick: () => undoRedo('undo') } });
    setCandidateId(null);
  };
  const selectFitted = (id: number, selection: MarketSelection, ctx?: InfoCtx) => {
    setSel((current) => current?.list === selection?.list && current?.index === selection?.index ? null : selection);
    locateType(id, ctx);
    setStripTab('variations');
    setDockTab('strip');
  };
  const openVariations = (id: number, selection: MarketSelection, ctx?: InfoCtx) => {
    setSel(selection);
    locateType(id, ctx);
    setStripTab('variations');
    setDockTab('strip');
  };
  const openAlternatives = (id: number, selection: MarketSelection, ctx?: InfoCtx) => {
    setSel(selection);
    locateType(id, ctx);
    setStripTab('alternatives');
    setDockTab('strip');
  };
  /** "+ Alternative": lets the row's type stand in for the selected item. */
  const addAlternativeOption = (typeId: number) => {
    if (!ds || !fit || !sel) return;
    setFit(addOption(ds, fit, sel, typeId), true);
    notify({ kind: 'ok', text: `${t('Alternatives')}: + ${ds.name(typeId)}`, action: { label: t('Undo'), onClick: () => undoRedo('undo') } });
  };
  const undoAction = { label: t('Undo'), onClick: () => undoRedo('undo') };
  const newVariant = (name: string) => {
    if (!doc) return;
    const next = addVariant(doc, name, variant);
    saveDoc(next);
    openFit(doc.id, next.variants!.at(-1)!.id);
    notify({ kind: 'ok', text: `${t('New variant')}: ${name}`, action: undoAction });
  };
  const dropVariant = (id: string) => {
    if (!doc) return;
    const name = partName(doc, id);
    saveDoc(removeVariant(doc, id));
    openFit(doc.id);
    notify({ kind: 'ok', text: t('Deleted “{name}”').replace('{name}', () => name), action: undoAction });
  };
  const release = () => {
    if (!fit) return;
    const next = releaseVersion(fit);
    setFit(next, true);
    notify({ kind: 'ok', text: `${t('Kept as')} ${next.versions!.at(-1)!.name}`, action: undoAction });
  };
  const [compared, setCompared] = useState<string[] | null>(null);
  const writeBackAdjustments = () => {
    if (!fit || !stats?.adjustments?.length) return;
    const previous = fit;
    let nf = { ...fit.fit };
    let count = 0;
    const implants = new Set<number>(), boosters = new Set<number>();
    for (const adjustment of stats.adjustments as { code: string; path: string; to: unknown }[]) {
      let match: RegExpMatchArray | null;
      if (adjustment.code === 'STATE_CLAMPED' && (match = adjustment.path.match(/^\/modules\/(\d+)\/state$/))) {
        const index = Number(match[1]), state = adjustment.to as ModState;
        if (nf.modules[index] && nf.modules[index].state !== state) {
          nf = { ...nf, modules: nf.modules.map((m, i) => i === index ? { ...m, state } : m) }; count++;
        }
      } else if (adjustment.code === 'FIGHTER_QUANTITY_CLAMPED' && (match = adjustment.path.match(/^\/fighters\/(\d+)\/quantity$/))) {
        const index = Number(match[1]), quantity = Number(adjustment.to);
        if (nf.fighters[index] && nf.fighters[index].quantity !== quantity) {
          nf = { ...nf, fighters: nf.fighters.map((f, i) => i === index ? { ...f, quantity } : f) }; count++;
        }
      } else if (adjustment.code === 'FIGHTER_QUANTITY_CLAMPED' && (match = adjustment.path.match(/^\/projected\/(\d+)\/fighter\/quantity$/))) {
        const index = Number(match[1]), quantity = Number(adjustment.to);
        if (nf.projected[index]?.kind === 'fighter' && nf.projected[index].quantity !== quantity) {
          nf = { ...nf, projected: nf.projected.map((p, i) => i === index && p.kind === 'fighter' ? { ...p, quantity } : p) }; count++;
        }
      } else if (adjustment.code === 'SLOT_OCCUPIED_SKIPPED' && (match = adjustment.path.match(/^\/implants\/(\d+)$/))) {
        implants.add(Number(match[1]));
      } else if (adjustment.code === 'SLOT_OCCUPIED_SKIPPED' && (match = adjustment.path.match(/^\/boosters\/(\d+)\/type_id$/))) {
        boosters.add(Number(match[1]));
      } else if (adjustment.code === 'MODE_DEFAULTED' && adjustment.path === '/ship/mode_type_id') {
        const mode = adjustment.to == null ? null : Number(adjustment.to);
        if (nf.ship.mode_type_id !== mode) { nf = { ...nf, ship: { ...nf.ship, mode_type_id: mode } }; count++; }
      } else if (adjustment.code === 'SECURITY_DEFAULTED' && adjustment.path === '/environment/system_security') {
        if (nf.environment.system_security !== null) { nf = { ...nf, environment: { ...nf.environment, system_security: null } }; count++; }
      }
    }
    if (implants.size) {
      const remaining = nf.implants.filter((_, i) => !implants.has(i));
      count += nf.implants.length - remaining.length;
      nf = { ...nf, implants: remaining };
    }
    if (boosters.size) {
      const remaining = nf.boosters.filter((_, i) => !boosters.has(i));
      count += nf.boosters.length - remaining.length;
      nf = { ...nf, boosters: remaining };
    }
    if (!count) return;
    setFit({ ...fit, fit: nf });
    const text = count === 1
      ? t('Applied one correction to the fit')
      : t('Applied {n} corrections to the fit').replace('{n}', String(count));
    notify({ kind: 'info', text, ms: 6000,
      action: { label: t('Undo'), onClick: () => setFit(previous) } });
  };

  const [aboutOpen, setAboutOpen] = useState(false);
  const setLang = (l: 'en' | 'zh') => { if (ds) ds.lang = l; update((s) => ({ ...s, settings: { ...s.settings, lang: l } })); };
  if (ds) ds.lang = settings.lang;
  setUiLang(settings.lang);
  const dockKey = dockTab === 'groups' ? 'groupsHeight' : 'dockHeight';
  const setDockHeight = (height: number) => update((s) => ({ ...s, settings: { ...s.settings, [dockKey]: height } }));
  const setInfoHeight = (infoHeight: number) => update((s) => ({ ...s, settings: { ...s.settings, infoHeight } }));
  const updateSettings = (patch: Partial<typeof settings>) => update((s) => ({ ...s, settings: { ...s.settings, ...patch } }));
  const beginResize = (e: ReactPointerEvent<HTMLDivElement>, area: 'dock' | 'info') => {
    e.preventDefault();
    const box = document.querySelector(area === 'dock' ? '.center' : '.left');
    if (!box) return;
    const startY = e.clientY, rect = box.getBoundingClientRect();
    const start = area === 'dock' ? settings[dockKey] : settings.infoHeight;
    const move = (ev: globalThis.PointerEvent) => {
      const delta = startY - ev.clientY;
      if (area === 'dock') setDockHeight(Math.max(18, Math.min(dockTab === 'groups' ? 92 : 76, start + delta / rect.height * 100)));
      else setInfoHeight(Math.max(96, Math.min(rect.height * 0.62, start + delta)));
    };
    const end = () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', end);
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', end, { once: true });
  };
  const phase = firstCalcMs != null ? 'ready' : !datasetMs ? 'dataset' : !engineMs ? 'engine' : 'calc';
  const progress = phase === 'ready' ? 100 : phase === 'dataset' ? 18 : phase === 'engine' ? 52 : 82;
  return (
    <div className="app">
      <header>
        <div className="brand-wrap">
          <button className="brand" onClick={() => setAboutOpen((open) => !open)} aria-label={t('About EXFA')} aria-expanded={aboutOpen}>
            <img src={`${import.meta.env.BASE_URL}exfa-32.png`} alt="" />EXFA
          </button>
          {ds && <Popover open={aboutOpen} onClose={() => setAboutOpen(false)} className="about-popover">
            <About status={engineStatus} st={stats} ds={ds} build={build} datasetMs={datasetMs} engineMs={engineMs} firstCalcMs={firstCalcMs} />
          </Popover>}
        </div>
        <span className="header-meta">{ds ? `SDE ${ds.build}${ds.raw.dataset_revision ? ` r${ds.raw.dataset_revision}` : ''} · ${engineStatus}` : `${loadMsg} · ${engineStatus}`}</span>
        <div className="operation-mode" role="group" aria-label={t('Operation mode')}>
          {(['smart', 'replace', 'add'] as const).map((mode, i) => <button key={mode} className={settings.marketMode === mode ? 'on' : ''}
            aria-pressed={settings.marketMode === mode} onClick={() => update((s) => ({ ...s, settings: { ...s.settings, marketMode: mode } }))}>
            {t(({ smart: 'Smart', replace: 'Replace', add: 'Add' })[mode])} <kbd>{['Q', 'W', 'E'][i]}</kbd>
          </button>)}
        </div>
        <button className="undo" title={t('Undo (Ctrl+Z)')} disabled={!(fit && hist.current[fit.id]?.past.length)} onClick={() => undoRedo('undo')}>{t('↶ Undo')}</button>
        <button className="redo" title={t('Redo (Ctrl+Y)')} disabled={!(fit && hist.current[fit.id]?.future.length)} onClick={() => undoRedo('redo')}>{t('↷ Redo')}</button>
        <select value={settings.lang} onChange={(e) => setLang(e.target.value as 'en' | 'zh')}><option value="en">English</option><option value="zh">中文</option></select>
      </header>
      <div className={`startup-progress phase-${phase}`} aria-label={t('Startup progress')}
        title={t(phase === 'dataset' ? 'Loading dataset' : phase === 'engine' ? 'Starting Engine' : phase === 'calc' ? 'Calculating first fit' : 'Ready')}>
        <span style={{ width: `${progress}%` }} />
      </div>
      <main className={ds ? '' : 'starting'}>
        <aside className="left">
          <Tabs tabs={[[ 'market', t('Market')], ['fits', `${t('Fits')} (${Object.keys(lib.fits).length})`], ['char', t('Character')], ['profiles', t('Profiles')]]} value={left} onChange={setLeft} />
          <div className="leftbody">
          {!ds ? <div className="skeleton-list"><i /><i /><i /><i /><i /><i /><i /></div> : <>
          {left === 'market' && <Market ds={ds} engine={engineReady ? engineRef.current : null} onPick={pick} onPreview={previewPick} onInfo={setInfo} locate={locate} candidateId={candidateId} />}
          {left === 'fits' && <FitBrowser ds={ds} lib={lib} activeId={fit?.id ?? null} status={storeStatus}
            wsId={wsId} onWs={(id) => update((s) => ({ ...s, settings: { ...s.settings, activeWorkspace: id } }))} onOpenGroup={openGroup}
            activeVariant={variant} onOpen={openFit} onLib={setLib} onInfo={locateType} onSaveDoc={saveDoc} />}
          {left === 'char' && <CharacterEditor ds={ds} lib={lib} fit={fit} onLib={setLib} onFit={setFit} />}
          {left === 'profiles' && <Profiles lib={lib} fit={fit} onLib={setLib} onFit={setFit} />}
          </>}
          </div>
          <section className={`infobar${settings.infoCollapsed ? ' collapsed' : ''}`} style={{ height: settings.infoCollapsed ? 26 : settings.infoHeight }}>
            <div className="info-resize" onPointerDown={(e) => beginResize(e, 'info')} onDoubleClick={() => updateSettings({ infoCollapsed: !settings.infoCollapsed })} title={t('Drag to resize info pane')} />
            <div className="info-pane-head">
              <button className="mini" onClick={() => updateSettings({ infoCollapsed: !settings.infoCollapsed })}>{settings.infoCollapsed ? '▴' : '▾'}</button>
              <span>{t('Item info')}</span>
            </div>
            {!settings.infoCollapsed && (infoState != null && ds ? (
              <div className="info-pane-content">
                <ItemInfo ds={ds} id={infoState.id} ctx={infoState.ctx} fitted={fitted} fittedNote={fittedNote} onClose={() => setInfo(null)} onShow={setInfo} onSwap={fit ? swapInfoType : undefined}
                  overrides={fit ? Object.fromEntries((fit.fit.overrides ?? []).filter((o) => o.type_id === infoState.id).map((o) => [o.attribute_id, o.value])) : undefined}
                  onOverride={fit ? (a, v) => setFit(patchFit(fit, { overrides: [...(fit.fit.overrides ?? []).filter((o) => !(o.type_id === infoState.id && o.attribute_id === a)), ...(v == null ? [] : [{ type_id: infoState.id, attribute_id: a, value: v }])] })) : undefined} />
              </div>
            ) : <div className="info-empty muted">{t('Select an item to see details.')}</div>)}
          </section>
        </aside>
        <section className="center">
          <div className="fit-area">
            {!ds ? <div className="skeleton-fit"><i /><i /><i /><i /><i /><i /><i /><i /></div>
              : fit ? <Fitting ds={ds} fit={fit} lib={lib} stats={stats} onChange={setFit} onInfo={locateType} addProjected={addProjected} setAddProjected={setAddProjected}
                levels={{ variant, onVariant: (id) => openFit(fit.id, id), onAddVariant: newVariant, onRemoveVariant: dropVariant, onRelease: release,
                  onCompare: () => { setCompared(keysOf(fit)); setDockTab('compare'); },
                  onOpenRelative: (target) => (target.kind === 'group' ? openGroup(target.id) : openFit(target.id, target.variant ?? null)) }}
                selection={sel} onSelect={(id, selection, ctx) => selectFitted(id, selection, ctx)} onOpenVariations={(id, selection, ctx) => openVariations(id, selection, ctx)} onOpenAlternatives={(id, selection, ctx) => openAlternatives(id, selection, ctx)} />
                : <p className="muted">{t('No fit selected.')}</p>}
          </div>
          <div className="dock-resize" onPointerDown={(e) => beginResize(e, 'dock')} onDoubleClick={() => updateSettings({ dockCollapsed: !settings.dockCollapsed })} title={t('Drag to resize dock')} />
          <section className={`dock${settings.dockCollapsed ? ' collapsed' : ''}`} style={{ height: settings.dockCollapsed ? 26 : `${settings[dockKey]}%` }}>
            <div className="dock-head">
              <Tabs tabs={[
                ['strip', t('Compare strip')], ['graphs', t('Graphs')], ['compare', t('Fit compare')],
                ['groups', t('Groups')], ['import-export', t('Import-export')],
              ]} value={dockTab} onChange={setDockTab} />
              <button className="mini dock-collapse" onClick={() => updateSettings({ dockCollapsed: !settings.dockCollapsed })} title={settings.dockCollapsed ? t('Expand dock') : t('Collapse dock')}>{settings.dockCollapsed ? '▴' : '▾'}</button>
            </div>
            {!settings.dockCollapsed && <div className="dock-content">
              {!ds ? <div className="skeleton-list"><i /><i /><i /><i /></div>
                : dockTab === 'strip' ? <CompareStrip ds={ds} fit={fit} lib={lib} engine={engineReady ? engineRef.current : null} stats={stats}
                  tab={stripTab} onTab={setStripTab}
                  sel={sel} candidateId={candidateId} mode={settings.marketMode} pins={settings.metricPins} priceOverrides={priceSet.mine}
                  onTogglePin={(category, key) => update((s) => {
                    const current = s.settings.metricPins[category] ?? [];
                    const next = current.includes(key) ? current.filter((item) => item !== key) : [...current, key];
                    return { ...s, settings: { ...s.settings, metricPins: { ...s.settings.metricPins, [category]: next } } };
                  })}
                  onMarketApply={(id) => pick(id, settings.marketMode === 'replace' ? 'replace' : 'smart')}
                  onApplyFit={(next, label) => {
                    if (!fit) return;
                    setFit({ ...next, id: fit.id }, true);
                    notify({ kind: 'ok', text: `${t('Applied')} ${label} · ${t('Ctrl+Z to undo')}`,
                      action: { label: t('Undo'), onClick: () => undoRedo('undo') } });
                  }}
                  onAddAlternative={addAlternativeOption} />
                  : dockTab === 'graphs' ? fit
                    ? <Graphs key={fitKey(fit.id, variant)} st={stats} engine={engineReady ? engineRef.current : null} request={request} engineReady={engineReady} lib={lib} fitId={fit.id} fit={fit} variant={variant} />
                    : <p className="muted">{t('No fit selected.')}</p>
                    : dockTab === 'compare' ? <Compare key={compared?.join() ?? ''} ds={ds} lib={lib} chosen={compared} activeId={fit ? fitKey(fit.id, variant) : null} engine={engineReady ? engineRef.current : null} onOpen={(key) => { const { fit_id, variant_id } = splitKey(key); openFit(fit_id, variant_id ?? null); setDockTab('strip'); }} />
                      : dockTab === 'groups' ? <Groups ds={ds} lib={lib} groupId={groupId} wsId={wsId} engine={engineReady ? engineRef.current : null}
                        onLib={setLib} onSelect={setGroupId} onOpenFit={openFit} />
                        : dockTab === 'import-export' ? <ImportExport ds={ds} fit={fit && { ...fit, name: variant ? `${fitName(fit)} · ${partName(fit, variant)}` : fit.name }} lib={lib} stats={stats} wsId={wsId}
                        calc={engineReady && engineRef.current ? (r) => engineRef.current!.calc(r) : null}
                        onImport={(f) => addFit(f)} onLib={setLib} />
                        : <p className="muted">{t('No fit selected.')}</p>}
            </div>}
          </section>
        </section>
      <aside className="right">{!ds ? <div className="skeleton-list"><i /><i /><i /><i /><i /><i /></div>
        : fit ? <>
          <Stats st={stats} busy={busy} ms={ms} error={calcErr} ds={ds} fit={fit} onWriteBack={writeBackAdjustments} />
          <Scenarios lib={lib} fit={fit} stats={stats} onFit={setFit} />
          <PriceBox ds={ds} st={stats} settings={priceSet} onSettings={setPriceSet} snapshot={snapState} />
        </> : <p className="muted">{t('No fit selected')}</p>}</aside>
      </main>
      <footer className="muted">
        {t('EXFA Engine · WASM-only. Data:')} <a href="https://github.com/EX-CT/EXFA-Data/releases">EX-CT/EXFA-Data</a> {t('release')}.
        {t('EVE Online data © CCP hf.')} · <a href="https://github.com/EX-CT/EXFA-App">{t('source')}</a>
        {build && <> · {t('build')} <a href={build.run}>{build.web}</a> ({build.built_at?.replace('T', ' ').replace(/:\d\dZ$/, ' UTC')}) · {t('dataset')} {build.dataset_tag} · {t('engine')} <a href={build.engine_release_url}>{build.engine_release ?? 'n/a'}</a></>}
      </footer>
      <ToastViewport />
    </div>
  );
}
