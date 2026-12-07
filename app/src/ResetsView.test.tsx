import { cleanup, render, screen, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { ResetsReport } from './backend'
import { ResetsContent } from './ResetsView'
import { timeLeft, utcDay } from './resets'

afterEach(cleanup)

const NOW = 1_796_596_149 // Sunday 2026-12-06 22:29:09 UTC
const MONDAY = 1_795_996_800

function report(over: Partial<ResetsReport> = {}): ResetsReport {
  return {
    now: NOW,
    traces: { held: 700, cap: 750, room: 50, level: 'near' },
    standing: [],
    checklist: [
      { id: 'sortie', title: 'Sortie', detail: 'Raptor', cadence: 'daily', period_start: NOW - 19_749, resets_at: NOW + 66_651, status: { state: 'unknown' } },
      { id: 'netracells', title: 'Netracells', detail: null, cadence: 'weekly', period_start: MONDAY, resets_at: MONDAY + 604_800, status: { state: 'progress', done: 3, of: 5 } },
      { id: 'circuit_normal', title: 'The Circuit', detail: null, cadence: 'weekly', period_start: MONDAY, resets_at: MONDAY + 604_800, status: { state: 'done' } },
    ],
    vendors: {
      teshin: [
        { starts: MONDAY, offer: { name: 'Three', cost: 30 }, provenance: 'live' },
        { starts: MONDAY + 604_800, offer: { name: 'Four', cost: 40 }, provenance: 'derived' },
      ],
      circuit: [
        { starts: MONDAY, normal: [{ name: 'Cid', wanted: true }], normal_provenance: 'live', steel_path: [], steel_path_provenance: 'unknown' },
        { starts: MONDAY + 604_800, normal: [{ name: 'Ana', wanted: false }], normal_provenance: 'derived', steel_path: [], steel_path_provenance: 'unknown' },
      ],
      glast: { items: [{ path: '/Lotus/Weapons/Test/Blade', name: 'Blade', cost: 40, currency: 'Corrupted Holokeys', wanted: false }], next_reroll: NOW + 3600, rerolls: [NOW + 3600, NOW + 3600 + 4 * 86400], provenance: 'derived' },
    },
    buy_now: [],
    sources: { account_synced_at: null, world: { fetched_at: NOW - 120, offline: false }, peplus: { fetched_at: null, offline: false }, peplus_version: '0.6.13', wiki: { fetched_at: NOW - 7200, offline: true } },
    credits: ['Wiki credit line'],
    ...over,
  }
}

describe('ResetsView', () => {
  it('formats countdowns and UTC days', () => {
    expect(timeLeft(2 * 86400 + 4 * 3600 + 59)).toBe('2d 4h')
    expect(timeLeft(3 * 3600 + 12 * 60)).toBe('3h 12m')
    expect(timeLeft(0)).toBe('resetting')
    expect(utcDay(MONDAY)).toBe('30 Nov')
  })

  it('warns near the Void Trace cap and shows each task with its state', () => {
    render(<ResetsContent report={report()}/>)
    expect(screen.getByRole('alert')).toHaveTextContent('Void Traces 700 of 750: 50 below the cap')
    const tasks = within(screen.getByRole('region', { name: 'Resets checklist' })).getAllByRole('listitem')
    expect(tasks.map(t => t.textContent)).toEqual([
      expect.stringMatching(/^UnknownSortie · Raptor18h 30m$/),
      expect.stringMatching(/^3 of 5Netracells/),
      expect.stringMatching(/^DoneThe Circuit/),
    ])
  })

  it('marks only the selected task period and allows undoing a manual mark', () => {
    const onMark = vi.fn()
    const initial = report()
    const [sortie, ...rest] = initial.checklist
    const { rerender } = render(<ResetsContent report={initial} onMark={onMark}/>)
    screen.getByRole('button', { name: 'Mark Sortie done' }).click()
    expect(onMark).toHaveBeenLastCalledWith(sortie, true)
    expect(screen.queryByRole('button', { name: 'Mark The Circuit done' })).toBeNull()
    const ticked = { ...sortie, status: { state: 'ticked' } } satisfies typeof sortie
    rerender(<ResetsContent report={{ ...initial, checklist: [ticked, ...rest] }} onMark={onMark}/>)
    screen.getByRole('button', { name: 'Undo Sortie mark' }).click()
    expect(onMark).toHaveBeenLastCalledWith(ticked, false)
  })

  it('shows opposed standing with its shared daily cap, without treating unknown as zero', () => {
    const standing = { tag: 'RedVeilSyndicate', name: 'Red Veil', rank: -1, standing: -20_000, rank_max: -5_000, room: 15_000, daily_key: 'DailyAffiliation', daily_left: 26_000, daily_earned: 0, daily_cap: 26_000, waste: null, spend: [] }
    const { rerender } = render(<ResetsContent report={report({ standing: [standing] })}/>)
    expect(screen.getByText(/rank -1 · opposed/)).toBeInTheDocument()
    expect(screen.getByText('0 / 26,000 earned today')).toBeInTheDocument()
    rerender(<ResetsContent report={report({ standing: [{ ...standing, daily_earned: null, daily_left: null }] })}/>)
    expect(screen.getByText('Earned today: unknown · cap 26,000')).toBeInTheDocument()
  })

  // Seen in the running app: five Tenet weapons under "Buy now with what you hold", holding 0 Holokeys.
  it('lists under Buy now only what the held currency covers', () => {
    const row = { vendor: 'Ergo Glast', cost: 40, currency: 'holokeys', until: null, provenance: 'derived' as const }
    render(<ResetsContent report={report({ buy_now: [
      { ...row, path: '/a', name: 'Tenet Agendus', held: 0, affordable: false },
      { ...row, path: '/b', name: 'Tenet Exec', held: 80, affordable: true },
      { ...row, path: '/c', name: 'Tenet Livia', held: null, affordable: null },
    ] })}/>)
    const buy = screen.getByRole('region', { name: 'Buy now with what you hold' })
    expect(within(buy).getAllByRole('listitem').map(item => item.textContent)).toEqual([expect.stringMatching(/^Tenet Exec /)])
    // A balance the last sync did not carry is not "what you hold".
    const unknown = screen.getByRole('region', { name: 'On sale, balance not known' })
    expect(within(unknown).getByRole('listitem')).toHaveTextContent(/^Tenet Livia /)
    const short = screen.getByRole('region', { name: 'On sale, not enough held' })
    expect(within(short).getByRole('listitem')).toHaveTextContent(/^Tenet Agendus .*40 Corrupted Holokeys · you hold 0/)
  })

  it('labels every derived or unknown forecast and never the live week', () => {
    render(<ResetsContent report={report()}/>)
    const rows = within(screen.getByRole('table')).getAllByRole('row').slice(1)
    expect(rows[0]).toHaveTextContent('30 NovThree 30 SE Cid unknown')
    expect(rows[1]).toHaveTextContent('7 DecFour 40 SE forecastAna forecast unknown')
    expect(screen.getByText(/Ergo Glast/)).toHaveTextContent('Ergo Glast forecast: Blade, 40 Corrupted Holokeys each. Bonuses reroll in 1h 0m')
    screen.getByText('Glast rerolls, next 9 weeks (UTC)').click()
    const dates = screen.getByRole('list', { name: 'Forecast reroll dates' })
    expect(within(dates).getAllByRole('listitem').map(item => item.textContent)).toEqual(['6 Dec, 23:29', '10 Dec, 23:29'])
  })

  it('shows each source’s age and the credits', () => {
    render(<ResetsContent report={report({ traces: null })}/>)
    expect(screen.queryByRole('alert')).not.toBeInTheDocument()
    expect(screen.getByText(/World state/)).toHaveTextContent('Account: not loaded · World state: 2m ago · Export data 0.6.13: not loaded · Wiki: 2h 0m ago, offline copy')
    expect(screen.getByText('Wiki credit line')).toBeInTheDocument()
  })
})
