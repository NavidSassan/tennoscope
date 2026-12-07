import { useEffect, useState } from 'react'
import { lineLabel, MODE_LABELS, monthsLabel, quotesLabel, type EconomyView, type LedgerRow, type RivenPrice, type RivenQuote } from './economy'
import { stampReading } from './freshness'

/**
 * The Orders page's Economy section (F13): what to sell or trade in, how fast it moves, the trades
 * EE.log saw, and what the account's rivens ask. It renders whatever the backend can answer
 * offline; every market figure carries its age, and anything waiting on another feature says so
 * instead of guessing.
 */
export function EconomySection({ load }: { load: () => Promise<EconomyView> }) {
  const [view, setView] = useState<EconomyView | null>(null)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    let active = true
    load().then(
      next => { if (active) setView(next) },
      reason => { if (active) setError(String(reason)) },
    )
    return () => { active = false }
  }, [load])

  return <section className="page economy" aria-labelledby="economy-title">
    <div className="mark-head">
      <h2 id="economy-title" className="mark">Economy</h2>
      <p className="prose">Spare copies, what they fetch, and the trades this device saw.</p>
    </div>
    {error && <p className="error-banner" role="alert">{error}</p>}
    {!view && !error && <p className="prose">Loading…</p>}
    {view && <>
      <p className="band-note" data-economy="mode">
        Counting in: <b>{MODE_LABELS[view.mode]}</b>
        {view.settings_stored ? '' : ' (default, not saved)'}
        {' · '}{pricesLabel(view.freshness.prices_dump)}
        {' · '}{quotesLabel(view.freshness.quotes)}
      </p>
      <SellPart view={view}/>
      <LedgerPart ledger={view.ledger}/>
      <RivenPart rivens={view.rivens}/>
    </>}
  </section>
}

function pricesLabel(dump: string | null): string {
  if (!dump) return 'No daily prices'
  const reading = stampReading(dump)
  return reading ? `Daily prices ${reading.relative}` : `Daily prices from ${dump}`
}

function SellPart({ view }: { view: EconomyView }) {
  const list = view.sell.list
  if (view.sell.state === 'waiting_for_completion' || !list) {
    return <div className="empty-state">
      <h3>Sell list</h3>
      <p>The sell list waits for the completion engine: until it knows which copies your unbuilt sets still need, no copy can honestly be called spare.</p>
    </div>
  }
  if (!list.rows.length) {
    return <div className="empty-state">
      <h3>Sell list</h3>
      <p>Every Prime part you hold is needed by something you have not built yet.</p>
    </div>
  }
  return <div className="economy-part">
    <h3>Sell list</h3>
    <p className="band-note">Following these verdicts yields {list.yield_platinum}p and {list.yield_ducats} ducats. All spare copies are worth {list.total_platinum}p, or {list.total_ducats} ducats.</p>
    <table className="economy-table" aria-label="Sell list">
      <thead><tr><th>Item</th><th>Spare</th><th>Plat</th><th>Ducats</th><th>Verdict</th><th>Time to sell</th></tr></thead>
      <tbody>
        {list.rows.map(row => <tr key={row.path} data-verdict={row.verdict}>
          <td>{row.name}</td>
          <td>{row.spare}</td>
          <td>{row.platinum ?? '–'}</td>
          <td>{row.ducats ?? '–'}</td>
          <td>{row.verdict === 'sell' ? 'Sell' : 'Ducats'}</td>
          <td>{monthsLabel(view.sell.liquidity[row.path])}</td>
        </tr>)}
      </tbody>
    </table>
  </div>
}

function LedgerPart({ ledger }: { ledger: EconomyView['ledger'] }) {
  return <div className="economy-part">
    <h3>Trade ledger</h3>
    {!ledger.stored && <p className="band-note">Trades from this session only; they are not saved yet.</p>}
    {ledger.trades.length
      ? <ul className="economy-ledger" aria-label="Trade ledger">
        {ledger.trades.map(trade => <li key={trade.key}><TradeLine trade={trade}/></li>)}
      </ul>
      : <p className="prose">No completed trades seen.</p>}
  </div>
}

function TradeLine({ trade }: { trade: LedgerRow }) {
  const when = stampReading(String(trade.observed_unix))
  const gave = trade.offered.map(lineLabel).join(', ') || 'nothing'
  const got = trade.received.map(lineLabel).join(', ') || 'nothing'
  const delta = trade.platinum_delta > 0 ? `+${trade.platinum_delta}p`
    : trade.platinum_delta < 0 ? `−${-trade.platinum_delta}p` : '±0p'
  return <>
    <span title={when?.exact}>{when?.relative ?? 'Unknown time'}</span>
    {' · Gave '}{gave}{' · Got '}{got}{' · '}<b>{delta}</b>
    {trade.unsaved && <em> (not saved yet)</em>}
  </>
}

function quote(value: RivenQuote | null): string {
  return value ? `${value.median}p median of ${value.sample}` : '–'
}

function RivenPart({ rivens }: { rivens: EconomyView['rivens'] }) {
  if (!rivens.known) {
    return <div className="economy-part">
      <h3>Rivens</h3>
      <p className="prose">Your rivens are not known yet; they come from the next inventory sync.</p>
    </div>
  }
  return <div className="economy-part">
    <h3>Rivens</h3>
    {rivens.rows.length
      ? <table className="economy-table" aria-label="Rivens">
        <thead><tr><th>Riven</th><th>All sales</th><th>Same rolls</th><th>Daily</th></tr></thead>
        <tbody>{rivens.rows.map((riven, index) => <RivenRow key={`${riven.path}-${index}`} riven={riven}/>)}</tbody>
      </table>
      : <p className="prose">No rivens on this account.</p>}
  </div>
}

function RivenRow({ riven }: { riven: RivenPrice }) {
  return <tr>
    <td>{riven.veiled ? 'Veiled riven' : riven.weapon_name ?? 'Unknown weapon'}</td>
    <td>{quote(riven.weapon)}</td>
    <td>{quote(riven.similar)}</td>
    <td>{riven.daily === null ? '–' : `${riven.daily}p`}</td>
  </tr>
}
