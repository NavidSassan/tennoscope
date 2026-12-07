import { describe, expect, it } from 'vitest'
import fixture from './planner.fixture.json'
import { closestSet, durationLabel, filterSets, goalLabel, plannedGoalLabel, runValueLabel, sameGoal, wishlistActive, type WishRelic, partLabel, partsFraction, percent, refineTotals, routeLabel, sourcesRevision, targetChoices, type PlannerView, type RefineAdvice, type SetProgress, livePriceNote } from './planner'

// The payload the backend's shape test (crates/app-core/tests/planner_view.rs) pins, cut from the
// real account the Python planner was run on.
const view = fixture as unknown as PlannerView

function set(overrides: Partial<SetProgress>): SetProgress {
  return {
    path: '/Lotus/Test', name: 'Test', gear: 'primary', prime: false, vaulted: false, relic_status: null, mastery_rank: null,
    state: 'some_parts', parts_held: 1, parts_needed: 2, missing_parts: [], missing_resources: [],
    credits_needed: 0, credits_short: null, awaiting: [], ...overrides,
  }
}

describe('percent', () => {
  it('rounds a 0–1 chance to a whole percent', () => {
    expect(percent(0.6433)).toBe('64%')
    expect(percent(0.255)).toBe('26%')
    expect(percent(1)).toBe('100%')
  })

  it('never rounds a real chance down to zero', () => {
    // 0.4% is still a chance a player can farm for; "0%" would say it can't drop.
    expect(percent(0.004)).toBe('<1%')
    expect(percent(0)).toBe('0%')
  })
})

describe('goalLabel', () => {
  it('names each goal kind the way the player asked for it', () => {
    expect(goalLabel({ id: 1, goal: { kind: 'completion' }, target_name: null })).toBe('Game completion')
    expect(goalLabel({ id: 2, goal: { kind: 'target', item: '/Lotus/Weapons/Tenno/Pistols/PrimeAkbolto/PrimeAkbolto' }, target_name: 'Akbolto Prime' })).toBe('Akbolto Prime')
    expect(goalLabel({ id: 3, goal: { kind: 'next_of_type', gear: 'archgun' }, target_name: null })).toBe('Next new archgun')
  })

  it('falls back to the path for a target the catalog no longer names', () => {
    expect(goalLabel({ id: 4, goal: { kind: 'target', item: '/Lotus/Weapons/Gone' }, target_name: null })).toBe('/Lotus/Weapons/Gone')
  })
})

describe('partLabel', () => {
  it('drops the set name the row already shows', () => {
    expect(partLabel('Akbolto Prime Receiver', 'Akbolto Prime')).toBe('Receiver')
    expect(partLabel('Baruuk Prime Neuroptics Blueprint', 'Baruuk Prime')).toBe('Neuroptics Blueprint')
  })

  it('keeps names that only contain the set name somewhere else', () => {
    // Bolto Prime is inside "Akbolto Prime", but its parts are not Akbolto's.
    expect(partLabel('Akbolto Prime Receiver', 'Bolto Prime')).toBe('Akbolto Prime Receiver')
    expect(partLabel('Kohmak Blueprint', 'Twin Kohmak')).toBe('Kohmak Blueprint')
    expect(partLabel('Lex Prime', 'Lex Prime')).toBe('Lex Prime')
  })
})

describe('partsFraction', () => {
  it('reads held over needed parts', () => {
    expect(partsFraction(set({ parts_held: 5, parts_needed: 6 }))).toBe('5/6')
  })
})

describe('closestSet', () => {
  it('is the first started set, not the first row', () => {
    const sets = [set({ name: 'Ready', state: 'all_parts' }), set({ name: 'Fresh', state: 'not_started', parts_held: 0 }), set({ name: 'Close', state: 'some_parts' })]
    expect(closestSet(sets)?.name).toBe('Close')
    expect(closestSet([set({ state: 'mastered' })])).toBeNull()
  })

  it('is Akbolto Prime on the real account, as the Python planner says', () => {
    expect(closestSet(view.sets.sets)?.name).toBe('Akbolto Prime')
  })
})

describe('filterSets', () => {
  const sets = [
    set({ name: 'Started prime', state: 'some_parts', prime: true, gear: 'warframe' }),
    set({ name: 'Ready', state: 'all_parts' }),
    // All parts held, but the build itself can't start: these are not ready to build.
    set({ name: 'Short', state: 'all_parts', missing_resources: [{ path: '/m', name: 'Mutagen Mass', held: 3, needed: 4 }] }),
    set({ name: 'Broke', state: 'all_parts', credits_needed: 25000, credits_short: 5000 }),
    // Every part counted, but one only as a Foundry build still running: the build waits for it.
    set({ name: 'Waiting', state: 'all_parts', awaiting: [{ path: '/b', name: 'Waiting Barrel' }] }),
    // An unknown wallet is not a shortfall: the build stays ready, and the row says the wallet is unknown.
    set({ name: 'Unknown wallet', state: 'all_parts', credits_needed: 25000, credits_short: null }),
    set({ name: 'Built', state: 'built' }),
    set({ name: 'Building', state: 'building' }),
    set({ name: 'Untouched', state: 'not_started', parts_held: 0 }),
    set({ name: 'Done', state: 'mastered' }),
  ]
  const names = (filter: Parameters<typeof filterSets>[1]) => filterSets(sets, filter).map(entry => entry.name)

  it('groups states the way the player acts on them', () => {
    expect(names({ group: 'started', gear: 'all', prime: 'all' })).toEqual(['Started prime'])
    expect(names({ group: 'ready', gear: 'all', prime: 'all' })).toEqual(['Ready', 'Unknown wallet'])
    expect(names({ group: 'blocked', gear: 'all', prime: 'all' })).toEqual(['Short', 'Broke', 'Waiting'])
    expect(names({ group: 'level', gear: 'all', prime: 'all' })).toEqual(['Built', 'Building'])
    expect(names({ group: 'not_started', gear: 'all', prime: 'all' })).toEqual(['Untouched'])
  })

  it('opens on what to do next: sets ready to build first, then the started ones', () => {
    // F4 lists "Started prime" before "Ready"; a build that can start now leads anyway.
    expect(names({ group: 'next', gear: 'all', prime: 'all' })).toEqual(['Ready', 'Unknown wallet', 'Started prime'])
  })

  it('never lists mastered items, even under All', () => {
    expect(names({ group: 'all', gear: 'all', prime: 'all' })).not.toContain('Done')
    expect(names({ group: 'all', gear: 'all', prime: 'all' })).toHaveLength(9)
  })

  it('leaves misc out of every type, as sets.py does, until misc is picked', () => {
    const withMisc = [...sets, set({ name: 'Kitgun', gear: 'misc' })]
    expect(filterSets(withMisc, { group: 'all', gear: 'all', prime: 'all' }).map(entry => entry.name)).not.toContain('Kitgun')
    expect(filterSets(withMisc, { group: 'all', gear: 'misc', prime: 'all' }).map(entry => entry.name)).toEqual(['Kitgun'])
  })

  it('narrows by gear type and by Prime', () => {
    expect(names({ group: 'all', gear: 'warframe', prime: 'all' })).toEqual(['Started prime'])
    expect(names({ group: 'all', gear: 'all', prime: 'non_prime' })).not.toContain('Started prime')
    expect(names({ group: 'all', gear: 'all', prime: 'prime' })).toEqual(['Started prime'])
  })
})

describe('targetChoices', () => {
  it('gives every item its own choice by path, and tells apart items that share a name', () => {
    const choices = targetChoices([
      set({ path: '/Lotus/Weapons/Tenno/Grimoire/Grimoire', name: 'Grimoire', gear: 'secondary' }),
      set({ path: '/Lotus/Weapons/Tenno/Grimoire/GrimoireAlt', name: 'Grimoire', gear: 'secondary' }),
      set({ path: '/Lotus/Powersuits/Excalibur/Excalibur', name: 'Excalibur', gear: 'warframe' }),
      set({ path: '/Lotus/Done', name: 'Done', state: 'mastered' }),
    ])
    expect(choices).toEqual([
      { path: '/Lotus/Powersuits/Excalibur/Excalibur', label: 'Excalibur' },
      { path: '/Lotus/Weapons/Tenno/Grimoire/Grimoire', label: 'Grimoire (Grimoire)' },
      { path: '/Lotus/Weapons/Tenno/Grimoire/GrimoireAlt', label: 'Grimoire (GrimoireAlt)' },
    ])
  })
})

describe('refineTotals', () => {
  const row = (relic_path: string, verdict: RefineAdvice['verdict'], copies: number, traces: number): RefineAdvice => ({
    relic_path, relic_name: relic_path, verdict, from: 'intact', to: verdict === 'no' ? null : 'flawless', copies, traces,
    chance_before: 0.1, chance_after: 0.2, score_before: 1, score_after: 2,
  })
  it('counts the copies the plan refines and the relics they belong to, not the rows', () => {
    // Two stacks of one relic (Intact and Exceptional) are one relic, and a stack of 3 is 3 copies.
    const advice = [row('/a', 'refine', 3, 150), row('/a', 'refine', 1, 25), row('/b', 'refine', 2, 100), row('/c', 'later', 0, 50), row('/d', 'no', 0, 0)]
    expect(refineTotals(advice)).toEqual({ copies: 6, relics: 2 })
  })
})

describe('durationLabel', () => {
  it('reads a build time in the largest whole units', () => {
    expect(durationLabel(86400)).toBe('1 d')
    expect(durationLabel(259200 + 7200)).toBe('3 d 2 h')
    expect(durationLabel(43200)).toBe('12 h')
    expect(durationLabel(60)).toBe('1 min')
  })
})

describe('sourcesRevision', () => {
  it('changes when a source degrades but keeps its last success', () => {
    const ready = { state: 'ready' as const, message: 'Prices loaded', last_success: '1796583274' }
    const degraded = { state: 'degraded' as const, message: 'Price reload failed; showing cached prices', last_success: '1796583274' }
    expect(sourcesRevision([ready, ready])).not.toBe(sourcesRevision([ready, degraded]))
    expect(sourcesRevision([ready, ready])).toBe(sourcesRevision([{ ...ready }, { ...ready }]))
  })
})

describe('routeLabel', () => {
  it('reads a relic route with its refinement and expected cracks', () => {
    expect(routeLabel({ kind: 'relic', relic_path: '/r', relic_name: 'Axi A3', refinement: 'radiant', chance: 0.1, runs: 10, held: 6, vaulted: true })).toBe('Axi A3 Radiant ×6 · 10% · ~10 cracks')
    expect(routeLabel({ kind: 'relic', relic_path: '/r', relic_name: 'Lith L8', refinement: 'intact', chance: 0.11, runs: 9.1, held: 0, vaulted: false })).toBe('Lith L8 · 11% · ~9 cracks')
    expect(routeLabel({ kind: 'relic', relic_path: '/r', relic_name: 'Lith L8', refinement: 'intact', chance: 0.11, runs: 9.1, held: null, vaulted: false })).toBe('Lith L8 · 11% · ~9 cracks')
  })

  it('reads a farm route as place, rotation, chance and runs', () => {
    expect(routeLabel({ kind: 'farm', source: 'mission', place: 'Sedna/Kappa', activity: 'Disruption', stage: null, rotation: 'C', chance: 0.0712, quantity: 1, runs: 14 })).toBe('Sedna/Kappa (Disruption), rot. C · 7% · ~14 runs')
    expect(routeLabel({ kind: 'farm', source: 'bounty', place: 'Cetus', activity: 'Level 40 - 60', stage: 'Stage 3', rotation: 'A', chance: 0.1, quantity: 1, runs: 10 })).toBe('Cetus (Level 40 - 60), Stage 3, rot. A · 10% · ~10 runs')
    // An enemy's chance is per kill: the estimate is in kills, never in missions.
    expect(routeLabel({ kind: 'farm', source: 'enemy', place: 'Kuva Guardian', activity: null, stage: null, rotation: null, chance: 0.02, quantity: 1, runs: 50 })).toBe('Kuva Guardian · 2% per kill · ~50 kills')
    // A drop location the graph could not type says its chance and guesses no count.
    expect(routeLabel({ kind: 'farm', source: 'other', place: 'Somewhere odd', activity: null, stage: null, rotation: null, chance: 0.05, quantity: 1, runs: 20 })).toBe('Somewhere odd · 5%')
  })

  it('quotes the whole count, live first, the daily estimate with ~', () => {
    // 2 copies at 4.6p daily: the total, not the unit price, is what the player pays.
    expect(routeLabel({ kind: 'buy', total_live: 9, unit_daily: 4.6, total_daily: 9.2 })).toBe('Buy 9p live · ~9p daily')
    expect(routeLabel({ kind: 'buy', total_live: 9, unit_daily: null, total_daily: null })).toBe('Buy 9p live')
    expect(routeLabel({ kind: 'buy', total_live: null, unit_daily: 5, total_daily: 10 })).toBe('Buy ~10p')
    expect(routeLabel({ kind: 'buy', total_live: null, unit_daily: null, total_daily: null })).toBe('Buy (no price yet)')
  })

  it('says what one press of the live-price refresh did', () => {
    expect(livePriceNote({ asked: 60, remaining: 85, rate_limited: false })).toBe('Asked warframe.market about 60 items; 85 more to ask: press again.')
    expect(livePriceNote({ asked: 1, remaining: 0, rate_limited: false })).toBe('Asked warframe.market about 1 item. Live prices are up to date.')
    expect(livePriceNote({ asked: 0, remaining: 0, rate_limited: false })).toBe('Live prices are up to date.')
    // A 429 is the server asking for a pause, not a failure: say so and say what is left.
    expect(livePriceNote({ asked: 12, remaining: 30, rate_limited: true })).toBe('warframe.market asked for a pause after 12 items; 30 more to ask: try again in a minute.')
    expect(livePriceNote({ asked: 0, remaining: 30, rate_limited: true })).toBe('warframe.market asked for a pause; 30 more to ask: try again in a minute.')
    // While the press is still working through the list, it says how far it is.
    expect(livePriceNote({ asked: 60, remaining: 85, rate_limited: false }, true)).toBe('Asking warframe.market: 60 done, 85 to go…')
  })

  it('reads vendor, standing, market and research routes', () => {
    expect(routeLabel({ kind: 'vendor', vendor: "Baro Ki'Teer", currency: '/d', currency_name: 'Orokin Ducats', cost: 1000, credits: 250000, units: 1, held: 210, until: null, relic: null })).toBe("Baro Ki'Teer · 1,000 Orokin Ducats + 250,000 credits (210 held)")
    // Varzia sells a relic: units are expected relics to crack, rounded up.
    expect(routeLabel({ kind: 'vendor', vendor: 'Varzia', currency: '/a', currency_name: 'Aya', cost: 1, credits: null, units: 3.9, held: 26, until: 1, relic: { relic_path: '/r', relic_name: 'Meso E8', chance: 0.2533 } })).toBe('Varzia (Meso E8, 25%) · 4× 1 Aya (26 held)')
    expect(routeLabel({ kind: 'standing', syndicate: 'Ostron', vendor: 'Hok', rank: 'Kin', standing: 5000, held_standing: null, rank_held: null })).toBe('Ostron (Hok) · Kin · 5,000 standing')
    // Cephalon Simaris names no rank.
    expect(routeLabel({ kind: 'standing', syndicate: 'Cephalon Simaris', vendor: null, rank: null, standing: 25000, held_standing: null, rank_held: null })).toBe('Cephalon Simaris · 25,000 standing')
    expect(routeLabel({ kind: 'market', credits: 50000, platinum: null, units: 1 })).toBe('Market blueprint · 50,000 credits, then build')
    expect(routeLabel({ kind: 'market', credits: null, platinum: 75, units: 1 })).toBe('Market · 75p, finished')
    // Prices are per unit; two missing copies say so instead of hiding the multiplier.
    expect(routeLabel({ kind: 'market', credits: 15000, platinum: null, units: 2 })).toBe('Market blueprint · 2× 15,000 credits, then build')
    expect(routeLabel({ kind: 'event', event: 'nightwave', name: null, cost: 50 })).toBe('Nightwave · 50 cred')
    expect(routeLabel({ kind: 'event', event: 'quest', name: 'The Second Dream', cost: null })).toBe('The Second Dream (Quest)')
    const build = { builds: 1, blueprint: null, credits: null, build_secs: null, resources: [] }
    expect(routeLabel({ kind: 'craft', blueprint_held: false, ready: false, build })).toBe('Craft it from its recipe')
    // Blueprint held but short (or the balance unknown): not ready, the build line shows why.
    expect(routeLabel({ kind: 'craft', blueprint_held: true, ready: false, build })).toBe('Blueprint held: build it')
    expect(routeLabel({ kind: 'craft', blueprint_held: true, ready: true, build })).toBe('Ready to build')
    expect(routeLabel({ kind: 'research', lab: 'Tenno Lab', hours: 72 })).toBe('Dojo research (Tenno Lab) · 72 h')
    expect(routeLabel({ kind: 'research', lab: null, hours: null })).toBe('Dojo research')
  })
})

describe('wishlist (F17)', () => {
  const relic: WishRelic = {
    path: '/R', name: 'Axi R1', vaulted: false, held: [0, 0, 1, 0], use: 'flawless', serves: 0, scores: [0.2],
    plat: [1, 2, 3.04, 4], ducats: [10, 20, 34.6, 40], value: [1, 2, 3.46, 4],
  }

  it('labels G4 and treats a second copy of it as the same goal', () => {
    expect(goalLabel({ id: 9, goal: { kind: 'max_value' }, target_name: null })).toBe('Most value per run')
    expect(sameGoal({ kind: 'max_value' }, { kind: 'max_value' })).toBe(true)
    expect(sameGoal({ kind: 'max_value' }, { kind: 'completion' })).toBe(false)
    expect(sameGoal({ kind: 'target', item: '/A' }, { kind: 'target', item: '/B' })).toBe(false)
  })

  it('reads a run at the refinement it is cracked at, in the chosen currency', () => {
    // Flawless is index 2: 3.04p, 34.6 ducats, 3.46p when ducats count at ÷ 10.
    expect(runValueLabel(relic, 'platinum')).toBe('3.0p')
    expect(runValueLabel(relic, 'ducats')).toBe('35 ducats')
    expect(runValueLabel(relic, 'both')).toBe('3.5p')
  })

  it("names a planned goal by its stored entry, and the fallback G1 alone", () => {
    const target = view.goals.find(entry => entry.goal.kind === 'target')!
    expect(plannedGoalLabel(view, target.goal)).toBe(target.target_name)
    const noG1 = { ...view, goals: view.goals.filter(entry => entry.goal.kind !== 'completion') }
    expect(plannedGoalLabel(noG1, { kind: 'completion' })).toBe('Game completion')
  })

  it('is on screen only when computed and more than G1 alone', () => {
    expect(wishlistActive(view)).toBe(false)
    expect(wishlistActive({ ...view, wishlist: { ...view.wishlist, available: true, active: true } })).toBe(true)
    expect(wishlistActive({ ...view, wishlist: { ...view.wishlist, available: true, active: false } })).toBe(false)
  })
})
