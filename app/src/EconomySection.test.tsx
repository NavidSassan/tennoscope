import { cleanup, render, screen, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { EconomyView } from './economy'
import { EconomySection } from './EconomySection'
import { monthsLabel, quotesLabel } from './economy'

afterEach(() => {
  cleanup()
  vi.clearAllMocks()
})

function view(overrides: Partial<EconomyView> = {}): EconomyView {
  return {
    mode: 'both',
    settings_stored: false,
    plat_per_run: null,
    sell: { state: 'waiting_for_completion', list: null, liquidity: {} },
    ledger: { stored: false, trades: [] },
    rivens: { known: false, rows: [] },
    freshness: { prices_dump: '2026-12-06', quotes: null },
    ...overrides,
  }
}

const barrel = '/Lotus/Types/Recipes/Weapons/WeaponParts/BratonPrimeBarrel'
const receiver = '/Lotus/Types/Recipes/Weapons/WeaponParts/BratonPrimeReceiver'

describe('EconomySection', () => {
  it('says the sell list waits for the completion engine instead of calling everything spare', async () => {
    render(<EconomySection load={vi.fn().mockResolvedValue(view())}/>)
    expect(await screen.findByText(/waits for the completion engine/i)).toBeTruthy()
    expect(screen.queryByRole('table', { name: 'Sell list' })).toBeNull()
    // Unsaved settings are labelled as defaults, not presented as the player's choice.
    expect(screen.getByText(/Plat and ducats/)).toBeTruthy()
    expect(screen.getByText(/default, not saved/i)).toBeTruthy()
  })

  it('lists spare copies with their verdict, liquidity and the yield of following it', async () => {
    const ready = view({
      mode: 'platinum',
      settings_stored: true,
      sell: {
        state: 'ready',
        list: {
          mode: 'platinum',
          rows: [
            { path: barrel, name: 'Braton Prime Barrel', spare: 3, platinum: 12, ducats: 45, ducats_per_plat: 3.75, verdict: 'sell' },
            { path: receiver, name: 'Braton Prime Receiver', spare: 1, platinum: 2, ducats: 100, ducats_per_plat: 50, verdict: 'ducats' },
          ],
          total_platinum: 38,
          total_ducats: 235,
          yield_platinum: 36,
          yield_ducats: 100,
        },
        liquidity: {
          [barrel]: { monthly_trades: 2, months_to_sell: 1.5 },
          [receiver]: { monthly_trades: null, months_to_sell: null },
        },
      },
    })
    render(<EconomySection load={vi.fn().mockResolvedValue(ready)}/>)
    const table = await screen.findByRole('table', { name: 'Sell list' })
    const rows = within(table).getAllByRole('row').slice(1)
    expect(rows).toHaveLength(2)
    expect(within(rows[0]).getByText('Braton Prime Barrel')).toBeTruthy()
    expect(within(rows[0]).getByText('Sell')).toBeTruthy()
    expect(within(rows[0]).getByText('1.5 months')).toBeTruthy()
    expect(within(rows[1]).getByText('Ducats')).toBeTruthy()
    expect(within(rows[1]).getByText('No volume data')).toBeTruthy()
    expect(screen.getByText(/36p and 100 ducats/)).toBeTruthy()
    expect(screen.queryByText(/default, not saved/i)).toBeNull()
  })

  it('shows trades newest first with names, the plat delta and which are not yet saved', async () => {
    const trades = view({
      ledger: {
        stored: true,
        trades: [
          { key: 'b', observed_unix: 1_786_000_000, offered: [{ path: barrel, name: 'Braton Prime Barrel', quantity: 2 }], received: [], platinum_delta: 24, unsaved: true },
          { key: 'a', observed_unix: 1_785_000_000, offered: [], received: [{ path: '/Lotus/Unknown/Thing', name: null, quantity: 1 }], platinum_delta: -10, unsaved: false },
        ],
      },
    })
    render(<EconomySection load={vi.fn().mockResolvedValue(trades)}/>)
    const ledger = await screen.findByRole('list', { name: 'Trade ledger' })
    const items = within(ledger).getAllByRole('listitem')
    expect(items[0].textContent).toContain('2 × Braton Prime Barrel')
    expect(items[0].textContent).toContain('+24p')
    expect(items[0].textContent).toMatch(/not saved yet/i)
    expect(items[1].textContent).toContain('Thing')
    expect(items[1].textContent).toContain('−10p')
    expect(items[1].textContent).not.toMatch(/not saved yet/i)
  })

  it('prices rivens from the cached auctions and the daily dump', async () => {
    const rivens = view({
      rivens: {
        known: true,
        rows: [
          { path: '/Lotus/Upgrades/Mods/Randomized/LotusRifleRandomModRare', veiled: false, weapon_path: '/Lotus/Weapons/Braton', weapon_name: 'Braton', weapon: { sample: 9, lowest: 15, median: 40 }, similar: { sample: 2, lowest: 60, median: 60 }, daily: null },
          { path: '/Lotus/Upgrades/Mods/Randomized/RawRifleRandomMod', veiled: true, weapon_path: null, weapon_name: null, weapon: null, similar: null, daily: 55 },
        ],
      },
    })
    render(<EconomySection load={vi.fn().mockResolvedValue(rivens)}/>)
    const table = await screen.findByRole('table', { name: 'Rivens' })
    const rows = within(table).getAllByRole('row').slice(1)
    expect(rows[0].textContent).toContain('Braton')
    expect(rows[0].textContent).toContain('40p median of 9')
    expect(rows[0].textContent).toContain('60p median of 2')
    expect(rows[1].textContent).toContain('Veiled')
    expect(rows[1].textContent).toContain('55p')
  })

  it('reports a load failure where the section would be', async () => {
    render(<EconomySection load={vi.fn().mockRejectedValue('the economy view could not be built')}/>)
    expect((await screen.findByRole('alert')).textContent).toContain('could not be built')
  })
})

describe('economy labels', () => {
  it('reads months to sell and quote age plainly', () => {
    expect(monthsLabel({ monthly_trades: 40, months_to_sell: 0.2 })).toBe('Under a month')
    expect(monthsLabel({ monthly_trades: 1, months_to_sell: 1 })).toBe('1 month')
    expect(quotesLabel(null)).toBe('No market answers cached')
    expect(quotesLabel({ fetched_unix: 0, age_secs: 600, stale: false })).toBe('Market answers from 10 min ago')
    expect(quotesLabel({ fetched_unix: 0, age_secs: 7_300, stale: true })).toMatch(/2 h ago \(stale/)
  })
})
