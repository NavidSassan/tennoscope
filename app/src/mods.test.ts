import { describe, expect, it } from 'vitest'
import { arcaneLabel, filterMissing, modsLead, syncLabel, upgradeCost, upgradeGaps, walletLabel, type ArcaneProgress, type ModsView } from './mods'
import fixture from './mods.fixture.json'

const view = fixture as ModsView

const arcane = (overrides: Partial<ArcaneProgress>): ArcaneProgress => ({
  path: '/a', name: 'Primary Merciless', copies: 11, needed: 21, max_rank: 5, rank: 0, reachable_rank: 3, state: 'short', ...overrides,
})

describe('modsLead', () => {
  it('opens with the most valuable augment for a held Warframe', () => {
    expect(modsLead(view)).toBe('10 augments for your Warframes are missing, Antimatter Mine for Nova, Nova Prime first (400p); 1 arcane ready to fuse to max rank; 10 equipped mods below max rank (1,180 Endo); 9 arcanes short of max rank.')
  })

  it('says so when no augment is missing and nothing else is left', () => {
    expect(modsLead({ ...view, missing: view.missing.filter(card => !card.augment_for.length), upgrades: [], arcanes: [] }))
      .toBe('6 cards missing, no augment for your Warframes.')
    expect(modsLead({ ...view, missing: [], upgrades: [], arcanes: [] })).toBe('Every mod and arcane is held.')
  })
})

describe('walletLabel', () => {
  it('compares the cost with what is held, and never reads an unknown wallet as zero', () => {
    expect(walletLabel(1180, 12000, 'Endo')).toBe('1,180 of 12,000 Endo held')
    expect(walletLabel(1180, 600, 'Endo')).toBe('1,180 Endo, short 580')
    expect(walletLabel(1180, null, 'Endo')).toBe('1,180 Endo, held unknown')
    expect(walletLabel(1180, 0, 'Endo')).toBe('1,180 Endo, short 1,180')
  })
})

describe('arcaneLabel', () => {
  it('reads each state', () => {
    expect(arcaneLabel(arcane({}))).toBe('11/21 copies · rank 3 of 5 reachable now')
    expect(arcaneLabel(arcane({ copies: 22, rank: 5, reachable_rank: 5, state: 'spare' }))).toBe('22/21 copies · 1 spare copy')
    expect(arcaneLabel(arcane({ copies: 21, rank: 5, reachable_rank: 5, state: 'maxed' }))).toBe('21/21 copies · maxed')
    // 21 loose copies are not a rank-5 arcane yet.
    expect(arcaneLabel(arcane({ copies: 21, reachable_rank: 5, state: 'ready' }))).toBe('21/21 copies · fuse to rank 5 now')
    expect(arcaneLabel(arcane({ copies: 23, reachable_rank: 5, state: 'ready' }))).toBe('23/21 copies · fuse to rank 5 now, 2 spare copies after')
    expect(arcaneLabel(arcane({ copies: 2, needed: null, max_rank: null, state: 'unknown' }))).toBe('2 copies · max rank unknown')
  })
})

describe('filterMissing', () => {
  it('splits augments for held Warframes from the rest by type', () => {
    expect(filterMissing(view.missing, 'augments')).toHaveLength(10)
    expect(filterMissing(view.missing, 'all')).toHaveLength(16)
    expect(filterMissing(view.missing, 'warframe').every(card => card.group === 'warframe')).toBe(true)
  })
})

describe('upgradeGaps', () => {
  it('names every row the rank-up list could not judge', () => {
    expect(upgradeGaps(view)).toBe('3 equipped mods with an unknown max rank')
    expect(upgradeGaps({ ...view, upgrades_unknown: 0 })).toBeNull()
    expect(upgradeGaps({ ...view, upgrades_unknown: 0, equipped_unknown: 1 })).toBe('1 mod whose equipped count is unknown')
  })
})

describe('upgradeCost', () => {
  it('says a partial total is a subtotal, and an all-unknown one is unknown rather than 0', () => {
    expect(upgradeCost(view)).toBe('1,180 Endo')
    expect(upgradeCost({ ...view, upgrades_unpriced: 3 })).toBe('1,180 Endo for 7 of them, the rest unknown')
    expect(upgradeCost({ ...view, upgrades_unpriced: 10, upgrade_total: { endo: 0, credits: 0 } })).toBe('cost unknown')
  })
})

describe('syncLabel', () => {
  it('dates the stored sync the figures come from', () => {
    expect(syncLabel(1796583274)).toBe('the sync of 6 Dec 2026')
    expect(syncLabel(null)).toBe('the last sync')
  })
})
