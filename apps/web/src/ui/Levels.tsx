// What a fit consists of besides its items: main and variants to switch between, the choices among alternatives, and
// everything people wrote about them, with the versions to go back to.
import { useState } from 'react';
import { applyBranch, branchDiverged, captureBranch, currentPicks, nextVersionName, picksFor, removeOption, restoreHistory, restoreVersion } from '@exfa/format';
import type { Alternative } from '@exfa/format';
import type { Dataset } from '../data/dataset';
import { choose, optionName, patchOption, reasonName, REASONS } from '../fit/alternatives';
import { partName, partOf, relativesOf, textOf, withPartText, withText, type Relative, type Text } from '../fit/levels';
import type { FitDoc, Library } from '../fit/model';
import { t } from '../i18n';
import { InlineEdit, TypeIcon } from './common';

export interface LevelProps {
  ds: Dataset; lib: Library;
  /** The fit with what is open as its main. */
  fit: FitDoc;
  variant: string | null;
  onChange: (fit: FitDoc) => void;
  onVariant: (variant: string | null) => void;
  onAddVariant: (name: string) => void;
  onRemoveVariant: (variant: string) => void;
  onRelease: () => void;
  onCompare: () => void;
  onOpenRelative: (target: Relative['target']) => void;
}

/** Main | variants | + Variant … alternatives, versions. */
export function PartsBar({ ds, fit, variant, onChange, onVariant, onAddVariant, onRelease, onCompare }: LevelProps) {
  const [adding, setAdding] = useState(false);
  const variants = fit.variants ?? [];
  const picks = currentPicks(fit);
  const written = Object.fromEntries(fit.alternatives.map((own) => [own.id, 0]));
  const sets: [string, Record<string, number>][] = [['', written], ...REASONS.map((reason): [string, Record<string, number>] => [reason, picksFor(fit, reason)])];
  const offered = sets.filter(([, chosen]) => Object.keys(chosen).length);
  const now = offered.find(([, chosen]) => fit.alternatives.every(({ id }) => picks[id] === (chosen[id] ?? 0)));
  return (
    <div className="parts-bar">
      <div className="tabs parts" role="tablist">
        {[null, ...variants.map((own) => own.id)].map((id) => (
          <button key={id ?? ''} role="tab" aria-selected={id === variant} className={id === variant ? 'on' : ''} data-part={id ?? 'main'}
            title={textOf(partOf(fit, id), 'notes')} onClick={() => onVariant(id)}>{partName(fit, id)}</button>
        ))}
      </div>
      {adding
        ? <InlineEdit autoEdit value="" placeholder={t('Name of the variant')} className="variant-name" onCommit={(name) => { setAdding(false); if (name) onAddVariant(name); }} />
        : <button className="mini variant-add" title={t('Another complete fit for the same purpose')} onClick={() => setAdding(true)}>+ {t('Variant')}</button>}
      {adding && <button className="mini" onClick={() => setAdding(false)}>✕</button>}
      {variants.length > 0 && <button className="mini variant-compare" onClick={onCompare}>{t('Compare all')}</button>}
      <span className="right">
        {fit.alternatives.length > 0 && <select className="alt-sets" value={now ? `r:${now[0]}` : ''} title={t('Switch all alternatives at once')}
          onChange={(e) => { const reason = e.target.value.slice(2); onChange(choose(ds, fit, { ...written, ...(reason ? picksFor(fit, reason) : {}) })); }}>
          {!now && <option value="">{t('Mixed choice')}</option>}
          {offered.map(([reason]) => <option key={reason} value={`r:${reason}`}>{reason ? `${reasonName(reason)}: ${t('wherever noted')}` : t('As written')}</option>)}
        </select>}
        {fit.branches.length > 0 && (
          <select className="branchsel" value={fit.active_branch ?? ''} title={t('Branch')} onChange={(e) => { if (e.target.value) onChange(applyBranch(fit, e.target.value)); }}>
            {!fit.active_branch && <option value="">{t('branch…')}</option>}
            {fit.branches.map((b) => <option key={b.id} value={b.id}>{b.name}{fit.active_branch === b.id && branchDiverged(fit) ? ' *' : ''}</option>)}
          </select>
        )}
        {fit.active_branch && branchDiverged(fit) && <span className="diverged" title={t('current state differs from this branch')}>*</span>}
        {fit.alternatives.length > 0 && <InlineEdit className="branch-save" value="" placeholder={t('Save as branch')} onCommit={(v) => { if (v) onChange(captureBranch(fit, v)); }} />}
        <button className="mini release" title={t('Keep the fit as it is now; you can always go back to it')} onClick={onRelease}>{t('Save as')} {nextVersionName(fit.versions)}</button>
      </span>
    </div>
  );
}

/** Warnings always, notes on one line: what a visitor should know before reading the slots. */
export function FitWords({ fit, variant, onOpen }: { fit: FitDoc; variant: string | null; onOpen: () => void }) {
  const part = partOf(fit, variant);
  const warnings = [textOf(fit, 'warning'), textOf(part, 'warning')].filter(Boolean), notes = [textOf(fit, 'notes'), textOf(part, 'notes')].filter(Boolean);
  return <>
    {warnings.map((text, i) => <div key={i} className="warnbox fit-warning">⚠ {text}</div>)}
    {notes.length > 0 && <button className="fit-notes" title={notes.join('\n\n')} onClick={onOpen}>{notes.join(' · ')}</button>}
  </>;
}

const when = (at: string) => new Date(at).toLocaleString(undefined, { hour12: false, dateStyle: 'short', timeStyle: 'short' });

function AlternativeCard({ ds, fit, own, chosen, onChange }: { ds: Dataset; fit: FitDoc; own: Alternative; chosen: number | undefined; onChange: (fit: FitDoc) => void }) {
  return (
    <div className="alt-card" data-alternative={own.id}>
      {own.options.map((option, i) => (
        <div key={i} className="alt-option">
          <label><input type="radio" checked={chosen === i} onChange={() => onChange(choose(ds, fit, { [own.id]: i }))} />
            <TypeIcon id={option.type_id} size={18} /> <span>{optionName(ds, option)}</span></label>
          {i > 0 && <select value={option.reason ?? ''} aria-label={t('Why?')} onChange={(e) => onChange(patchOption(fit, own.id, i, (old) => ({ ...old, reason: e.target.value || undefined })))}>
            <option value="">{t('Why?')}</option>
            {[...new Set([...REASONS, ...(option.reason ? [option.reason] : [])])].map((reason) => <option key={reason} value={reason}>{reasonName(reason)}</option>)}
          </select>}
          <InlineEdit className="alt-note" value={textOf(option, 'note')} placeholder={t('+ note')} onCommit={(note) => onChange(patchOption(fit, own.id, i, (old) => withText(old, 'note', note)))} />
          <button className="mini" title={t('Remove')} onClick={() => onChange(removeOption(fit, own.id, i))}>✕</button>
        </div>
      ))}
    </div>
  );
}

/** Everything written about the fit and what is open of it, its alternatives, versions and relations. */
export function FitNotes({ ds, lib, fit, variant, onChange, onRemoveVariant, onOpenRelative }: LevelProps) {
  const part = partOf(fit, variant), picks = currentPicks(fit), relatives = relativesOf(lib, fit);
  const write = (field: Text) => (e: { target: { value: string } }) => onChange(withText(fit, field, e.target.value));
  const writePart = (field: Text) => (e: { target: { value: string } }) => onChange(withPartText(fit, variant, field, e.target.value));
  const versions = [...(fit.versions ?? [])].reverse(), history = fit.history.map((entry, i) => ({ ...entry, i })).reverse();
  return (
    <div className="fit-about">
      <section>
        <h4>{t('The whole fit')}</h4>
        <textarea className="notes-fit" rows={3} value={textOf(fit, 'notes')} placeholder={t('What is it for, and how is it flown?')} onChange={write('notes')} />
        <input className="warning-fit" value={textOf(fit, 'warning')} placeholder={t('Warning: what must not be forgotten')} onChange={write('warning')} />
      </section>
      <section>
        <h4>{t('Only')} “{partName(fit, variant)}”{variant && <button className="mini danger variant-remove" onClick={() => onRemoveVariant(variant)}>{t('Delete this variant')}</button>}</h4>
        <input className="name-part" value={textOf(part, 'name')} placeholder={partName(fit, variant)} onChange={writePart('name')} />
        <textarea className="notes-part" rows={2} value={textOf(part, 'notes')} placeholder={t('What is different here, and when to take it?')} onChange={writePart('notes')} />
        <input className="warning-part" value={textOf(part, 'warning')} placeholder={t('Warning: what must not be forgotten')} onChange={writePart('warning')} />
      </section>
      <section>
        <h4>{t('Alternatives')} <span className="muted">({fit.alternatives.length})</span></h4>
        {!fit.alternatives.length && <p className="muted">{t('Select an item, then press “+ Alternative” at one of its variations below: a cheaper one, or one for lower skills.')}</p>}
        {fit.alternatives.map((own) => <AlternativeCard key={own.id} ds={ds} fit={fit} own={own} chosen={picks[own.id]} onChange={onChange} />)}
      </section>
      <section>
        <h4>{t('Versions')} <span className="muted">({versions.length})</span></h4>
        {!versions.length && <p className="muted">{t('“Save as V1” above keeps the fit as it is now under a name.')}</p>}
        {versions.map((version) => (
          <div key={version.id} className="version-row" data-version={version.name}>
            <b>{textOf(version, 'name')}</b><span className="muted">{when(version.at)}</span>
            <InlineEdit value={textOf(version, 'notes')} placeholder={t('+ note')} onCommit={(notes) => onChange({ ...fit, versions: fit.versions!.map((own) => (own.id === version.id ? withText(own, 'notes', notes) : own)) })} />
            <span className="right">
              <button className="mini version-restore" onClick={() => onChange(restoreVersion(fit, version.id))}>{t('Go back')}</button>
              <button className="mini" title={t('Remove')} onClick={() => onChange({ ...fit, versions: fit.versions!.filter((own) => own.id !== version.id) })}>✕</button>
            </span>
          </div>
        ))}
        {history.length > 0 && <details><summary>{t('Earlier states, kept automatically')} ({history.length})</summary>
          {history.map((entry) => <div key={entry.i} className="version-row"><span className="muted">{when(entry.at)}{entry.by ? ` · ${entry.by}` : ''}</span>
            <span className="right"><button className="mini" onClick={() => onChange(restoreHistory(fit, entry.i))}>{t('Go back')}</button></span></div>)}
        </details>}
      </section>
      {relatives.length > 0 && <section>
        <h4>{t('Relations')}</h4>
        {relatives.map((relative, i) => <div key={i} className="version-row"><span className="muted">{relative.kind}</span>
          <button className="mini" onClick={() => onOpenRelative(relative.target)}>{relative.name}</button><span>{relative.note}</span></div>)}
      </section>}
    </div>
  );
}
