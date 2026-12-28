import { describe, expect, it } from 'vitest';
import { addItemToFit, emptyLibrary, newFit, type FitDoc, type GroupActor } from './model';
import { newGroupDoc } from './library';
import { draftRelation, hasBursts, itemUse, sourceItems } from './groupItems';
import { id, miniDataset } from '../test/fixture';

const ds = miniDataset();
const fit = (ship: string, ...items: string[]): FitDoc => items.reduce((doc, name) => addItemToFit(ds, doc, id(name))!, newFit(id(ship), ship));

describe('fit/groupItems', () => {
  it('web.unit.group-item-use: support and ewar items are recognised, weapons and local modules are not', () => {
    const use = (name: string) => itemUse(ds, id(name));
    expect(['Medium Remote Armor Repairer II'].map(use)).toEqual(['support']);
    expect(['Stasis Webifier II', 'Warp Scrambler II', 'Warp Disruptor II', 'Small Energy Neutralizer II'].map(use)).toEqual(Array(4).fill('ewar'));
    expect(['200mm AutoCannon II', 'Medium Armor Repairer II', 'Damage Control II', 'Hammerhead II', 'Skirmish Command Burst II'].map(use)).toEqual(Array(5).fill(null));
    expect(hasBursts(ds, fit('Cyclone', 'Skirmish Command Burst II'))).toBe(true);
    expect(hasBursts(ds, fit('Rifter', '200mm AutoCannon II'))).toBe(false);
  });

  it('web.unit.group-draft-relation: support and commands start on the own side, ewar and attacks on the other', () => {
    const docs = { logi: fit('Exequror', 'Medium Remote Armor Repairer II', 'Stasis Webifier II'), dps: fit('Rifter') };
    const lib = { ...emptyLibrary(), fits: docs };
    const actors: GroupActor[] = [{ id: 'l', fit_id: 'logi' }, { id: 'd', fit_id: 'dps' }, { id: 'e', fit_id: 'dps', side: 'hostile' }];
    const group = { ...newGroupDoc('g'), actors };
    const [rep, web] = sourceItems(ds, docs.logi).map((i) => i.id);
    expect(draftRelation(ds, lib, group, actors[0], 'support')).toMatchObject({ kind: 'project', source: 'l', targets: ['d'], source_item_ids: [rep] });
    expect(draftRelation(ds, lib, group, actors[0], 'ewar')).toMatchObject({ kind: 'project', targets: ['e'], source_item_ids: [web] });
    expect(draftRelation(ds, lib, group, actors[0], 'command')).toMatchObject({ kind: 'command', targets: ['d'] });
    expect(draftRelation(ds, lib, group, actors[2], 'attack')).toMatchObject({ kind: 'attack', source: 'e', targets: ['l'] });
    expect(draftRelation(ds, lib, group, actors[2], 'support')).toBeNull(); // nobody else on that side
  });
});
