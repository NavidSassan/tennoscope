import { useMemo, useState } from 'react'
import { openUrl } from '@tauri-apps/plugin-opener'
import {
  arcaneLabel,
  arcaneStateLabel,
  filterMissing,
  fusionLabel,
  groupLabel,
  isAugment,
  modsLead,
  syncLabel,
  upgradeGaps,
  walletLabel,
  type CardGroup,
  type MissingFilter,
  type ModsView as ModsViewModel,
} from './mods'

type Part = 'missing' | 'upgrades' | 'arcanes'
const partLabel: Record<Part, string> = { missing: 'Missing', upgrades: 'To rank up', arcanes: 'Arcanes' }
const GROUPS = Object.keys(groupLabel) as CardGroup[]

/** F12 in the Planner tab: missing mods with augments for your Warframes first, equipped mods
 * below max rank with what finishing them costs, and arcane copies toward max rank. Copies worth
 * selling stay in the Collection page's filters. `rows` is the tab's cut before "Show all". */
export function ModsView({ view, rows }: { view: ModsViewModel; rows: number }) {
  const [part, setPart] = useState<Part>('missing')
  const [filter, setFilter] = useState<MissingFilter>(() => view.missing.some(isAugment) ? 'augments' : 'all')
  const missing = useMemo(() => filterMissing(view.missing, filter), [view.missing, filter])
  if (!view.available) {
    return <div className="empty-state">
      <span className="void-mark" aria-hidden="true"/>
      <h2>Mods not computed yet</h2>
      <p>This view fills in once the planner has a synced inventory and the item catalog to work from.</p>
    </div>
  }
  return <div className="register plan-view mods-view">
    <p className="plan-lead">{modsLead(view)}</p>
    <div className="register-filters">
      <div className="tally" role="group" aria-label="Mods part">
        {(Object.keys(partLabel) as Part[]).map(item => <button type="button" key={item} aria-pressed={part === item} onClick={() => setPart(item)}>
          {partLabel[item]} <b>{(item === 'missing' ? view.missing : item === 'upgrades' ? view.upgrades : view.arcanes).length.toLocaleString('en-US')}</b>
        </button>)}
      </div>
      {part === 'missing' && <label className="goal-gear">
        <span className="sr-only">Card type</span>
        <select aria-label="Card type" value={filter} onChange={event => setFilter(event.target.value as MissingFilter)}>
          <option value="augments">Augments for your Warframes</option>
          <option value="all">All types</option>
          {GROUPS.map(group => <option key={group} value={group}>{groupLabel[group]}</option>)}
        </select>
      </label>}
    </div>
    {/* Keyed by the filter: a new type opens cut again, as a new view would. */}
    {part === 'missing' && <Cut key={filter} rows={rows} items={missing} empty="Nothing missing of this type." render={shown =>
      <table className="plan-table" aria-label="Missing mods">
        <thead><tr><th scope="col">Card</th><th scope="col">Type</th><th scope="col">Price</th><th scope="col">Where</th></tr></thead>
        <tbody>{shown.map(card => <tr key={card.path}>
          <th scope="row">{card.name}{isAugment(card) && <span className="hallmark">Augment · {card.augment_for.join(', ')}</span>}</th>
          <td>{groupLabel[card.group]}</td>
          <td>{card.platinum === null ? (card.tradable ? '–' : 'Untradable') : `${card.platinum}p`}</td>
          <td className="route-summary">{card.summary ?? 'No known source'}{card.wiki_url && <>{' '}
            <a href={card.wiki_url} onClick={event => { event.preventDefault(); void openUrl(event.currentTarget.href) }}>Warframe Wiki, CC BY-NC-SA</a>
          </>}</td>
        </tr>)}</tbody>
      </table>}/>}
    {part === 'upgrades' && <>
      <p className="register-line">
        To finish all, against what {syncLabel(view.observed_at)} read: {walletLabel(view.upgrade_total.endo, view.endo, 'Endo')} · {walletLabel(view.upgrade_total.credits, view.credits, 'credits')}
        {view.upgrades_unpriced > 0 && ` · ${view.upgrades_unpriced} with an unknown cost left out`}
        {upgradeGaps(view) && ` · not counted: ${upgradeGaps(view)}`}
      </p>
      <Cut rows={rows} items={view.upgrades} empty={upgradeGaps(view) ? `No equipped mod is known to be below max rank. Not counted: ${upgradeGaps(view)}.` : 'Every equipped mod is at max rank.'} render={shown =>
        <table className="plan-table" aria-label="Equipped mods below max rank">
          <thead><tr><th scope="col">Mod</th><th scope="col">Rank</th><th scope="col">Copies equipped</th><th scope="col">To max</th></tr></thead>
          <tbody>{shown.map(upgrade => <tr key={upgrade.id}>
            <th scope="row">{upgrade.name}</th>
            <td>{upgrade.rank}/{upgrade.max_rank}</td>
            <td>{upgrade.copies}</td>
            <td>{fusionLabel(upgrade.cost)}</td>
          </tr>)}</tbody>
        </table>}/>
    </>}
    {part === 'arcanes' && <Cut rows={rows} items={view.arcanes} empty="No arcanes held." render={shown =>
      <table className="plan-table" aria-label="Arcanes">
        <thead><tr><th scope="col">Arcane</th><th scope="col">State</th><th scope="col">Copies</th></tr></thead>
        <tbody>{shown.map(arcane => <tr key={arcane.path} data-state={arcane.state}>
          <th scope="row">{arcane.name}</th>
          <td><span className={arcane.state === 'unknown' ? 'hallmark doubt' : arcane.state === 'ready' ? 'hallmark ready' : 'hallmark'}>{arcaneStateLabel(arcane.state)}</span></td>
          <td>{arcaneLabel(arcane)}</td>
        </tr>)}</tbody>
      </table>}/>}
  </div>
}

/** The tab's "Show all" below a list cut to `rows`, so the first screen stays a short answer. */
function Cut<T>({ rows, items, empty, render }: { rows: number; items: T[]; empty: string; render: (shown: T[]) => React.ReactNode }) {
  const [all, setAll] = useState(false)
  if (!items.length) return <p className="register-line">{empty}</p>
  return <>
    {render(all ? items : items.slice(0, rows))}
    {items.length > rows && <button type="button" className="stamp plan-more" onClick={() => setAll(value => !value)}><span>{all ? 'Show fewer' : `Show all ${items.length.toLocaleString('en-US')}`}</span></button>}
  </>
}
