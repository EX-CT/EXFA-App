// File-level library transfer: format toFiles/fromFiles (library.exfa.json index + one .exfa.json document per fit,
// folders mapped to directories) packed as a zip via fflate, or written to / read from a picked directory.
import { strToU8, strFromU8, zipSync, unzipSync } from 'fflate';
import { openFolder, readFolder, sharePackage, syncFolder, toFiles, type FolderIO, type FolderProblem, type FormatFile, type InstallResult, type Package, type ShareOptions } from '@exfa/format';
import { mergeWorkspaces, packageToFile, type WsFields } from '../fit/library';
import type { Library } from '../fit/model';
import { t } from '../i18n';

export const LIBRARY_ZIP_NAME = 'exfa-library.zip';

/** Library -> format file set (index + documents under folder paths). */
export const libraryToFiles = (lib: Library): FormatFile[] => toFiles(lib);

/** A fit or group with everything it needs, as a file for other people (exfa/package@1): without folder, edit history
 *  and character, see docs/sharing.md in EXFA-Format. */
export const shareFile = (lib: Library, root: Package['root'], options?: ShareOptions): FormatFile =>
  packageToFile(sharePackage(lib, root, options), (root.kind === 'fit' ? lib.fits : lib.groups)[root.id]?.name || root.kind);

/** Splits a file set into exfa/package@1 documents and regular library files (for filesToLibrary). */
export function splitPackages(files: FormatFile[]): { packages: Package[]; files: FormatFile[] } {
  const packages: Package[] = [];
  const rest: FormatFile[] = [];
  for (const f of files) {
    let parsed: Package | null = null;
    if (f.path.endsWith('.json')) { try { parsed = JSON.parse(f.text) as Package; } catch { /* fromFiles reports it */ } }
    if (parsed?.format === 'exfa/package@1' && parsed.library) packages.push(parsed);
    else rest.push(f);
  }
  return { packages, files: rest };
}

/** Library files -> library (folders come from the paths). Files that cannot be read are listed, not fatal. */
export function filesToLibrary(files: FormatFile[]): { library: Library; problems: FolderProblem[] } {
  const { library, problems } = readFolder(files);
  return { library: library as Library, problems };
}

/** What to tell the user about the files `filesToLibrary` left out. */
export function problemNotes(problems: FolderProblem[]): string[] {
  const bad = problems.filter((p) => p.code !== 'DUPLICATE_ID'), copies = problems.length - bad.length;
  return [...(bad.length ? [`${t('not readable')}: ${bad.map((p) => p.path).join(', ')}`] : []),
    ...(copies ? [`${copies} ${t('older copies of the same fit were ignored')}`] : [])];
}

/** "2 added, 1 updated" for the import message. */
export function installNotes({ added, updated, unchanged, kept }: InstallResult): string {
  const parts: [number, string][] = [[added.length, 'added'], [updated.length, 'updated'], [unchanged.length, 'already there'], [kept.length, 'changed by you and kept']];
  return parts.filter(([n]) => n).map(([n, label]) => `${n} ${t(label)}`).join(', ');
}

/** Zip a whole library (stored, deterministic order from toFiles). */
export function zipLibrary(lib: Library): Uint8Array {
  const entries = Object.fromEntries(libraryToFiles(lib).map((f) => [f.path, strToU8(f.text)]));
  return zipSync(entries, { level: 0 });
}

/** Unzip into a `toFiles` set; the caller feeds it to filesToLibrary / mergeLibrary. */
export function unzipFiles(bytes: Uint8Array): FormatFile[] {
  return Object.entries(unzipSync(bytes))
    .filter(([path, data]) => !path.endsWith('/') && data.length)
    .map(([path, data]) => ({ path, text: strFromU8(data) }));
}

export const isZip = (bytes: Uint8Array) => bytes.length > 3 && bytes[0] === 0x50 && bytes[1] === 0x4b;

// ---- File System Access API (Chromium): export to / import from a real folder. Hidden when unsupported. ----
export const dirPickerSupported = () => typeof (window as { showDirectoryPicker?: unknown }).showDirectoryPicker === 'function';

interface DirHandle {
  kind: 'directory'; name: string;
  getDirectoryHandle: (name: string, o?: { create?: boolean }) => Promise<DirHandle>;
  getFileHandle: (name: string, o?: { create?: boolean }) => Promise<FileHandle>;
  removeEntry: (name: string) => Promise<void>;
  values: () => AsyncIterable<DirHandle | FileHandle>;
}
interface FileHandle { kind: 'file'; name: string; getFile: () => Promise<{ text: () => Promise<string> }>; createWritable: () => Promise<{ write: (d: unknown) => Promise<void>; close: () => Promise<void> }>; }

/** showDirectoryPicker, typed loosely (not yet in lib.dom). */
export const pickDir = (mode: 'read' | 'readwrite'): Promise<DirHandle> =>
  (window as unknown as { showDirectoryPicker: (o: { mode: string }) => Promise<DirHandle> }).showDirectoryPicker({ mode });

const notFound = (e: unknown) => (e as DOMException)?.name === 'NotFoundError';

/** File access for the format package's library folder (docs/library-folder.md in EXFA-Format). */
export function dirIO(root: DirHandle): FolderIO {
  const at = async (path: string, create = false): Promise<[DirHandle[], string]> => {
    const parts = path.split('/'), name = parts.pop()!;
    const dirs = [root];
    for (const part of parts) dirs.push(await dirs[dirs.length - 1].getDirectoryHandle(part, { create }));
    return [dirs, name];
  };
  const list = async (dir: DirHandle, prefix: string): Promise<FormatFile[]> => {
    const files: FormatFile[] = [];
    for await (const entry of dir.values()) {
      const path = prefix + entry.name;
      if (entry.kind === 'directory') { if (!entry.name.startsWith('.')) files.push(...await list(entry, `${path}/`)); }
      else if (entry.name.endsWith('.exfa.json') || (/^groups\//i.test(path) && entry.name.endsWith('.json'))) files.push({ path, text: await (await entry.getFile()).text() });
    }
    return files;
  };
  return {
    list: () => list(root, ''),
    async read(path) {
      try {
        const [dirs, name] = await at(path);
        return await (await (await dirs[dirs.length - 1].getFileHandle(name)).getFile()).text();
      } catch (e) { if (notFound(e)) return null; throw e; }
    },
    // The browser writes to a temporary file and swaps it in on close().
    async write(path, text) {
      const [dirs, name] = await at(path, true);
      const writable = await (await dirs[dirs.length - 1].getFileHandle(name, { create: true })).createWritable();
      await writable.write(text);
      await writable.close();
    },
    async remove(path) {
      const [dirs, name] = await at(path);
      await dirs[dirs.length - 1].removeEntry(name);
      const names = path.split('/');
      // Fails when something is left in the directory, which is what we want.
      try { for (let i = dirs.length - 1; i > 0; i--) await dirs[i - 1].removeEntry(names[i - 1]); } catch { /* not empty */ }
    },
  };
}

export interface FolderExport { written: number; removed: number; /** fits that are only in the folder */ onlyThere: number; /** fits with a later version in the folder */ newerThere: number; problems: number }

/** Exports the library into a folder that may already hold one: renamed fits leave no old file, fits that are only
 *  there stay, and the later version of a fit wins. */
export async function writeLibraryToDir(lib: Library, dir: DirHandle): Promise<FolderExport> {
  const io = dirIO(dir);
  const there = await openFolder(io);
  const workspaces = mergeWorkspaces((there.library as WsFields).workspaces, (lib as WsFields).workspaces);
  const r = await syncFolder(io, null, { ...lib, workspaces } as Library, 'newer');
  return {
    written: r.written.length, removed: r.removed.length, problems: r.folder.problems.length,
    onlyThere: Object.keys(there.library.fits).filter((id) => !lib.fits[id]).length,
    newerThere: r.conflicts.filter((c) => c.kind === 'fits' && c.kept === 'disk').length,
  };
}

/** Reads the library files of a picked directory tree. */
export const readLibraryFromDir = (dir: DirHandle): Promise<FormatFile[]> => dirIO(dir).list();

export type { DirHandle };
