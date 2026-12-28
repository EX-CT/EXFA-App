// Client-side persistence: the fit library (fits, characters, profiles, folders) in IndexedDB (./library.ts), the
// settings in localStorage. The engine itself is stateless.
import { useCallback, useEffect, useRef, useState } from 'react';
import { BUILTIN_CHARACTERS, BUILTIN_DAMAGE, BUILTIN_SCENARIOS, BUILTIN_TARGETS } from '../data/presets';
import type { Library, MarketMode } from '../fit/model';
import { emptyLibrary } from '../fit/model';
import type { EngineConfig } from '../engine/adapter';
import { diffLibrary, LEGACY_KEY, openLibrary, storedPart, type LibraryBackend, type StoredLibrary } from './library';

const KEY = LEGACY_KEY;

export interface Settings {
  engine: EngineConfig;
  lang: 'en' | 'zh';
  activeFitId: string | null;
  /** The variant of it that is open; null is the main. */
  activeVariant?: string | null;
  /** Active workspace id (docs/27 §5.4); the library view is filtered to it. */
  activeWorkspace: string;
  dockHeight: number;
  /** dock height while the fleet panel is open (it needs more room than the other tabs) */
  groupsHeight: number;
  dockCollapsed: boolean;
  infoHeight: number;
  infoCollapsed: boolean;
  marketMode: MarketMode;
  metricPins: Record<string, string[]>;
}
export interface AppState { lib: Library; settings: Settings }

const base = import.meta.env.BASE_URL;

export function defaultEngineConfig(): EngineConfig {
  return {
    datasetUrl: new URL(`${base}data/dataset.json.gz`, location.href).href,
    wasmUrl: new URL(`${base}engines/f/exfa_wasm.wasm`, location.href).href,
  };
}

function initial(): AppState {
  const lib: Library = emptyLibrary();
  let settings: Settings = {
    engine: defaultEngineConfig(), lang: 'en', activeFitId: null, activeWorkspace: 'default',
    dockHeight: 34, groupsHeight: 72, dockCollapsed: false, infoHeight: 190, infoCollapsed: false,
    marketMode: 'smart', metricPins: {},
  };
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) ?? 'null');
    if (saved) settings = { ...settings, ...saved.settings, engine: defaultEngineConfig() };
  } catch { /* ignore corrupt storage */ }
  for (const c of BUILTIN_CHARACTERS) lib.characters[c.id] = c;
  for (const d of BUILTIN_DAMAGE) lib.damage_patterns[d.id] = d;
  for (const t of BUILTIN_TARGETS) lib.target_profiles[t.id] = t;
  for (const s of BUILTIN_SCENARIOS) lib.scenarios[s.id] = s;
  return { lib, settings };
}

export interface StoreStatus { kind: LibraryBackend['kind'] | 'loading'; fits: number; migrated: number; note?: string; error?: string; saves: number }

/** App state with a persistent library. `ready` resolves once the stored library is merged into the state (the
 *  app waits for it before seeding a demo fit or reading ?eft= / ?dna=). Library writes are debounced (150 ms) and
 *  incremental; `window.__eveStore.flush()` waits for pending writes (e2e reload checks). */
let readyResolve: () => void;
export const libraryReady = new Promise<void>((r) => { readyResolve = r; });

/** The localStorage value of earlier versions (library + settings), read before the settings are written back. */
const legacyRaw = (() => { try { return localStorage.getItem(KEY); } catch { return null; } })();

export function useAppState() {
  const [state, setState] = useState<AppState>(initial);
  const [status, setStatus] = useState<StoreStatus>({ kind: 'loading', fits: 0, migrated: 0, saves: 0 });
  const backend = useRef<LibraryBackend | null>(null);
  const saved = useRef<StoredLibrary | null>(null);
  const chain = useRef<Promise<void>>(Promise.resolve());
  const latest = useRef(state); latest.current = state;
  useEffect(() => {
    let alive = true;
    openLibrary(legacyRaw).then(({ backend: b, lib, migrated, note }) => {
      if (!alive) return;
      backend.current = b;
      setState((s) => {
        const merged: Library = { ...s.lib, fits: { ...lib.fits, ...s.lib.fits }, characters: { ...s.lib.characters, ...lib.characters },
          damage_patterns: { ...s.lib.damage_patterns, ...lib.damage_patterns }, target_profiles: { ...s.lib.target_profiles, ...lib.target_profiles },
          scenarios: { ...s.lib.scenarios, ...lib.scenarios }, fleets: { ...s.lib.fleets, ...lib.fleets }, groups: { ...s.lib.groups, ...lib.groups },
          folders: lib.folders, folder_info: lib.folder_info ?? {}, series: lib.series ?? {}, workspaces: lib.workspaces ?? (s.lib as { workspaces?: unknown }).workspaces, ws: { ...(s.lib as { ws?: Record<string, string> }).ws, ...lib.ws } } as Library;
        saved.current = { ...lib, fits: { ...lib.fits } };
        return { ...s, lib: merged };
      });
      setStatus({ kind: b.kind, fits: Object.keys(lib.fits).length, migrated, note, saves: 0 });
      readyResolve();
    }, (e) => { setStatus((x) => ({ ...x, kind: 'memory', error: String(e?.message ?? e) })); readyResolve(); });
    return () => { alive = false; };
  }, []);
  const flush = useCallback(() => {
    const b = backend.current;
    if (!b) return chain.current;
    const next = storedPart(latest.current.lib);
    const d = diffLibrary(saved.current, next);
    if (!d.put.length && !d.del.length && !d.index) return chain.current;
    saved.current = { ...next, fits: { ...next.fits } };
    chain.current = chain.current.then(() => b.write(d.put, d.del, d.index)).then(
      () => setStatus((x) => ({ ...x, fits: Object.keys(next.fits).length, saves: x.saves + 1, error: undefined })),
      (e) => setStatus((x) => ({ ...x, error: `saving failed: ${e?.message ?? e}` })));
    return chain.current;
  }, []);
  useEffect(() => {
    if (!backend.current) return;
    const t = setTimeout(flush, 150);
    return () => clearTimeout(t);
  }, [state.lib, status.kind, flush]);
  useEffect(() => {
    // not before the library is open: until then the key may still hold the legacy library to migrate
    if (status.kind === 'loading') return;
    localStorage.setItem(KEY, JSON.stringify({ settings: state.settings }));
  }, [state.settings, status.kind]);
  useEffect(() => {
    const onHide = () => { void flush(); };
    window.addEventListener('pagehide', onHide);
    document.addEventListener('visibilitychange', onHide);
    (window as unknown as { __eveStore: unknown }).__eveStore = { status, flush };
    return () => { window.removeEventListener('pagehide', onHide); document.removeEventListener('visibilitychange', onHide); };
  }, [status, flush]);
  const update = useCallback((f: (s: AppState) => AppState) => setState((s) => f(s)), []);
  return [state, update, status] as const;
}
