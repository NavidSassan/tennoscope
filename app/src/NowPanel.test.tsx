import { act, cleanup, render, screen, fireEvent } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const api = vi.hoisted(() => ({ getNowFeed: vi.fn() }))
vi.mock('./nowFeed', async importOriginal => ({ ...await importOriginal<typeof import('./nowFeed')>(), ...api }))
const events = vi.hoisted(() => ({ listener: undefined as undefined | (() => void), listen: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({
  listen: events.listen.mockImplementation((_event: string, listener: () => void) => {
    events.listener = listener
    return Promise.resolve(() => { events.listener = undefined })
  }),
}))

import { NowPanel } from './NowPanel'
import type { NowFeed } from './nowFeed'

// Sunday 2026-12-06 23:33:20 UTC.
const NOW = 1_796_600_000

function feed(overrides: Partial<NowFeed> = {}): NowFeed {
  return {
    entries: [
      { kind: 'fissure', short: 'Lith Capture: Lith Q3', text: 'Lith Capture fissure on Mantle (Earth): crack Lith Q3 Radiant for Bronco Prime Blueprint.', expiresAt: NOW + 41 * 60, score: 2, paths: ['/bp'] },
      { kind: 'invasion', short: 'Invasion: Bronco Prime Barrel', text: 'Invasion on Tamu (Kuva Fortress) gives Bronco Prime Barrel; 40% done, end unknown.', expiresAt: null, score: 1, paths: ['/barrel'] },
      { kind: 'baro', short: 'Baro: Prisma Grakata', text: 'Baro Ki\'Teer at Larunda Relay (Mercury) sells Prisma Grakata.', expiresAt: NOW + 2 * 86_400 + 3 * 3600, score: 1, paths: ['/grakata'] },
    ],
    freshness: { fetchedAt: NOW - 30, dataAt: NOW - 60, offline: false },
    state: 'live',
    unavailable: null,
    ...overrides,
  }
}

const shown = () => screen.queryAllByRole('listitem').map(item => item.textContent)

beforeEach(() => {
  vi.useFakeTimers({ shouldAdvanceTime: false, toFake: ['setInterval', 'clearInterval', 'Date'] })
  vi.setSystemTime(NOW * 1000)
  api.getNowFeed.mockReset()
})
afterEach(() => {
  cleanup()
  vi.useRealTimers()
})

async function open(next: NowFeed) {
  api.getNowFeed.mockResolvedValue(next)
  render(<NowPanel snapshotAt={1}/>)
  await act(async () => {})
}

describe('the Now panel', () => {
  it('lists what serves the goal now, best first, each with its time left', async () => {
    await open(feed())
    expect(shown()).toEqual([
      expect.stringMatching(/Lith Capture fissure on Mantle.*41m$/),
      expect.stringMatching(/Invasion on Tamu.*end unknown\.$/),
      expect.stringMatching(/Baro Ki'Teer.*2d 3h$/),
    ])
  })

  it('counts down locally and drops an entry once it ends, without asking the backend', async () => {
    await open(feed())
    expect(api.getNowFeed).toHaveBeenCalledTimes(1)
    await act(async () => { vi.advanceTimersByTime(30 * 60 * 1000) })
    expect(shown()[0]).toMatch(/Lith Capture.*11m$/)
    await act(async () => { vi.advanceTimersByTime(12 * 60 * 1000) })
    expect(shown()).toHaveLength(2)
    expect(shown().join(' ')).not.toMatch(/Lith Capture/)
    expect(api.getNowFeed).toHaveBeenCalledTimes(1)
  })

  it('reads the feed again when the worldstate is refreshed', async () => {
    await open(feed())
    api.getNowFeed.mockResolvedValue(feed({ entries: [] }))
    await act(async () => { events.listener?.() })
    expect(api.getNowFeed).toHaveBeenCalledTimes(2)
    expect(shown()).toEqual([])
    expect(screen.getByText('Nothing running serves your goal')).toBeTruthy()
  })

  it('says it is working from the cache when offline', async () => {
    await open(feed({ state: 'offline', freshness: { fetchedAt: NOW - 3 * 3600, dataAt: NOW - 3 * 3600, offline: true } }))
    expect(screen.getByText(/Offline: counting down from the worldstate saved 3h 0m ago\. Invasions are hidden until it is live again/)).toBeTruthy()
    expect(shown()).toHaveLength(3)
  })

  it('shows the four best and the rest on request, so the plan below stays on the first screen', async () => {
    const base = feed().entries[0]
    const entries = Array.from({ length: 6 }, (_, index) => ({ ...base, text: `Offer ${index + 1}` }))
    await open(feed({ entries }))
    expect(shown()).toHaveLength(4)
    expect(shown()[0]).toContain('Offer 1')
    fireEvent.click(screen.getByRole('button', { name: 'Show all 6' }))
    expect(shown()).toHaveLength(6)
    fireEvent.click(screen.getByRole('button', { name: 'Show fewer' }))
    expect(shown()).toHaveLength(4)
  })

  it('says when warframestat itself has fallen behind, and that invasions wait for it', async () => {
    await open(feed({ state: 'lagging', freshness: { fetchedAt: NOW - 30, dataAt: NOW - 2 * 3600 - 300, offline: false } }))
    expect(screen.getByText(/warframestat\.us has not updated for 2h 5m/)).toBeTruthy()
    expect(screen.getByText(/Invasions are hidden until it does/)).toBeTruthy()
    expect(shown()).toHaveLength(3)
  })

  it('says nothing about freshness while the worldstate is live', async () => {
    await open(feed({}))
    expect(screen.queryByText(/Offline|has not updated/)).toBeNull()
  })

  it('says why there is nothing to match against, and reads again once item data loads', async () => {
    api.getNowFeed.mockResolvedValue(feed({ entries: [], unavailable: 'no_graph' }))
    const { rerender } = render(<NowPanel snapshotAt={1} sourcesRevision="catalog:loading"/>)
    await act(async () => {})
    expect(screen.getByText('Item data is still loading')).toBeTruthy()
    api.getNowFeed.mockResolvedValue(feed())
    rerender(<NowPanel snapshotAt={1} sourcesRevision="catalog:ready"/>)
    await act(async () => {})
    expect(shown()).toHaveLength(3)
  })

  it('reads the feed again when the goals or the scoring change', async () => {
    api.getNowFeed.mockResolvedValue(feed())
    const { rerender } = render(<NowPanel snapshotAt={1} planRevision="goals:a"/>)
    await act(async () => {})
    expect(api.getNowFeed).toHaveBeenCalledTimes(1)
    rerender(<NowPanel snapshotAt={1} planRevision="goals:a"/>)
    await act(async () => {})
    expect(api.getNowFeed).toHaveBeenCalledTimes(1)
    rerender(<NowPanel snapshotAt={1} planRevision="goals:b"/>)
    await act(async () => {})
    expect(api.getNowFeed).toHaveBeenCalledTimes(2)
  })

  it('says when no worldstate has been fetched yet', async () => {
    await open(feed({ entries: [], state: 'unavailable', freshness: { fetchedAt: null, dataAt: null, offline: true } }))
    expect(screen.getByText('No worldstate yet')).toBeTruthy()
  })
})
