import { describe, expect, it } from 'vitest'
import { emptyFoundryView, foundryHeadline, readyBuilds, timeLeft, type FoundryView, type NextBuild } from './foundry'

const NOW = 1_765_000_000_000
const HOUR = 3_600_000

const timer = (name: string, completes_at_ms: number | null) => ({
  recipe: `/Lotus/Types/Recipes/${name}Blueprint`, result: null, name, completes_at_ms, ready: false,
})
const next = (name: string): NextBuild => ({
  path: `/Lotus/Test/${name}`, name, start: [], credits_needed: 0, credits_short: 0, short: [],
})
const view = (over: Partial<FoundryView>): FoundryView => ({ ...emptyFoundryView(), available: true, builds_known: true, ...over })

describe('readyBuilds', () => {
  it('uses the caller clock, not the ready flag frozen at sync time', () => {
    const v = view({ builds: [timer('Gauss Prime', NOW + HOUR), timer('Forma', NOW - 1), timer('Odd', null)] })
    expect(readyBuilds(v, NOW).map(b => b.name)).toEqual(['Forma'])
    expect(readyBuilds(v, NOW + HOUR).map(b => b.name)).toEqual(['Forma', 'Gauss Prime'])
  })
})

describe('timeLeft', () => {
  it('reads days, hours and minutes', () => {
    expect(timeLeft(NOW + 26 * HOUR + 60_000, NOW)).toBe('1d 2h')
    expect(timeLeft(NOW + 3 * HOUR + 20 * 60_000, NOW)).toBe('3h 20m')
    expect(timeLeft(NOW + 5 * 60_000, NOW)).toBe('5m')
    expect(timeLeft(NOW + 30_000, NOW)).toBe('under a minute')
  })
})

describe('foundryHeadline', () => {
  it('leads with what to claim, then says the idle Foundry should start the first ready set', () => {
    const v = view({
      builds: [timer('Gauss Prime', NOW - 1)],
      ready: [next('Garuda')],
      blocked: [next('Mios'), next('Kesheg')],
    })
    expect(foundryHeadline(v, NOW)).toBe('Gauss Prime is ready to claim; the Foundry is idle: start Garuda; 2 sets short on resources')
  })

  it('counts several claimable builds and says "next" while something still builds', () => {
    const v = view({
      builds: [timer('Gauss Prime', NOW - 1), timer('Forma', NOW - 1), timer('Forma', NOW + HOUR)],
      ready: [next('Garuda'), next('Mios')],
    })
    expect(foundryHeadline(v, NOW)).toBe('2 builds are ready to claim; start Garuda next (+1 more)')
  })

  it('says when the next build finishes when nothing can be started', () => {
    const v = view({ builds: [timer('Forma', NOW + 26 * HOUR), timer('Gauss Prime', NOW + 3 * HOUR + 20 * 60_000)] })
    expect(foundryHeadline(v, NOW)).toBe('Gauss Prime finishes in 3h 20m')
  })

  it('names one blocked set and keeps unknown Foundry contents apart from an idle one', () => {
    expect(foundryHeadline(view({ blocked: [next('Mios')] }), NOW)).toBe('Mios is short on resources')
    expect(foundryHeadline(view({}), NOW)).toBe('The Foundry is idle and no set has all its parts yet')
    expect(foundryHeadline(view({ builds_known: false }), NOW)).toBe('No set has all its parts yet')
    expect(foundryHeadline(view({ builds_known: false, ready: [next('Garuda')] }), NOW)).toBe('Start Garuda next')
  })

  it('says the view is not computed rather than calling the Foundry idle', () => {
    expect(foundryHeadline(emptyFoundryView(), NOW)).toBe('Foundry plan not computed yet')
  })
})
