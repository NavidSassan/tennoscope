import { describe, expect, it } from 'vitest'
import { liveEntries, timeLeft, type NowFeed } from './nowFeed'

// Sunday 2026-12-06 23:33:20 UTC.
const NOW = 1_796_600_000
const at = (unix: number) => new Date(unix * 1000)

describe('now feed countdown', () => {
  it('counts down from the absolute expiry, as the Rust side words it', () => {
    expect(timeLeft(NOW + 41 * 60, at(NOW))).toBe('41m')
    expect(timeLeft(NOW + 2 * 3600 + 5 * 60, at(NOW))).toBe('2h 5m')
    expect(timeLeft(NOW + 3 * 86_400 + 4 * 3600, at(NOW))).toBe('3d 4h')
    expect(timeLeft(NOW + 59, at(NOW))).toBe('ending')
    expect(timeLeft(null, at(NOW))).toBe('')
  })

  it('drops entries that ended since the last fetch and keeps those without an end', () => {
    const feed: NowFeed = {
      entries: [
        { kind: 'baro', short: 'Baro: Prisma Rifle', text: '', expiresAt: NOW + 60, score: 1, paths: ['/a'] },
        { kind: 'invasion', short: 'Invasion Tamu: X', text: '', expiresAt: null, score: 1, paths: ['/b'] },
        { kind: 'fissure', short: 'Axi Capture · Y', text: '', expiresAt: NOW + 3600, score: 1, paths: ['/c'] },
      ],
      freshness: { fetchedAt: NOW - 30, dataAt: NOW - 60, offline: false },
      state: 'live',
      unavailable: null,
    }
    expect(liveEntries(feed, at(NOW + 120)).map(entry => entry.kind)).toEqual(['invasion', 'fissure'])
    expect(liveEntries(feed, at(NOW + 7200)).map(entry => entry.kind)).toEqual(['invasion'])
  })
})
