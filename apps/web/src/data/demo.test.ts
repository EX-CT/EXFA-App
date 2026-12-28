// Demo workspace seeding (docs/27 §5). The mini fixture carries the demo hulls/modules.
import { describe, expect, it } from 'vitest';
import { checkPackage, compileGroup, sharePackage } from '@exfa/format';
import { DEMO_WS, seedDemoWorkspace } from './demo';
import { emptyLibrary, newFit, type Library } from '../fit/model';
import { docWs, entityWs, importPackage, workspacesOf, DEFAULT_WS } from '../fit/library';
import { id, miniDataset } from '../test/fixture';

const ds = miniDataset();
const seeded = () => seedDemoWorkspace(ds, emptyLibrary());
type BatchEntry = { id: string; label?: string; fit: { projected?: { kind: string; select?: { module_ids?: string[] }; distance_m?: number | null }[]; fleet?: { booster_fits?: unknown[] } } };
const batchOf = (lib: Library, groupId: string): BatchEntry[] => {
  const { request, issues } = compileGroup(lib, lib.groups![groupId], {});
  expect(issues).toEqual([]);
  expect(request.batch_version).toBe(1);
  return request.fits as unknown as BatchEntry[];
};

describe('data/demo', () => {
  it('web.unit.demo-seed: creates the example workspace with 6 fits, an opponent and directed relations', () => {
    const { lib, ws, groupId } = seeded();
    expect(ws).toBe(DEMO_WS);
    expect(workspacesOf(lib).map((w) => w.id)).toContain(DEMO_WS);
    const fits = Object.values(lib.fits).filter((f) => docWs(f) === DEMO_WS);
    expect(fits).toHaveLength(6);
    const g = lib.groups![groupId!];
    expect(entityWs(lib, g.id)).toBe(DEMO_WS);
    expect(g.actors.map((a) => a.side ?? 'friendly')).toEqual([...Array(5).fill('friendly'), 'hostile']);
    expect(g.relations.filter((r) => r.kind === 'command')).toHaveLength(1);
    const proj = g.relations.filter((r) => r.kind === 'project');
    expect(proj).toHaveLength(3); // two repair assignments and a web on the opponent
    expect(g.relations.filter((r) => r.kind === 'attack')).toHaveLength(4);
    const guns = fits.flatMap((f) => f.fit.modules).filter((m) => m.type_id === id('200mm AutoCannon II'));
    expect(guns.length > 0 && guns.every((m) => m.charge_type_id != null)).toBe(true); // unloaded guns do no damage
    expect(proj.every((r) => (r.source_item_ids?.length ?? 0) > 0)).toBe(true);
  });

  it('web.unit.demo-compile: group compiles to one batch; command boosts 4 actors, reps select 2+1 modules', () => {
    const { lib, groupId } = seeded();
    const batch = batchOf(lib, groupId!);
    expect(batch).toHaveLength(6);
    const byLabel = Object.fromEntries(batch.map((f) => [f.label, f]));
    const cmd = lib.groups![groupId!].relations.find((r) => r.kind === 'command')!;
    for (const t of cmd.targets) {
      const actor = lib.groups![groupId!].actors.find((a) => a.id === t)!;
      const entry = batch.find((f) => f.id === actor.id)!;
      expect(entry.fit.fleet?.booster_fits).toHaveLength(1);
    }
    const d01 = byLabel['D01 攻击'];
    expect(d01.fit.projected).toHaveLength(1);
    expect(d01.fit.projected[0].kind).toBe('fit');
    expect(d01.fit.projected[0].select?.module_ids).toHaveLength(2);
    const d02 = byLabel['D02 攻击'];
    expect(d02.fit.projected[0].select?.module_ids).toHaveLength(1);
    expect(d02.fit.projected[0].distance_m).toBe(15000);
    expect(byLabel['D03 攻击'].fit.projected ?? []).toHaveLength(0);
  });

  it('web.unit.demo-idempotent: re-seeding returns the same group without duplicating anything', () => {
    const a = seeded();
    const b = seedDemoWorkspace(ds, a.lib);
    expect(b.groupId).toBe(a.groupId);
    expect(b.lib).toBe(a.lib);
    expect(Object.keys(b.lib.fits)).toHaveLength(6);
  });

  it('web.unit.demo-isolation: user data in other workspaces is untouched', () => {
    const user = { ...newFit(id('Rifter'), 'My Rifter'), id: 'user-fit' };
    const lib0 = { ...emptyLibrary(), fits: { 'user-fit': user } };
    const { lib } = seedDemoWorkspace(ds, lib0);
    expect(lib.fits['user-fit']).toEqual(user);
    expect(docWs(lib.fits['user-fit'])).toBe(DEFAULT_WS);
  });
  it('web.unit.demo-share: the example fleet can be shared and gives the same batch in an empty library', () => {
    const { lib, groupId } = seeded();
    const pkg = sharePackage(lib, { kind: 'group', id: groupId! });
    expect(checkPackage(pkg)).toEqual([]);
    const { lib: other, result } = importPackage(emptyLibrary(), pkg, DEFAULT_WS);
    expect(result.added).toHaveLength(7);
    expect(batchOf(other, result.root.id)).toEqual(batchOf(lib, groupId!));
  });
});
