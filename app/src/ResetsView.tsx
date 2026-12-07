import { Fragment, useEffect, useState } from 'react'
import { timeLeft, utcDay } from './resets'
import { getResetsReport, setResetMark, type Freshness, type Provenance, type ResetTask, type ResetsReport, type TaskStatus } from './backend'

const currencyLabel: Record<string, string> = {
  ducats: 'Ducats', aya: 'Aya', regal_aya: 'Regal Aya', steel_essence: 'Steel Essence', holokeys: 'Corrupted Holokeys', vitus: 'Vitus Essence',
}
const rerollDate = new Intl.DateTimeFormat('en-GB', { timeZone: 'UTC', day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' })

function statusLabel(s: TaskStatus): string {
  switch (s.state) {
    case 'done': return 'Done'
    case 'ticked': return 'Ticked'
    case 'progress': return `${s.done} of ${s.of}`
    case 'not_done': return 'Not done'
    case 'unknown': return 'Unknown'
  }
}

/** A derived or unknown value is always labelled; only live data goes unmarked. */
function ProvenanceTag({ value }: { value: Provenance }) {
  if (value === 'live') return null
  return <span className={`provenance ${value}`}>{value === 'derived' ? 'forecast' : 'unknown'}</span>
}

function freshnessText(label: string, f: Freshness, now: number): string {
  if (f.fetched_at === null) return `${label}: not loaded`
  const age = timeLeft(now - f.fetched_at)
  return `${label}: ${age === 'resetting' ? 'just now' : `${age} ago`}${f.offline ? ', offline copy' : ''}`
}

type MarkTask = (task: ResetTask, marked: boolean) => void

function Task({ task, now, onMark, busy }: { task: ResetTask; now: number; onMark?: MarkTask; busy: boolean }) {
  const ticked = task.status.state === 'ticked'
  return <li className={`reset-task ${task.status.state}`}>
    <span className="reset-status">{statusLabel(task.status)}</span>
    <span className="reset-title">{task.title}{task.detail && <small> · {task.detail}</small>}</span>
    <span className="reset-left">{timeLeft(task.resets_at - now)}</span>
    {onMark && <span className="reset-mark">{task.status.state !== 'done' && <button
      type="button" className="stamp" disabled={busy}
      aria-label={ticked ? `Undo ${task.title} mark` : `Mark ${task.title} done`}
      onClick={() => onMark(task, !ticked)}
    >{ticked ? 'Undo mark' : 'Mark done'}</button>}</span>}
  </li>
}

export function ResetsContent({ report, onMark, busy = false }: { report: ResetsReport; onMark?: MarkTask; busy?: boolean }) {
  const { now, traces, standing, checklist, vendors, buy_now: buyNow, sources, credits } = report
  return <>
    {traces && <p className={`trace-warning ${traces.level}`} role={traces.level === 'ok' ? undefined : 'alert'}>
      Void Traces {traces.held} of {traces.cap}
      {traces.level === 'at_cap' ? ': at the cap, new traces are lost. Refine relics now.'
        : traces.level === 'near' ? `: ${traces.room} below the cap. Spend on refining rather than saving.` : '.'}
    </p>}

    <section aria-labelledby="checklist-title">
      <h2 id="checklist-title">Resets checklist</h2>
      {checklist.length
        ? <ul className={`reset-list${onMark ? ' with-marks' : ''}`}>{checklist.map(t => <Task key={t.id} task={t} now={now} onMark={onMark} busy={busy}/>)}</ul>
        : <p className="prose">No reset data yet: the world state hasn’t loaded.</p>}
    </section>

    {standing.length > 0 && <section aria-labelledby="standing-title">
      <h2 id="standing-title">Standing</h2>
      <ul className="reset-list">{standing.map(s => <li key={s.tag} className="standing-row">
        <span className="reset-title">{s.name} <small>{s.rank === null ? 'rank unknown' : `rank ${s.rank}`}{(s.standing < 0 || (s.rank ?? 0) < 0) && ' · opposed'}</small></span>
        <span>{s.standing.toLocaleString('en-US')}{s.rank_max !== null && ` / ${s.rank_max.toLocaleString('en-US')}`}</span>
        <span className="standing-daily">
          {s.daily_earned !== null && s.daily_cap !== null
            ? `${s.daily_earned.toLocaleString('en-US')} / ${s.daily_cap.toLocaleString('en-US')} earned today`
            : s.daily_key !== null && `Earned today: unknown${s.daily_cap === null ? '' : ` · cap ${s.daily_cap.toLocaleString('en-US')}`}`}
          {s.waste !== null ? <strong className="waste">{s.waste.toLocaleString('en-US')} would be wasted today</strong>
            : s.daily_left !== null && <small>{s.daily_left.toLocaleString('en-US')} left today</small>}
        </span>
        {s.spend.length > 0 && <span className="standing-spend">Spend on: {s.spend.map(x => `${x.name} (${x.standing.toLocaleString('en-US')})`).join(', ')}</span>}
      </li>)}</ul>
    </section>}

    {/* "With what you hold" is a claim about a known balance: an unknown one and a known shortfall each get their own list. */}
    {([['buy-title', 'Buy now with what you hold', buyNow.filter(b => b.affordable === true)], ['unknown-title', 'On sale, balance not known', buyNow.filter(b => b.affordable === null)], ['short-title', 'On sale, not enough held', buyNow.filter(b => b.affordable === false)]] as const).map(([id, title, rows]) => rows.length > 0 && <section key={id} aria-labelledby={id}>
      <h2 id={id}>{title}</h2>
      <ul className="reset-list">{rows.map(b => <li key={`${b.vendor}${b.path}`} className="buy-row">
        <span className="reset-title">{b.name} <small>{b.vendor}</small></span>
        <span>{b.cost} {currencyLabel[b.currency] ?? b.currency}{b.held !== null && <small> · you hold {b.held}</small>}</span>
        <span>{b.until !== null ? timeLeft(b.until - now) : 'permanent'}</span>
      </li>)}</ul>
    </section>)}

    <section aria-labelledby="vendors-title">
      <h2 id="vendors-title">Rotating vendors, next 9 weeks</h2>
      <table className="vendor-forecast">
        <thead><tr><th scope="col">Week of</th><th scope="col">Teshin</th><th scope="col">Circuit</th><th scope="col">Circuit (Steel Path)</th></tr></thead>
        <tbody>{vendors.circuit.map((week, i) => {
          const teshin = vendors.teshin[i]
          return <tr key={week.starts}>
            <th scope="row">{utcDay(week.starts)}</th>
            <td>{teshin ? <>{teshin.offer.name} <small>{teshin.offer.cost} SE</small> <ProvenanceTag value={teshin.provenance}/></> : <ProvenanceTag value="unknown"/>}</td>
            <td>{week.normal.map((c, j) => <Fragment key={c.name}>{j > 0 && ', '}<span className={c.wanted ? 'wanted' : undefined}>{c.name}</span></Fragment>)} <ProvenanceTag value={week.normal_provenance}/></td>
            <td>{week.steel_path.map((c, j) => <Fragment key={c.name}>{j > 0 && ', '}<span className={c.wanted ? 'wanted' : undefined}>{c.name}</span></Fragment>)} <ProvenanceTag value={week.steel_path_provenance}/></td>
          </tr>
        })}</tbody>
      </table>
      {vendors.glast && <><p className="prose vendor-note">
        Ergo Glast <ProvenanceTag value={vendors.glast.provenance}/>: {vendors.glast.items.map(i => i.name).join(', ')}, {vendors.glast.items[0]?.cost} Corrupted Holokeys each.
        {vendors.glast.next_reroll !== null && ` Bonuses reroll in ${timeLeft(vendors.glast.next_reroll - now)}.`}
      </p>
        {vendors.glast.rerolls === null ? <p className="prose">Glast’s reroll schedule is unknown.</p>
          : <details className="glast-rerolls">
            <summary>Glast rerolls, next 9 weeks (UTC)</summary>
            <p className="prose">Dates are forecast. Current and future bonuses aren’t available from the feed.</p>
            {vendors.glast.rerolls.length > 0 ? <ul className="progress-list" aria-label="Forecast reroll dates">
              {vendors.glast.rerolls.map(at => <li key={at}><time dateTime={new Date(at * 1000).toISOString()}>{rerollDate.format(at * 1000)}</time></li>)}
            </ul> : <p className="prose">No rerolls in the next 9 weeks.</p>}
          </details>}
      </>}
    </section>

    <footer className="reset-sources">
      <p>{[
        freshnessText('Account', { fetched_at: sources.account_synced_at, offline: false }, now),
        freshnessText('World state', sources.world, now),
        freshnessText(`Export data ${sources.peplus_version}`, sources.peplus, now),
        freshnessText('Wiki', sources.wiki, now),
      ].join(' · ')}</p>
      {credits.map(c => <p key={c}>{c}</p>)}
    </footer>
  </>
}

/** F14 as a panel, not a page: it mounts as the Planner tab's "Resets" view once F7 lands, so
 * it adds no row to the primary navigation. */
export function ResetsView({ canMark, snapshotAt }: { canMark: boolean; snapshotAt: number | null | undefined }) {
  const [report, setReport] = useState<ResetsReport | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  useEffect(() => {
    let live = true
    getResetsReport().then(r => { if (live) { setReport(r); setError(null) } }, e => { if (live) setError(String(e)) })
    return () => { live = false }
  }, [snapshotAt])
  async function mark(task: ResetTask, marked: boolean) {
    setBusy(true)
    setError(null)
    try {
      await setResetMark(task, marked)
      setReport(await getResetsReport())
    } catch (error) {
      setError(String(error))
    } finally {
      setBusy(false)
    }
  }
  return <section className="resets-page" aria-label="Resets">
    <p className="prose">What resets today and this week, the standing you’re about to waste, and what the rotating vendors sell.</p>
    {error && <p className="error-banner" role="alert">{error}</p>}
    {report ? <ResetsContent report={report} onMark={canMark ? (task, marked) => { void mark(task, marked) } : undefined} busy={busy}/>
      : !error && <p className="prose">Loading…</p>}
  </section>
}
