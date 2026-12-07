import { cleanup, render, screen, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { MasteryReport, Progression } from './progression'
import { gearXpLeft, rankReading, xpLeft } from './progression'

const backend = vi.hoisted(() => ({ getMasteryReport: vi.fn() }))
vi.mock('./backend', () => backend)

const { MasteryReportPanel } = await import('./MasteryReport')

afterEach(() => { cleanup(); vi.resetAllMocks() })

const empty: Progression = {
  rank: { rank: 3, earned: null, earned_at_least: 20_000, next_rank_at: 40_000, to_next: null, missing: ['affinity'], unpriced: [] },
  sources: [
    { source: 'warframes', done: 1, unknown: 0, total: 2, xp_total: 12_000, xp_left: 6_000, xp_left_at_most: 6_000 },
    { source: 'zaw', done: 0, unknown: 1, total: 1, xp_total: 3_000, xp_left: null, xp_left_at_most: 3_000 },
  ],
  gear: [
    { path: '/Rhino', name: 'Rhino', aliases: [], source: 'warframes', xp: 6_000, max_rank: 30, state: 'leveling', rank: null, xp_earned: null, xp_proven: 0 },
    { path: '/Ember', name: 'Ember', aliases: [], source: 'warframes', xp: 6_000, max_rank: 30, state: 'mastered', rank: 30, xp_earned: 6_000, xp_proven: 6_000 },
    { path: '/Balla', name: 'Balla', aliases: [], source: 'zaw', xp: 3_000, max_rank: 30, state: 'unknown', rank: null, xp_earned: null, xp_proven: 0 },
  ],
  star_chart: [],
  intrinsics: [],
  intrinsic_points: null,
  helminth: null,
  helminth_resources: null,
  incarnon: [],
  nemesis_weapons: [],
  progenitors: [],
  archon_shards: [],
  archon_shards_unknown_colour: null,
  quests: [],
}

describe('mastery readings', () => {
  it('bounds what unknown evidence leaves instead of reading it as zero', () => {
    // 20,000 proven of a 40,000 threshold: at most 20,000 left, since more may be earned.
    expect(rankReading(empty.rank)).toEqual({ rank: 'MR 3', next: '≤ 20,000 XP to MR 4', earned: '≥ 20,000' })
    expect(rankReading({ ...empty.rank, earned: 25_000, to_next: 15_000 }).next).toBe('15,000 XP to MR 4')
    expect(rankReading({ ...empty.rank, rank: null }).rank).toBe('—')
    // XP past the next threshold doesn't raise the rank by itself: the rank test does.
    expect(rankReading({ ...empty.rank, earned_at_least: 40_000 }).next).toBe('MR 4 test unlocked')
    expect(rankReading({ ...empty.rank, earned: 41_000, to_next: 0 }).next).toBe('MR 4 test unlocked')
    expect(xpLeft(empty.sources[0])).toBe('6,000')
    expect(xpLeft(empty.sources[1])).toBe('≤ 3,000')
    // A cap-30 item at rank 20 has paid 20 × 200; one with only a floor reads as a bound.
    expect(gearXpLeft({ ...empty.gear[0], rank: 20, xp_earned: 4_000 })).toBe('2,000')
    expect(gearXpLeft({ ...empty.gear[0], xp_proven: 1_000 })).toBe('≤ 5,000')
  })
})

describe('MasteryReportPanel', () => {
  const show = async (report: MasteryReport) => {
    backend.getMasteryReport.mockResolvedValue(report)
    const view = render(<MasteryReportPanel accessMode="full" syncedAt={1}/>)
    await vi.waitFor(() => expect(backend.getMasteryReport).toHaveBeenCalled())
    return view
  }

  it('stays hidden below Full access even with a sync on disk', async () => {
    const { container } = await show({ state: 'needs_full' })
    await new Promise(resolve => setTimeout(resolve, 0))
    expect(container).toBeEmptyDOMElement()
  })

  it('says a report needs a sync rather than showing zero', async () => {
    await show({ state: 'no_sync' })
    expect(await screen.findByRole('status')).toHaveTextContent('after the next inventory refresh')
  })

  it('names the stored sync it reads and lists what to level', async () => {
    const observedAt = Math.floor(Date.now() / 1000) - 3 * 3600
    await show({ state: 'ready', observed_at: observedAt, report: empty })
    expect(await screen.findByTestId('progress-age')).toHaveTextContent('From the inventory read 3 hours ago')
    expect(screen.getByText('≤ 20,000 XP to MR 4')).toBeInTheDocument()
    expect(screen.getByText(/Unknown until the inventory reports: affinity/)).toBeInTheDocument()
    const level = screen.getByText('Level these (1)').closest('details')!
    expect(within(level).getByRole('rowheader', { name: 'Rhino' })).toBeInTheDocument()
    expect(within(level).queryByText('Ember')).toBeNull()
    expect(within(level).getByText(/1 more item can't be read/)).toBeInTheDocument()
    expect(screen.getByText("The inventory hasn't reported what the Helminth has subsumed.")).toBeInTheDocument()
    expect(screen.getByText("The inventory hasn't reported stored Helminth resources.")).toBeInTheDocument()
  })

  it('names subsumed frames and distinguishes stored zero from unknown resources', async () => {
    await show({ state: 'ready', observed_at: 1, report: {
      ...empty,
      helminth: { subsumed: [{ path: '/Lotus/Powersuits/Ember/Ember', name: 'Ember' }], feed_next: [], keep: [], subsumable: 2 },
      helminth_resources: [{ path: '/Lotus/Types/Items/InfestedFoundry/HelminthBile', name: 'Bile', amount: 0 }],
    } })
    const panel = (await screen.findByText('Helminth')).closest('details')!
    expect(within(panel).getByText(/Subsumed/).parentElement).toHaveTextContent('1 of 2 · Ember')
    expect(within(panel).getByText('Bile').parentElement).toHaveTextContent('Bile: 0')
  })

  it('drops a report still loading when the mode drops below Full', async () => {
    let finish: (report: MasteryReport) => void = () => {}
    backend.getMasteryReport
      .mockReturnValueOnce(new Promise<MasteryReport>(resolve => { finish = resolve }))
      .mockResolvedValueOnce({ state: 'needs_full' })
    const { container, rerender } = render(<MasteryReportPanel accessMode="full" syncedAt={1}/>)
    rerender(<MasteryReportPanel accessMode="companion" syncedAt={1}/>)
    await vi.waitFor(() => expect(backend.getMasteryReport).toHaveBeenCalledTimes(2))
    finish({ state: 'ready', observed_at: 1, report: empty })
    await new Promise(resolve => setTimeout(resolve, 0))
    expect(container).toBeEmptyDOMElement()
  })

  it('asks again for item data only when the player says so', async () => {
    backend.getMasteryReport
      .mockResolvedValueOnce({ state: 'no_graph' })
      .mockResolvedValueOnce({ state: 'no_sync' })
    render(<MasteryReportPanel accessMode="full" syncedAt={1}/>)
    expect(await screen.findByRole('status')).toHaveTextContent('still loading')
    await new Promise(resolve => setTimeout(resolve, 0))
    expect(backend.getMasteryReport).toHaveBeenCalledTimes(1)
    screen.getByRole('button', { name: 'Try again' }).click()
    expect(await screen.findByText(/after the next inventory refresh/)).toBeInTheDocument()
  })

  it('reports a failed read in words', async () => {
    backend.getMasteryReport.mockRejectedValue('the planner file is damaged')
    render(<MasteryReportPanel accessMode="full" syncedAt={1}/>)
    expect(await screen.findByRole('status')).toHaveTextContent('Mastery progress is unavailable: the planner file is damaged')
  })
})
