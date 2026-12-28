import { describe, expect, it } from 'vitest';
import { checkPackage } from '@exfa/format';
import { emptyLibrary, newFit } from '../fit/model';
import { mergeLibrary } from '../fit/library';
import { filesToLibrary, isZip, libraryToFiles, readLibraryFromDir, shareFile, splitPackages, unzipFiles, writeLibraryToDir, zipLibrary, type DirHandle } from './zipfiles';
import type { Library } from '../fit/model';

/** The part of FileSystemDirectoryHandle the app uses, in memory. */
function memoryDir(name = 'root') {
  type Node = Map<string, Node | string>;
  const missing = () => Object.assign(new Error('not found'), { name: 'NotFoundError' });
  const file = (node: Node, key: string) => ({ kind: 'file' as const, name: key, getFile: async () => ({ text: async () => node.get(key) as string }),
    createWritable: async () => { let data = ''; return { write: async (d: unknown) => { data += String(d); }, close: async () => { node.set(key, data); } }; } });
  const dir = (node: Node, key: string): DirHandle => ({
    kind: 'directory', name: key,
    async getDirectoryHandle(k, o) { if (!node.has(k)) { if (!o?.create) throw missing(); node.set(k, new Map()); } return dir(node.get(k) as Node, k); },
    async getFileHandle(k, o) { if (!node.has(k)) { if (!o?.create) throw missing(); node.set(k, ''); } return file(node, k); },
    async removeEntry(k) { const v = node.get(k); if (v === undefined) throw missing(); if (typeof v !== 'string' && v.size) throw new Error('not empty'); node.delete(k); },
    async *values() { for (const [k, v] of [...node]) yield typeof v === 'string' ? file(node, k) : dir(v, k); },
  });
  const root: Node = new Map();
  const paths = (node = root, prefix = ''): string[] => [...node].flatMap(([k, v]) => (typeof v === 'string' ? [prefix + k] : v.size ? paths(v, `${prefix}${k}/`) : [`${prefix}${k}/`])).sort();
  return { handle: dir(root, name), root, paths };
}

const lib = () => {
  const a = { ...newFit(587, 'Brawler'), id: 'a', folder: 'PvP/Frigates', modified: '2026-06-01T00:00:00.000Z' };
  const b = { ...newFit(626, 'Ratter'), id: 'b', folder: '', modified: '2026-06-01T00:00:00.000Z' };
  return { ...emptyLibrary(), fits: { a, b }, folders: ['PvP', 'PvP/Frigates'], fleets: { fl: { id: 'fl', name: 'Fleet A', folder: 'PvP', members: [{ fit_id: 'a', role: 'command' as const }] } } };
};

describe('formats/zipfiles', () => {
  it('web.unit.zipfiles-roundtrip: library -> toFiles -> zip -> unzip -> fromFiles keeps fits, folders and fleets', () => {
    const files = libraryToFiles(lib());
    expect(files.map((f) => f.path)).toContain('library.exfa.json');
    const docPaths = files.filter((f) => f.path !== 'library.exfa.json').map((f) => f.path);
    expect(docPaths.some((p) => p.includes('PvP/Frigates/'))).toBe(true);
    expect(docPaths.some((p) => /^[^/]+\.exfa\.json$/.test(p))).toBe(true);
    const zip = zipLibrary(lib());
    expect(isZip(zip)).toBe(true);
    const { library: back, problems } = filesToLibrary(unzipFiles(zip));
    expect(problems).toEqual([]);
    expect(back.format).toBe('exfa/library@1');
    expect(Object.keys(back.fits).sort()).toEqual(['a', 'b']);
    expect(back.fits.a.folder).toBe('PvP/Frigates');
    expect(back.fits.b.folder ?? '').toBe('');
    expect(back.fleets.fl.members).toEqual([{ fit_id: 'a', role: 'command' }]);
    // and the round-trip merges cleanly: same content is skipped
    const m = mergeLibrary(lib(), back);
    expect(m.added).toEqual([]);
    expect(m.skipped.sort()).toEqual(['a', 'b']);
  });
  it('web.unit.zipfiles-docfile: a fit exports as an exfa/package@1 file without folder, history or character', () => {
    const base = newFit(587, 'My Fit');
    const l: Library = { ...lib(), characters: { ...emptyLibrary().characters, me: { id: 'me', name: 'Real Name', default_level: 3, levels: {} } },
      fits: { x9: { ...base, id: 'x9', folder: 'A/B', history: [{ at: 'x', fit: base.fit }], refs: { ...base.refs, character_id: 'me' } } } };
    const f = shareFile(l, { kind: 'fit', id: 'x9' });
    expect(f.path).toBe('My Fit.x9.exfa.json');
    expect(f.text).not.toMatch(/Real Name|A\/B/);
    expect(shareFile(l, { kind: 'fit', id: 'x9' }, { characters: 'skills' }).text).toContain('"default_level": 3');
    const parsed = JSON.parse(f.text);
    expect(parsed.format).toBe('exfa/package@1');
    expect(parsed.root).toEqual({ kind: 'fit', id: 'x9' });
    expect(parsed.library.fits.x9.name).toBe('My Fit');
    expect(parsed.library.fits.x9.history).toEqual([]);
    expect(checkPackage(parsed)).toEqual([]);
    // import side: splitPackages routes it through importPackage, not fromFiles
    const { packages, files } = splitPackages([f]);
    expect(packages).toHaveLength(1);
    expect(files).toHaveLength(0);
  });
  it('web.unit.folder-export: exporting again renames, keeps what is only in the folder and reads back', async () => {
    const { handle, root, paths } = memoryDir();
    const l = { ...lib(), groups: { g1: { format: 'exfa/group@1', id: 'g1', name: 'Gang', actors: [], relations: [] } } } as unknown as Library;
    expect(await writeLibraryToDir(l, handle)).toMatchObject({ written: 4, removed: 0, onlyThere: 0, problems: 0 });
    expect(paths()).toEqual(['PvP/Frigates/Brawler.a.exfa.json', 'Ratter.b.exfa.json', 'groups/g1.json', 'library.exfa.json']);
    expect(await writeLibraryToDir(l, handle)).toMatchObject({ written: 0, removed: 0 });
    // rename and move one fit, drop the other from the app
    root.set('Broken.x.exfa.json', '{');
    const next = { ...l, fits: { a: { ...l.fits.a, name: 'Kiter', folder: '', modified: '2026-06-02T00:00:00.000Z' } } };
    expect(await writeLibraryToDir(next, handle)).toMatchObject({ written: 1, removed: 1, onlyThere: 1, problems: 1 });
    expect(paths()).toEqual(['Broken.x.exfa.json', 'Kiter.a.exfa.json', 'Ratter.b.exfa.json', 'groups/g1.json', 'library.exfa.json']);
    const { library, problems } = filesToLibrary(await readLibraryFromDir(handle));
    expect(library.fits.a.name).toBe('Kiter');
    expect(library.groups.g1.name).toBe('Gang');
    expect(problems.map((p) => [p.path, p.code])).toEqual([['Broken.x.exfa.json', 'INVALID_FIT_DOCUMENT']]);
    // an older version in the app does not replace the one in the folder
    expect(await writeLibraryToDir(l, handle)).toMatchObject({ newerThere: 1 });
    expect(filesToLibrary(await readLibraryFromDir(handle)).library.fits.a.name).toBe('Kiter');
  });
});
