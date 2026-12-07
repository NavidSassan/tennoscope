import { foundryHeadline, isDone, startable, timeLeft, type FoundryView, type NextBuild } from './foundry'

const fmt = new Intl.NumberFormat('en-US')

function shortLine(build: NextBuild): string {
  const parts = build.short.map(r => `${r.name} ${fmt.format(r.held)}/${fmt.format(r.needed)}`)
  if (build.credits_short) parts.push(`${fmt.format(build.credits_short)} credits`)
  return parts.join(' · ')
}

/** The Planner tab's Foundry view (F10). It opens with its answer in one line, then lists what is
 * building, what to start, what is short and where to farm it. `now` is the tab's clock, so a
 * build turns ready without a new sync. Desktop notifications are dropped (review-notes.md
 * amendment 2); this view and the overlay card are where a ready build shows. */
export function FoundryPanel({ view, now }: { view: FoundryView; now: number }) {
  const headline = <h2 className="plan-lead foundry-answer">{foundryHeadline(view, now)}</h2>
  if (!view.available) return <section className="register plan-view foundry" aria-label="Foundry">{headline}</section>

  return <section className="register plan-view foundry" aria-label="Foundry">
    {headline}

    {view.builds_known
      ? view.builds.length > 0 && <><h3 className="register-line" aria-hidden="true">In the Foundry</h3><ul aria-label="In the Foundry">
        {view.builds.map((b, i) => <li key={`${b.recipe}-${i}`} data-ready={isDone(b, now) || undefined}>
          <span>{b.name}</span>{' '}
          <small>{isDone(b, now) ? 'Ready to claim' : b.completes_at_ms === null ? 'time unknown' : timeLeft(b.completes_at_ms, now)}</small>
        </li>)}
      </ul></>
      : <p className="prose">The last sync did not include the Foundry.</p>}

    {view.ready.length > 0 && <><h3 className="register-line" aria-hidden="true">Build now</h3><ul aria-label="Build now">
      {view.ready.map(b => <li key={b.path}>
        <span>{b.start.map(s => s.name).join(', ') || b.name}</span>{' '}
        {b.start.some(s => s.name !== b.name) && <small>for {b.name}</small>}{' '}
        {/* An unknown wallet doesn't block the recommendation, but it is conditional on it. */}
        {b.credits_short === null && b.credits_needed > 0 && <small>needs {fmt.format(b.credits_needed)} credits, balance unknown</small>}
      </li>)}
    </ul></>}
    {view.ready.length > 1 && !view.ready_together && <p className="prose">
      These share the same resources or credits: pick one.
    </p>}

    {view.waiting.length > 0 && <><h3 className="register-line" aria-hidden="true">Waiting on the Foundry</h3><ul aria-label="Waiting on the Foundry">
      {view.waiting.map(b => <li key={b.path}>
        <span>{b.name}</span>{' '}
        <small>{b.awaiting.map(a => `${a.name} ${a.completes_at_ms !== null && a.completes_at_ms <= now
          ? 'ready to claim'
          : a.completes_at_ms === null ? 'building' : `in ${timeLeft(a.completes_at_ms, now)}`}`).join(' · ')}</small>
        {startable(b)
          ? <small>{' '}· start {b.start.map(s => s.name).join(', ')} now</small>
          : b.start.length > 0 && <small>{' '}· {b.start.map(s => s.name).join(', ')} needs {shortLine(b)}</small>}
      </li>)}
    </ul></>}

    {view.blocked.length > 0 && <><h3 className="register-line" aria-hidden="true">Short on resources</h3><ul aria-label="Short on resources">
      {view.blocked.map(b => <li key={b.path}><span>{b.name}</span>{' '}<small>{shortLine(b)}</small></li>)}
    </ul></>}

    {view.shortfall.length > 0 && <table className="plan-table" aria-label="Resources to farm">
      <thead><tr><th scope="col">Resource</th><th scope="col">Short</th><th scope="col">For</th><th scope="col">Where</th></tr></thead>
      <tbody>
        {view.shortfall.map(s => <tr key={s.path}>
          <th scope="row">{s.name}</th>
          <td className="plan-figure">{fmt.format(s.short)}</td>
          <td>{s.for_items.map(n => n.name).join(', ')}</td>
          <td>{s.farm ?? 'no known source'}</td>
        </tr>)}
      </tbody>
    </table>}

    {view.credits?.short ? <p className="prose">
      Credits: {fmt.format(view.credits.short)} short of {fmt.format(view.credits.needed)}
    </p> : view.credits && view.credits.held === null ? <p className="prose">
      Credits: {fmt.format(view.credits.needed)} needed, balance unknown
    </p> : null}

    {view.missions && <p className="prose">
      Next missions: {view.missions.runs.map(r => `${r.count}× ${r.label}`).join(', ')}
      {view.missions.covers.length > 0 && ` covers ${view.missions.covers.map(n => n.name).join(', ')}`}
      {view.missions.unblocks.length > 0 && `; then build ${view.missions.unblocks.map(n => n.name).join(', ')}`}
    </p>}
  </section>
}
