import { useEffect, useState } from 'react'
import { lineLabel, MODE_LABELS, monthsLabel, quotesLabel, refreshEconomyMarket, SELL_WAITING, type EconomyMode, type EconomyView, type LedgerRow, type RivenPrice, type RivenQuote } from './economy'
import { stampReading } from './freshness'

/**
 * The Orders page's Economy section (F13): what to sell or trade in, how fast it moves, the trades
 * EE.log saw, and what the account's rivens ask. It renders whatever the backend can answer
 * offline; every market figure carries its age, and anything waiting on another feature says so
 * instead of guessing.
 */
type Settings = {
  onMode: (mode: EconomyMode) => Promise<unknown>
  onRate: (plat: number | null) => Promise<void>
}

export function EconomySection({ load, onMode, onRate, onRefresh = refreshEconomyMarket }: {
  load: () => Promise<EconomyView>
  onRefresh?: typeof refreshEconomyMarket
} & Settings) {
  const [view, setView] = useState<EconomyView | null>(null)
  const [error, setError] = useState<string | null>(null)

  const [busy, setBusy] = useState(false)
  const [refreshing, setRefreshing] = useState(false)
  const [marketNote, setMarketNote] = useState('')

  useEffect(() => {
    let active = true
    load().then(
      next => { if (active) setView(next) },
      reason => { if (active) setError(String(reason)) },
    )
    return () => { active = false }
  }, [load])

  // A write is followed by a fresh read, so what the section shows is what the file holds.
  const change = (write: () => Promise<unknown>) => {
    setBusy(true)
    setError(null)
    write().then(load).then(setView, reason => setError(String(reason))).finally(() => setBusy(false))
  }

  const refresh = async () => {
    setRefreshing(true)
    setMarketNote('Asking warframe.market…')
    try {
      const { asked, remaining, rate_limited, failed } = await onRefresh()
      setView(await load())
      const updated = asked === 0 ? '' : `Updated ${asked} market ${asked === 1 ? 'answer' : 'answers'}.`
      const next = rate_limited ? 'warframe.market asked for a pause. Try again in a minute.'
        : failed ? 'Some market data could not be read. Last cached answers are kept.'
          : remaining > 0 ? `${remaining} still due. Press refresh again to continue.`
            : asked === 0 ? 'No market data due for this plan.' : ''
      setMarketNote([updated, next].filter(Boolean).join(' '))
    } catch (reason) {
      setMarketNote(String(reason))
    } finally {
      setRefreshing(false)
    }
  }

  return <section className="page economy" aria-labelledby="economy-title">
    <div className="mark-head">
      <h2 id="economy-title" className="mark">Economy</h2>
      <p className="prose">What to buy, farm or sell, and the trades this device saw.</p>
    </div>
    {error && <p className="error-banner" role="alert">{error}</p>}
    {!view && !error && <p className="prose">Loading…</p>}
    {view && <>
      <div className="economy-settings">
        <label className="dial-slot">
          <span>Count value in</span>
          <select aria-label="Count value in" value={view.mode} disabled={busy || refreshing || !view.settings_stored}
            onChange={event => change(() => onMode(event.target.value as EconomyMode))}>
            {(Object.keys(MODE_LABELS) as EconomyMode[]).map(mode => <option key={mode} value={mode}>{MODE_LABELS[mode]}</option>)}
          </select>
        </label>
        <RateField key={view.plat_per_run ?? 'none'} value={view.plat_per_run} disabled={busy || refreshing || !view.settings_stored}
          onSave={plat => change(() => onRate(plat))}/>
      </div>
      <div className="economy-settings">
        <button type="button" className="stamp" disabled={busy || refreshing} onClick={() => { void refresh() }}><span>Refresh market data</span></button>
        <p className="band-note" role="status">{marketNote}</p>
      </div>
      <p className="band-note" data-economy="mode">
        {view.settings_stored ? '' : 'Default settings, not saved: the planner file is not open. · '}
        {pricesLabel(view.freshness.prices_dump)}
        {' · '}{quotesLabel(view.freshness.quotes)}
      </p>
      <BuyPart view={view}/>
      <SellPart view={view}/>
      <LedgerPart ledger={view.ledger}/>
      <RivenPart rivens={view.rivens}/>
    </>}
  </section>
}

/** Plat one farm run is worth to you; buying wins only where a live price beats that many runs. */
function RateField({ value, disabled, onSave }: { value: number | null; disabled: boolean; onSave: (plat: number | null) => void }) {
  const [text, setText] = useState(value === null ? '' : String(value))
  const parsed = text.trim() === '' ? null : Number(text)
  const valid = parsed === null || (Number.isFinite(parsed) && parsed >= 0)
  return <form className="economy-rate" onSubmit={event => {
    event.preventDefault()
    if (valid && parsed !== value) onSave(parsed)
  }}>
    <label className="dial-slot">
      <span>Plat per farm run</span>
      <input inputMode="decimal" aria-label="Plat per farm run" value={text} placeholder="not set"
        disabled={disabled} aria-invalid={!valid} onChange={event => setText(event.target.value)}/>
    </label>
    <button type="submit" className="stamp" disabled={disabled || !valid || parsed === value}><span>Save</span></button>
  </form>
}

function pricesLabel(dump: string | null): string {
  if (!dump) return 'No daily prices'
  const reading = stampReading(dump)
  return reading ? `Daily prices ${reading.relative}` : `Daily prices from ${dump}`
}

function BuyPart({ view }: { view: EconomyView }) {
  const [all, setAll] = useState(false)
  const rows = view.buy ?? []
  return <div className="economy-part">
    <h3>Buy or farm</h3>
    <p className="band-note">{view.buy == null ? 'This list needs a saved inventory and item data.'
      : view.plat_per_run === null ? 'Set plat per farm run to compare a live offer with farming.'
        : 'Live prices cover all missing copies. A daily estimate is shown only when trading is the only known route.'}</p>
    {view.buy != null && (rows.length === 0 ? <p className="prose">No buy or farm verdicts yet. Refresh market data to check live offers.</p>
      : <>
        <table className="economy-table" aria-label="Buy or farm">
          <thead><tr><th>Item</th><th>Needed</th><th>Buy for</th><th>Farm</th><th>Verdict</th></tr></thead>
          <tbody>{(all ? rows : rows.slice(0, 8)).map(row => <tr key={row.path}>
            <td>{row.name}</td><td>{row.count}</td>
            <td>{row.estimate ? '~' : ''}{row.price.toLocaleString('en-US', { maximumFractionDigits: 1 })}p {row.estimate ? 'daily' : 'live'}</td>
            <td>{row.farm_runs === null ? 'No known run' : `~${row.farm_runs.toLocaleString('en-US', { maximumFractionDigits: 1 })} runs`}</td>
            <td><b>{row.verdict === 'buy' ? 'Buy' : 'Farm'}</b></td>
          </tr>)}</tbody>
        </table>
        {rows.length > 8 && <button className="stamp" type="button" onClick={() => setAll(value => !value)}><span>{all ? 'Show fewer' : `Show all ${rows.length}`}</span></button>}
      </>)}
  </div>
}

function SellPart({ view }: { view: EconomyView }) {
  const list = view.sell.list
  if (view.sell.state !== 'ready' || !list) {
    return <div className="empty-state">
      <h3>Sell list</h3>
      <p>{SELL_WAITING[view.sell.state === 'ready' ? 'no_graph' : view.sell.state]}</p>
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
      <thead><tr><th>Item</th><th>Spare</th><th>Plat</th><th>Ducats</th><th>Verdict</th><th>Open orders</th><th>Monthly trades</th><th>Time to sell</th></tr></thead>
      <tbody>
        {list.rows.map(row => <tr key={row.path} data-verdict={row.verdict}>
          <td>{row.name}</td>
          <td>{row.spare}</td>
          <td>{row.platinum ?? '–'}</td>
          <td>{row.ducats ?? '–'}</td>
          <td>{row.verdict === 'sell' ? 'Sell' : 'Ducats'}</td>
          <td>{orderCount(view.sell.liquidity[row.path]?.book)}</td>
          <td>{view.sell.liquidity[row.path]?.monthly_trades?.toLocaleString('en-US') ?? '–'}</td>
          <td>{monthsLabel(view.sell.liquidity[row.path])}</td>
        </tr>)}
      </tbody>
    </table>
  </div>
}

function orderCount(book: EconomyView['sell']['liquidity'][string]['book']) {
  return book ? `${book.buy_orders} buy · ${book.sell_orders} sell (${book.buy_ingame} / ${book.sell_ingame} in game)` : 'Not checked'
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
        <thead><tr><th>Riven</th><th>Asking prices</th><th>Similar rolls</th><th>Daily</th></tr></thead>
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
