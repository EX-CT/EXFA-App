import { addVariant, currentPicks, picksFor, releaseVersion, restoreVersion, type Picks } from '@exfa/format';
import { describe, expect, it } from 'vitest';
import { id, miniDataset } from '../test/fixture';
import { setUiLang } from '../i18n';
import { addOption, alternativeAt, choose, couldBe, patchOption } from './alternatives';
import { fitKey, fitName, fitOfKey, keysOf, openLoadout, partName, placesOf, placeTitle, putOpen, relativesOf, removeVariant, withPartText, withText } from './levels';
import { deleteFolder, describeFolder, duplicateFit, folderFor, mergeLibrary, renameFolder, searchFits, tooDeep } from './library';
import { emptyLibrary, newFit, patchFit, patchRefs, type FitDoc, type Library } from './model';

const ds = miniDataset();
const kite = (): FitDoc => patchFit(newFit(id('Rifter'), 'Kite', 'kite'), { modules: [
  { id: 'gun', type_id: id('200mm AutoCannon II'), slot: 'high', state: 'active', charge_type_id: id('Republic Fleet EMP S') },
  { id: 'web', type_id: id('Stasis Webifier II'), slot: 'mid', state: 'active' },
] });
const library = (...fits: FitDoc[]): Library => ({ ...emptyLibrary(), fits: Object.fromEntries(fits.map((fit) => [fit.id, fit])) });

describe('levels of a fit', () => {
  it('web.unit.variants: main and variants are changed apart, skills and names belong to both, each keeps its history', () => {
    let doc = addVariant(kite(), 'Budget');
    const own = doc.variants![0].id;
    const less = patchRefs(patchFit(openLoadout(doc, own), { modules: [] }), { character_id: 'all0' });
    doc = putOpen(doc, own, less);
    expect([doc.fit.modules.length, doc.variants![0].fit.modules.length, doc.refs.character_id]).toEqual([2, 0, 'all0']);
    expect([doc.history.length, doc.variants![0].history.length]).toEqual([0, 1]);
    doc = putOpen(doc, null, patchFit(doc, { modules: doc.fit.modules.slice(1) }));
    expect([doc.fit.modules.length, doc.variants![0].fit.modules.length, doc.history.length]).toEqual([1, 0, 1]);
    doc = putOpen(doc, own, withPartText(openLoadout(doc, own), own, 'notes', 'for new pilots'));
    expect(doc.variants![0].notes).toBe('for new pilots');
    expect([keysOf(doc).length, fitOfKey(library(doc), fitKey('kite', own))!.name, fitOfKey(library(doc), fitKey('kite', 'gone'))]).toEqual([2, 'Kite · Budget', null]);
    expect(searchFits(ds, library(doc), 'new pilots').map((fit) => fit.id)).toEqual(['kite']);
    expect(duplicateFit(doc).variants![0].history).toEqual([]);
    expect(removeVariant(doc, own).variants).toEqual([]);
  });

  it('web.unit.versions: a version of a variant stays with it and can be gone back to', () => {
    let doc = addVariant(kite(), 'Budget');
    const own = doc.variants![0].id;
    doc = putOpen(doc, own, releaseVersion(openLoadout(doc, own)));
    doc = putOpen(doc, own, patchFit(openLoadout(doc, own), { modules: [] }));
    expect([doc.versions, doc.variants![0].versions!.map((version) => version.name)]).toEqual([undefined, ['V1']]);
    const open = openLoadout(doc, own);
    doc = putOpen(doc, own, restoreVersion(open, open.versions![0].id));
    expect(doc.variants![0].fit.modules).toHaveLength(2);
  });

  it('web.unit.level-texts: texts are read and written in the language they are shown in', () => {
    const doc = { ...kite(), i18n: { 'zh-CN': { name: '风筝' } } };
    expect([fitName(doc), partName(doc)]).toEqual(['Kite', 'Main']);
    setUiLang('zh');
    try {
      expect([fitName(doc), partName(doc)]).toEqual(['风筝', '主体']);
      const renamed = withText(withText(doc, 'name', '游走'), 'notes', '说明');
      expect([renamed.name, renamed.i18n!['zh-CN'].name, renamed.notes]).toEqual(['Kite', '游走', '说明']);
    } finally { setUiLang('en'); }
  });

  it('web.unit.alternatives: choosing is not a change, reasons pick a set, implants work without an id', () => {
    let doc = patchFit(kite(), { implants: [9899] });
    const gun = { list: 'modules', index: 0 } as const, implant = { list: 'implants', index: 0 } as const;
    expect([couldBe(ds, doc, gun, id('Stasis Webifier II')), couldBe(ds, doc, gun, id('200mm AutoCannon II'))]).toEqual([false, false]);
    doc = addOption(ds, doc, gun, id('Small Armor Repairer II'));
    expect(alternativeAt(doc, gun)!.options[1].charge_type_id).toBeNull();
    doc = addOption(ds, doc, implant, 9941);
    expect(alternativeAt(doc, implant)!.options.map((option) => option.type_id)).toEqual([9899, 9941]);
    doc = patchOption(doc, alternativeAt(doc, implant)!.id, 1, (option) => ({ ...option, reason: 'budget' }));
    const chosen = putOpen(doc, null, choose(ds, doc, picksFor(doc, 'budget') as Picks));
    expect([chosen.fit.implants, chosen.fit.modules[0].type_id, chosen.history.length]).toEqual([[9941], id('200mm AutoCannon II'), 0]);
    expect(Object.values(currentPicks(chosen)).sort()).toEqual([0, 1]);
  });

  it('web.unit.relations: both fits know of a relation', () => {
    const other: FitDoc = { ...newFit(id('Vexor'), 'Brawl', 'brawl'), relations: [{ id: 'r', kind: 'counters', target: { kind: 'fit', id: 'kite' } }, { id: 's', kind: 'related', target: { kind: 'fit', id: 'gone' } }] };
    const lib = library(kite(), other);
    const shown = (doc: FitDoc) => relativesOf(lib, doc).map((relative) => `${relative.kind} ${relative.name}`);
    expect([shown(other), shown(lib.fits.kite)]).toEqual([['Beats Kite'], ['Loses to Brawl']]);
  });
});

describe('collections and sets', () => {
  it('web.unit.places: names and descriptions move along; there are two levels', () => {
    let lib = library({ ...kite(), folder: 'Fleet/DPS' });
    lib = describeFolder(describeFolder(lib, 'Fleet', 'name', 'Fleet'), 'Fleet/DPS', 'notes', 'ten pilots');
    const before = lib.fits.kite;
    const moved = renameFolder(lib, 'Fleet', 'Vanguard');
    expect([before.folder, moved.fits.kite.folder, moved.folder_info!['Vanguard/DPS'].notes]).toEqual(['Fleet/DPS', 'Vanguard/DPS', 'ten pilots']);
    const named = describeFolder(renameFolder(lib, 'Fleet', folderFor('Van: guard')), folderFor('Van: guard'), 'name', 'Van: guard');
    expect(placeTitle(placesOf(named), named.fits.kite.folder)).toBe('Van: guard / DPS');
    expect(() => renameFolder({ ...lib, folders: ['Other'] }, 'Fleet', 'Other/Fleet')).toThrow();
    expect([tooDeep('a/b'), tooDeep('a/b/c')]).toEqual([false, true]);
    const dissolved = deleteFolder(lib, 'Fleet/DPS');
    expect([dissolved.fits.kite.folder, Object.keys(dissolved.folder_info!)]).toEqual(['Fleet', ['Fleet']]);
  });

  it('web.unit.places-merge: an import brings descriptions; the later one stays', () => {
    const info = (notes: string, modified: string) => ({ format: 'exfa/folder@1' as const, notes, modified });
    const lib = { ...library(), folder_info: { A: info('mine', '2026-02'), B: info('mine', '2026-02') } };
    const merged = mergeLibrary(lib, { folder_info: { a: info('theirs', '2026-01'), B: info('theirs', '2026-03'), C: info('theirs', '2026-01') } }).lib;
    expect(Object.fromEntries(Object.entries(merged.folder_info!).map(([key, own]) => [key, own.notes]))).toEqual({ A: 'mine', B: 'theirs', C: 'theirs' });
  });
});
