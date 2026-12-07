import { invoke } from '@tauri-apps/api/core'

/** G4: what value is counted in. Mirrors `planner_state::Economy`. */
export type EconomyMode = 'both' | 'platinum' | 'ducats'

export type SellRow = {
  path: string
  name: string
  spare: number
  platinum: number | null
  ducats: number | null
  ducats_per_plat: number | null
  verdict: 'sell' | 'ducats'
}

export type SellList = {
  mode: EconomyMode
  rows: SellRow[]
  total_platinum: number
  total_ducats: number
  yield_platinum: number
  yield_ducats: number
}

export type RowLiquidity = {
  monthly_trades: number | null
  months_to_sell: number | null
  book?: { buy_orders: number; sell_orders: number; buy_ingame: number; sell_ingame: number } | null
}

export type BuyRow = {
  path: string
  name: string
  count: number
  price: number
  estimate: boolean
  farm_runs: number | null
  verdict: 'buy' | 'farm'
}

export type NamedLine = { path: string; name: string | null; quantity: number }

export type LedgerRow = {
  key: string
  observed_unix: number
  offered: NamedLine[]
  received: NamedLine[]
  platinum_delta: number
  unsaved: boolean
}

export type RivenQuote = { sample: number; lowest: number; median: number }

export type RivenPrice = {
  path: string
  veiled: boolean
  weapon_path: string | null
  weapon_name: string | null
  weapon: RivenQuote | null
  similar: RivenQuote | null
  daily: number | null
}

export type CacheAge = { fetched_unix: number; age_secs: number; stale: boolean }

export type SellState = 'ready' | 'no_planner_file' | 'planner_unreadable' | 'no_sync' | 'no_graph'

/** `app_core::EconomyView`, the Orders page's Economy section (F13). */
export type EconomyView = {
  mode: EconomyMode
  settings_stored: boolean
  plat_per_run: number | null
  buy: BuyRow[] | null
  sell: {
    state: SellState
    list: SellList | null
    liquidity: Record<string, RowLiquidity>
  }
  ledger: { stored: boolean; trades: LedgerRow[] }
  rivens: { known: boolean; rows: RivenPrice[] }
  freshness: { prices_dump: string | null; quotes: CacheAge | null }
}

export const getEconomyView = () => invoke<EconomyView>('get_economy_view')
export const refreshEconomyMarket = () => invoke<{ asked: number; remaining: number; rate_limited: boolean; failed: boolean }>('refresh_economy_market')
/** F7's planner command stores G4; the planner view it answers with is not needed here. */
export const setEconomyMode = (economy: EconomyMode) => invoke<unknown>('set_planner_economy', { economy })
export const setBuyPlatPerRun = (plat: number | null) => invoke<void>('set_buy_plat_per_run', { plat })

/** Why there is no sell list yet, said as what the player can do about it. */
export const SELL_WAITING: Record<Exclude<SellState, 'ready'>, string> = {
  no_planner_file: 'The planner file is not open, so there are no goals to keep copies for. Until it is, no copy can honestly be called spare.',
  planner_unreadable: 'The planner file could not be read, so no copy can honestly be called spare. Restart TennoScope; Diagnostics says why.',
  no_sync: 'No inventory sync is stored in the planner yet. The sell list appears after the next sync.',
  no_graph: 'Item data is still loading. The sell list appears once it knows which copies your unbuilt sets still need.',
}

export const MODE_LABELS: Record<EconomyMode, string> = {
  both: 'Plat and ducats',
  platinum: 'Plat only',
  ducats: 'Ducats only',
}

/** "1 item" or "3 × Braton Prime Barrel"; an unresolved path shows its last segment. */
export function lineLabel(line: NamedLine): string {
  const name = line.name ?? line.path.split('/').pop() ?? line.path
  return line.quantity === 1 ? name : `${line.quantity} × ${name}`
}

/** How long a spare stack takes to sell at this month's volume, in words. */
export function monthsLabel(liquidity: RowLiquidity | undefined): string {
  if (!liquidity || liquidity.months_to_sell === null) return 'No volume data'
  const months = liquidity.months_to_sell
  if (months < 1) return 'Under a month'
  const rounded = Math.round(months * 10) / 10
  return `${rounded} month${rounded === 1 ? '' : 's'}`
}

/** The market answers' age, said plainly; stale answers say so rather than passing for live. */
export function quotesLabel(age: CacheAge | null): string {
  if (!age) return 'No market answers cached'
  const minutes = Math.floor(age.age_secs / 60)
  const reading = minutes < 1 ? 'just now'
    : minutes < 60 ? `${minutes} min ago`
      : minutes < 1440 ? `${Math.floor(minutes / 60)} h ago`
        : `${Math.floor(minutes / 1440)} d ago`
  return age.stale ? `Oldest cached market answer: ${reading} (stale; refresh on request)` : `Market answers from ${reading}`
}
