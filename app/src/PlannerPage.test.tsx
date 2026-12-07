import { act, cleanup, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const api = vi.hoisted(() => ({
  getPlannerView: vi.fn(), addPlannerGoal: vi.fn(), removePlannerGoal: vi.fn(), movePlannerGoal: vi.fn(),
  setPlannerSources: vi.fn(), setPlannerScoring: vi.fn(), setPlannerEconomy: vi.fn(),
  refreshLivePrices: vi.fn(), refreshWikiSources: vi.fn(),
}))
vi.mock('./planner', async importOriginal => ({ ...await importOriginal<typeof import('./planner')>(), ...api }))
const opener = vi.hoisted(() => ({ openUrl: vi.fn(() => Promise.resolve()) }))
vi.mock('@tauri-apps/plugin-opener', () => opener)
const events = vi.hoisted(() => ({ handlers: new Map<string, () => void>() }))
vi.mock('@tauri-apps/api/event', () => ({
  // Several components may listen for one event (the page and its Now panel): firing it calls each.
  listen: vi.fn((name: string, handler: () => void) => {
    const earlier = events.handlers.get(name)
    events.handlers.set(name, earlier ? () => { earlier(); handler() } : handler)
    return Promise.resolve(() => { events.handlers.delete(name) })
  }),
}))
// The Now panel has its own test; here it reads an empty feed, and the page's tests count its reads.
const nowFeed = vi.hoisted(() => ({
  getNowFeed: vi.fn(() => Promise.resolve({ entries: [], freshness: { fetchedAt: null, dataAt: null, offline: true }, state: 'unavailable', unavailable: 'no_sync' })),
}))
vi.mock('./nowFeed', async importOriginal => ({ ...await importOriginal<typeof import('./nowFeed')>(), ...nowFeed }))

import fixture from './planner.fixture.json'
import { PLAN_ROWS, PlannerPage } from './PlannerPage'
import type { PlannerView, SetProgress } from './planner'

const real = fixture as unknown as PlannerView
const copy = (): PlannerView => structuredClone(real)

/** The fixture with its sets list padded past one screen, so the cut and "Show all" are exercised. */
function withManySets(): PlannerView {
  const view = copy()
  const started = view.sets.sets.find(entry => entry.state === 'some_parts') as SetProgress
  const extra = Array.from({ length: PLAN_ROWS + 3 }, (_, index): SetProgress => ({ ...started, path: `/Lotus/Extra${index}`, name: `Extra ${index}`, parts_held: 1, parts_needed: 6 }))
  view.sets.sets = [...view.sets.sets, ...extra]
  return view
}

function unavailable(): PlannerView {
  const view = copy()
  view.sets = { available: false, sets: [] }
  view.relics = { available: false, relics: [], farm: [] }
  view.refining = { available: false, traces_held: null, traces_planned: 0, relics: [] }
  view.routes = { available: false, items: [], no_source: [], hidden_by_sources: 0 }
  view.mods = { ...view.mods, available: false, missing: [], upgrades: [], arcanes: [] }
  return view
}

async function open(view: PlannerView = copy(), props: Partial<{ snapshotAt: number | null; snapshotOnly: boolean }> = {}) {
  api.getPlannerView.mockResolvedValue(view)
  const result = render(<PlannerPage snapshotAt={props.snapshotAt ?? 1796583274} snapshotOnly={props.snapshotOnly ?? false}/>)
  await screen.findByRole('button', { name: 'Edit goals' })
  return result
}

/** The body row whose row header starts with `name`. */
function row(table: HTMLElement, name: string): HTMLElement | undefined {
  return within(table).getAllByRole('row').find(entry => within(entry).queryByRole('rowheader')?.textContent?.startsWith(name))
}
const bodyRows = (table: HTMLElement) => within(table).getAllByRole('row').slice(1)

const band = (summary: string) => document.querySelector(`[data-summary="${summary}"]`) as HTMLElement

beforeEach(() => {
  for (const fn of Object.values(api)) fn.mockReset()
  nowFeed.getNowFeed.mockClear()
})
afterEach(cleanup)

describe('the answer band', () => {
  it('answers each view in one cell, from the real account', async () => {
    await open()
    expect(within(band('crack')).getByText('Axi C5')).toBeInTheDocument()
    expect(within(band('crack')).getByText(/64% for a part you need/)).toBeInTheDocument()
    expect(within(band('closest')).getByText('Akbolto Prime')).toBeInTheDocument()
    expect(within(band('closest')).getByText('5/6 parts · missing Receiver')).toBeInTheDocument()
    expect(within(band('farm')).getByText('Axi A22')).toBeInTheDocument()
  })

  it('says a section is not computed yet instead of showing an empty answer', async () => {
    await open(unavailable())
    for (const cell of ['crack', 'closest', 'refine', 'farm']) {
      expect(within(band(cell)).getByText('–')).toBeInTheDocument()
      expect(within(band(cell)).getByText('Not computed yet')).toBeInTheDocument()
    }
    expect(screen.getByText('Sets not computed yet')).toBeInTheDocument()
    expect(screen.queryByRole('table', { name: 'Sets' })).not.toBeInTheDocument()
  })

  it('names the remedy when the plan is waiting on a sync, not on a missing engine', async () => {
    await open({ ...unavailable(), plan_unavailable: 'no_sync' })
    expect(screen.getByText(/Refresh the inventory once/)).toBeInTheDocument()
    expect(screen.queryByText(/not part of this build/)).not.toBeInTheDocument()
  })
})

describe('views', () => {
  it('opens the Foundry as the fifth view, its button counting builds ready to claim', async () => {
    await open()
    // The fixture's Garuda Systems finished long before the test's clock.
    const button = screen.getByRole('button', { name: /Foundry/ })
    expect(button).toHaveTextContent('1Foundry')
    await userEvent.click(button)
    expect(screen.getByRole('heading', { level: 2, name: /^Garuda Systems is ready to claim/ })).toBeInTheDocument()
    expect(screen.getByRole('table', { name: 'Resources to farm' })).toBeInTheDocument()
  })

  it('says the Foundry is not computed before the plan inputs exist', async () => {
    const view = copy()
    view.foundry = { ...view.foundry, available: false, builds: [], ready: [], waiting: [], blocked: [], shortfall: [], credits: null, missions: null }
    await open(view)
    const button = screen.getByRole('button', { name: /Foundry/ })
    expect(button).toHaveTextContent('–Foundry')
    await userEvent.click(button)
    expect(within(screen.getByRole('region', { name: 'Foundry' })).getByRole('heading', { level: 2 })).toHaveTextContent('Foundry plan not computed yet')
  })

  it('opens the mods view on the augments for your Warframes, counted on its button', async () => {
    await open()
    const button = screen.getByRole('button', { name: 'Mods' })
    expect(button).toHaveTextContent('10Mods')
    await userEvent.click(button)
    const missing = screen.getByRole('table', { name: 'Missing mods' })
    expect(bodyRows(missing)).toHaveLength(PLAN_ROWS)
    expect(row(missing, 'Antimatter Mine')).toBeDefined()
    cleanup()
    await open(unavailable())
    await userEvent.click(screen.getByRole('button', { name: 'Mods' }))
    expect(screen.getByRole('heading', { name: 'Mods not computed yet' })).toBeInTheDocument()
  })

  it('checks the wiki only on request and credits the refreshed mod source', async () => {
    const before = copy()
    before.settings.sources = 'everything'
    before.mods.missing[0].summary = null
    await open(before)
    const after = structuredClone(before)
    after.mods.missing[0].summary = 'Found in the synthetic test vault.'
    after.mods.missing[0].wiki_url = 'https://wiki.warframe.com/w/Antimatter_Mine'
    api.getPlannerView.mockResolvedValue(after)
    api.refreshWikiSources.mockResolvedValue({ fetched: 1, remaining: 0, stopped: false })
    await userEvent.click(screen.getByRole('button', { name: 'Mods' }))
    expect(api.refreshWikiSources).not.toHaveBeenCalled()
    await userEvent.click(screen.getByRole('button', { name: 'Look up missing sources on wiki' }))
    expect(api.refreshWikiSources).toHaveBeenCalledExactlyOnceWith('mods')
    const mods = within(screen.getByRole('table', { name: 'Missing mods' }))
    expect(await mods.findByText(/Found in the synthetic test vault/)).toBeInTheDocument()
    const credit = mods.getByRole('link', { name: 'Warframe Wiki, CC BY-NC-SA' })
    await userEvent.click(credit)
    expect(opener.openUrl).toHaveBeenLastCalledWith('https://wiki.warframe.com/w/Antimatter_Mine')
    expect(screen.getByText('Checked 1 wiki page.')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Routes' }))
    expect(screen.getByRole('button', { name: 'Look up missing sources on wiki' })).toBeInTheDocument()
    expect(screen.queryByText('Checked 1 wiki page.')).not.toBeInTheDocument()
  })

  it('opens on started sets, each part with its cheapest route', async () => {
    await open()
    const sets = screen.getByRole('table', { name: 'Sets' })
    expect(within(sets).getAllByRole('columnheader').map(cell => cell.textContent)).toEqual(['Parts', 'Set', 'Type', 'Vaulted', 'Status', 'Missing parts', 'Missing ingredients'])
    const akbolto = row(sets, 'Akbolto Prime') as HTMLElement
    const cells = within(akbolto).getAllByRole('cell').map(cell => cell.textContent)
    expect(cells.slice(0, 4)).toEqual(['5/6', 'Secondary · Prime', 'Vaulted', 'Some parts'])
    expect(within(akbolto).getByText('Receiver')).toBeInTheDocument()
    // The route summary F6 gives the part, joined by path.
    expect(within(akbolto).getByText(/Axi A3 ×6 held/)).toBeInTheDocument()
    expect(row(sets, 'Garuda Prime')).toBeUndefined()
  })

  it('filters sets by what the player does next', async () => {
    const user = userEvent.setup()
    await open()
    await user.click(screen.getByRole('button', { name: 'To level' }))
    const sets = screen.getByRole('table', { name: 'Sets' })
    expect(row(sets, 'Garuda Prime')).toBeDefined()
    expect(row(sets, 'Akbolto Prime')).toBeUndefined()
    await user.click(screen.getByRole('button', { name: 'Not started' }))
    await user.selectOptions(screen.getByRole('combobox', { name: 'Gear type' }), 'archgun')
    expect(screen.getByText('Nothing in this group')).toBeInTheDocument()
  })

  it('shows one screen of rows, then the rest on request', async () => {
    const user = userEvent.setup()
    const view = withManySets()
    await open(view)
    const started = view.sets.sets.filter(entry => entry.state === 'some_parts').length
    expect(bodyRows(screen.getByRole('table', { name: 'Sets' }))).toHaveLength(PLAN_ROWS)
    await user.click(screen.getByRole('button', { name: `Show all ${started}` }))
    expect(bodyRows(screen.getByRole('table', { name: 'Sets' }))).toHaveLength(started)
  })

  it('ranks relics with the chance at the refinement to crack, and changes the scoring', async () => {
    const user = userEvent.setup()
    await open()
    await user.click(screen.getByRole('button', { name: /Relics/ }))
    expect(screen.getByText(/at Intact next: 64% for a part you need/)).toBeInTheDocument()
    const table = screen.getByRole('table', { name: 'Relics to crack' })
    expect(within(table).getAllByRole('columnheader').map(cell => cell.textContent)).toEqual(['Relic', 'Owned', 'Vaulted', 'Chance', 'Refine?', 'Needed parts'])
    const first = bodyRows(table)[0]
    expect(within(first).getByRole('rowheader')).toHaveTextContent('Axi C5')
    expect(within(first).getAllByRole('cell').slice(0, 3).map(cell => cell.textContent)).toEqual(['4 Intact', 'Vaulted', '64% Intact'])
    expect(first).toHaveTextContent('Corinth Prime Barrel')

    const weighted = { ...copy(), settings: { ...real.settings, scoring: 'weighted' as const } }
    api.setPlannerScoring.mockResolvedValue(weighted)
    await user.click(screen.getByRole('button', { name: 'Weighted by plat' }))
    expect(api.setPlannerScoring).toHaveBeenCalledWith('weighted')
    await waitFor(() => expect(screen.getByRole('button', { name: 'Weighted by plat' })).toHaveAttribute('aria-pressed', 'true'))
  })

  it("answers relics.py's Refine? column from F5's advice for the same relic", async () => {
    const user = userEvent.setup()
    const view = copy()
    const [first, second] = view.relics.relics
    view.refining.relics = [
      { ...view.refining.relics[0], relic_path: first.path, relic_name: first.name, verdict: 'refine', from: 'intact', to: 'flawless', copies: 2 },
      { ...view.refining.relics[0], relic_path: second.path, relic_name: second.name, verdict: 'no', from: 'intact', to: null, copies: 0, traces: 0 },
    ]
    await open(view)
    await user.click(screen.getByRole('button', { name: /Relics/ }))
    const rows = bodyRows(screen.getByRole('table', { name: 'Relics to crack' }))
    const refine = (entry: HTMLElement) => within(entry).getAllByRole('cell')[3].textContent
    expect(refine(rows[0])).toBe('Refine → Flawless ×2')
    expect(refine(rows[1])).toBe('No')
    // A relic F5 gave no advice for says nothing rather than "No".
    expect(refine(rows[2])).toBe('–')
  })

  it('shows the chance after the trace plan refines a relic, as relics.py does', async () => {
    const user = userEvent.setup()
    const view = copy()
    const relic = view.relics.relics[0]
    relic.chance = [0.49, 0.53, 0.6, 0.63]
    relic.use = 'intact'
    relic.run_refinement = 'flawless'
    await open(view)
    expect(within(band('crack')).getByText(`${relic.name} Flawless`)).toBeInTheDocument()
    expect(within(band('crack')).getByText(/^60% for a part you need/)).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /Relics/ }))
    const first = bodyRows(screen.getByRole('table', { name: 'Relics to crack' }))[0]
    expect(within(first).getAllByRole('cell')[2]).toHaveTextContent('49% → 60% Flawless')
  })

  it('reads one advice row per held stack, and the Refine? cell shows the one that acts', async () => {
    const user = userEvent.setup()
    const view = copy()
    const relic = view.relics.relics[0]
    const base = view.refining.relics[0]
    // F5's order: refine rows first, so the held Radiant stack's "no" comes last. A join that keeps the
    // last row per relic would show "No" for a relic the plan does refine.
    view.refining.relics = [
      { ...base, relic_path: relic.path, relic_name: relic.name, verdict: 'refine', from: 'intact', to: 'radiant', copies: 1, traces: 100 },
      { ...base, relic_path: relic.path, relic_name: relic.name, verdict: 'no', from: 'radiant', to: null, copies: 0, traces: 0 },
    ]
    await open(view)
    await user.click(screen.getByRole('button', { name: /Relics/ }))
    const first = bodyRows(screen.getByRole('table', { name: 'Relics to crack' }))[0]
    expect(within(first).getAllByRole('cell')[3].textContent).toBe('Refine → Radiant')
    await user.click(screen.getByRole('button', { name: /Refining/ }))
    const rows = bodyRows(screen.getByRole('table', { name: 'Refining plan' }))
    expect(rows.map(entry => within(entry).getAllByRole('cell')[1].textContent)).toEqual(['Intact → Radiant', 'Radiant'])
  })

  it('marks a needed part only vaulted relics drop with (V)', async () => {
    const user = userEvent.setup()
    const view = copy()
    const relic = view.relics.relics[0]
    relic.rewards = relic.rewards.map(reward => ({ ...reward, vaulted_only: reward.needed && reward.name === 'Corinth Prime Barrel' }))
    await open(view)
    await user.click(screen.getByRole('button', { name: /Relics/ }))
    const first = bodyRows(screen.getByRole('table', { name: 'Relics to crack' }))[0]
    expect(first).toHaveTextContent('Corinth Prime Barrel (V)')
    expect(first).not.toHaveTextContent('Tipedo Prime Ornament (V)')
  })

  it('lists the refining plan, refine rows first, with what it spends', async () => {
    const user = userEvent.setup()
    await open()
    await user.click(screen.getByRole('button', { name: /Refining/ }))
    // The lead counts copies, as the rows prescribe them, not rows.
    const refine = real.refining.relics.filter(entry => entry.verdict === 'refine')
    const copies = refine.reduce((sum, entry) => sum + entry.copies, 0)
    expect(copies).toBeGreaterThan(refine.length)
    expect(screen.getByText(`${copies} copies`, { selector: 'b' })).toBeInTheDocument()
    expect(within(band('refine')).getByText(`${copies} copies`)).toBeInTheDocument()
    expect(screen.getByText(/of the 489 you hold/)).toBeInTheDocument()
    const verdicts = within(screen.getByRole('table', { name: 'Refining plan' })).getAllByRole('row').slice(1).map(row => row.getAttribute('data-verdict'))
    expect(verdicts).toEqual(['refine', 'refine', 'later', 'no'])
  })

  it('shows F14 as a fifth planner view, with no row of its own in the primary navigation', async () => {
    const user = userEvent.setup()
    await open()
    expect(screen.queryByRole('region', { name: 'Resets' })).not.toBeInTheDocument()
    await user.click(within(screen.getByRole('group', { name: 'Planner views' })).getByRole('button', { name: /Resets/ }))
    expect(screen.getByRole('region', { name: 'Resets' })).toBeInTheDocument()
    expect(screen.queryByRole('table', { name: 'Sets' })).not.toBeInTheDocument()
  })

  it('lists routes with the wiki credit next to wiki text, and toggles the sources', async () => {
    const user = userEvent.setup()
    await open()
    await user.click(screen.getByRole('button', { name: /Routes/ }))
    const dera = screen.getByRole('article', { name: 'Dera Vandal Receiver' })
    expect(within(dera).getByText('10p or invasions')).toBeInTheDocument()
    // The webview can't follow an external link itself; the system browser opens it.
    await user.click(within(dera).getByRole('link', { name: 'Warframe wiki, CC BY-NC-SA' }))
    expect(opener.openUrl).toHaveBeenCalledWith('https://wiki.warframe.com/w/Dera_Vandal')
    const paracesis = screen.getByRole('article', { name: 'Paracesis' })
    expect(within(paracesis).getByText(/^Build: Paracesis Blueprint 0\/1 · 25,000 credits · 1 d · Eidolon Shard 4\/5 · Orokin Ducats \?\/1,000$/)).toBeInTheDocument()
    // The build cost sits on the craft route; buying the finished item for platinum builds nothing.
    expect(within(paracesis).getByText(/^Build: Paracesis Blueprint/).closest('li')).toHaveAttribute('data-kind', 'craft')
    expect(within(paracesis).getByText('Market · 75p, finished')).toBeInTheDocument()
    expect(within(paracesis).queryByText('Craft it from its recipe')).not.toBeInTheDocument()

    expect(within(screen.getByRole('article', { name: 'Akbolto Prime Receiver' })).queryByText(/^Build:/)).not.toBeInTheDocument()
    const relicsOnly = { ...copy(), settings: { ...real.settings, sources: 'relics_only' as const }, routes: { ...real.routes, hidden_by_sources: 2 } }
    api.setPlannerSources.mockResolvedValue(relicsOnly)
    await user.click(screen.getByRole('button', { name: 'Relics only' }))
    expect(api.setPlannerSources).toHaveBeenCalledWith('relics_only')
    expect(await screen.findByText('2 items hidden: no relic drops them')).toBeInTheDocument()
  })
})

it('asks for live prices on a press, then shows the plan priced with them', async () => {
  const user = userEvent.setup()
  await open()
  await user.click(screen.getByRole('button', { name: /Routes/ }))
  const priced = copy()
  const item = priced.routes.items.find(entry => entry.routes.some(route => route.kind === 'buy'))!
  const buy = item.routes.find(route => route.kind === 'buy') as Extract<typeof item.routes[number], { kind: 'buy' }>
  buy.total_live = 41
  // One press works through the whole list, a batch at a time, and adds the batches up.
  api.refreshLivePrices.mockResolvedValueOnce({ asked: 60, remaining: 3, rate_limited: false })
  api.refreshLivePrices.mockResolvedValueOnce({ asked: 3, remaining: 0, rate_limited: false })
  api.getPlannerView.mockResolvedValue(priced)
  await user.click(screen.getByRole('button', { name: 'Refresh live prices' }))
  expect(await screen.findByText('Asked warframe.market about 63 items. Live prices are up to date.')).toBeInTheDocument()
  expect(api.refreshLivePrices).toHaveBeenCalledTimes(2)
  expect(within(screen.getByRole('article', { name: item.name })).getByText(/Buy 41p live/)).toBeInTheDocument()

  // A pause the server asks for ends the press there; it does not keep asking.
  api.refreshLivePrices.mockReset()
  api.refreshLivePrices.mockResolvedValue({ asked: 12, remaining: 30, rate_limited: true })
  await user.click(screen.getByRole('button', { name: 'Refresh live prices' }))
  expect(await screen.findByText('warframe.market asked for a pause after 12 items; 30 more to ask: try again in a minute.')).toBeInTheDocument()
  expect(api.refreshLivePrices).toHaveBeenCalledTimes(1)

  api.refreshLivePrices.mockRejectedValue('warframe.market could not be reached')
  await user.click(screen.getByRole('button', { name: 'Refresh live prices' }))
  expect(await screen.findByText('warframe.market could not be reached. The prices shown are the last ones read.')).toBeInTheDocument()
})

it('stops asking for live prices when the player says so, and leaves the other controls usable meanwhile', async () => {
  const user = userEvent.setup()
  await open()
  await user.click(screen.getByRole('button', { name: /Routes/ }))
  let finish: (value: { asked: number; remaining: number; rate_limited: boolean }) => void = () => {}
  api.refreshLivePrices.mockImplementation(() => new Promise(resolve => { finish = resolve }))
  api.getPlannerView.mockResolvedValue(copy())
  await user.click(screen.getByRole('button', { name: 'Refresh live prices' }))
  // Two minutes of asking must not lock the plan: the sources toggle still works.
  expect(screen.getByRole('button', { name: 'Relics only' })).toBeEnabled()
  await user.click(await screen.findByRole('button', { name: 'Stop asking' }))
  await act(async () => { finish({ asked: 60, remaining: 200, rate_limited: false }) })
  expect(await screen.findByText('Asked warframe.market about 60 items; 200 more to ask: press again.')).toBeInTheDocument()
  expect(api.refreshLivePrices).toHaveBeenCalledTimes(1)
  expect(screen.getByRole('button', { name: 'Refresh live prices' })).toBeEnabled()
})

it('leaves out a build cost the recipe does not state, instead of calling it zero', async () => {
  const user = userEvent.setup()
  const view = copy()
  const paracesis = view.routes.items.find(item => item.name === 'Paracesis')!
  const unknown = { builds: 1, blueprint: null, credits: null, build_secs: null, resources: [] }
  paracesis.build = unknown
  paracesis.routes = paracesis.routes.map(route => route.kind === 'craft' ? { ...route, build: unknown } : route)
  await open(view)
  await user.click(screen.getByRole('button', { name: /Routes/ }))
  expect(within(screen.getByRole('article', { name: 'Paracesis' })).getByText('Build: cost unknown')).toBeInTheDocument()
})

it('says ready to build only when the craft route is ready', async () => {
  const user = userEvent.setup()
  const view = copy()
  const paracesis = view.routes.items.find(item => item.name === 'Paracesis')!
  paracesis.routes = paracesis.routes.map(route => route.kind === 'craft' ? { ...route, blueprint_held: true, ready: true } : route)
  await open(view)
  await user.click(screen.getByRole('button', { name: /Routes/ }))
  expect(within(screen.getByRole('article', { name: 'Paracesis' })).getByText(/^Ready to build: Paracesis Blueprint/)).toBeInTheDocument()
})

it('shows each recipe with its own blueprint and costs', async () => {
  // Detron is built from DetronBlueprint or from CorpusHandcannonBlueprint, at different costs.
  const user = userEvent.setup()
  const view = copy()
  const paracesis = view.routes.items.find(item => item.name === 'Paracesis')!
  const craft = paracesis.routes.find(route => route.kind === 'craft')!
  if (craft.kind !== 'craft') throw new Error('craft route')
  paracesis.routes.push({
    ...craft,
    build: { builds: 1, blueprint: { path: '/Other', name: 'Other Blueprint', held: 1, needed: 1 }, credits: 15000, build_secs: null, resources: [] },
  })
  await open(view)
  await user.click(screen.getByRole('button', { name: /Routes/ }))
  const article = screen.getByRole('article', { name: 'Paracesis' })
  expect(within(article).getByText(/^Build: Paracesis Blueprint 0\/1 · 25,000 credits/)).toBeInTheDocument()
  expect(within(article).getByText('Build: Other Blueprint 1/1 · 15,000 credits')).toBeInTheDocument()
})

it('counts routed and unrouted items apart, and the total as their sum', async () => {
  const user = userEvent.setup()
  await open()
  await user.click(screen.getByRole('button', { name: /Routes/ }))
  const { items, no_source } = real.routes
  expect(screen.getByText(/to get:/).textContent).toBe(`${items.length + no_source.length} items to get: ${items.length} with a route, ${no_source.length} with no known source.`)
})

it('keeps a build short on resources or known credits out of Ready to build', async () => {
  const user = userEvent.setup()
  const view = copy()
  const ready = view.sets.sets.find(entry => entry.state === 'some_parts')!
  view.sets.sets = [
    { ...ready, path: '/Lotus/Catabolyst', name: 'Catabolyst', state: 'all_parts', missing_parts: [], missing_resources: [{ path: '/m', name: 'Mutagen Mass', held: 3, needed: 4 }] },
    { ...ready, path: '/Lotus/Garuda', name: 'Garuda', state: 'all_parts', missing_parts: [], missing_resources: [], credits_needed: 35000, credits_short: null },
    { ...ready, path: '/Lotus/Bronco', name: 'Bronco Prime', state: 'all_parts', missing_parts: [], missing_resources: [], credits_short: 0, awaiting: [{ path: '/Lotus/BroncoBarrel', name: 'Bronco Prime Barrel' }] },
  ]
  await open(view)
  await user.click(screen.getByRole('button', { name: 'Ready to build' }))
  let table = screen.getByRole('table', { name: 'Sets' })
  expect(row(table, 'Catabolyst')).toBeUndefined()
  expect(row(table, 'Bronco Prime')).toBeUndefined()
  expect(row(table, 'Garuda')).toHaveTextContent('35,000 credits (wallet unknown)')
  await user.click(screen.getByRole('button', { name: 'Short or waiting' }))
  table = screen.getByRole('table', { name: 'Sets' })
  expect(row(table, 'Catabolyst')).toHaveTextContent('Mutagen Mass 3/4')
  expect(row(table, 'Bronco Prime')).toHaveTextContent('Barrel building')
  expect(row(table, 'Garuda')).toBeUndefined()
})

describe('goals', () => {
  it('offers no goal or setting change while the planner file is not part of the build', async () => {
    const user = userEvent.setup()
    await open({ ...copy(), goals_available: false })
    expect(screen.getByRole('button', { name: 'Edit goals' })).toBeDisabled()
    await user.click(screen.getByRole('button', { name: /Relics/ }))
    expect(screen.getByRole('button', { name: 'Weighted by plat' })).toBeDisabled()
    await user.click(screen.getByRole('button', { name: /Routes/ }))
    expect(screen.getByRole('button', { name: 'Relics only' })).toBeDisabled()
  })

  it('can aim for either of two items that share a name, by path', async () => {
    const user = userEvent.setup()
    const view = copy()
    const base = view.sets.sets.find(entry => entry.state === 'some_parts')!
    view.sets.sets = [...view.sets.sets, { ...base, path: '/Lotus/Weapons/Grimoire/Grimoire', name: 'Grimoire' }, { ...base, path: '/Lotus/Weapons/Grimoire/GrimoireAlt', name: 'Grimoire' }]
    await open(view)
    await user.click(screen.getByRole('button', { name: 'Edit goals' }))
    api.addPlannerGoal.mockResolvedValue(copy())
    await user.type(screen.getByRole('combobox', { name: 'Item to aim for' }), 'Grimoire (GrimoireAlt)')
    await user.click(screen.getByRole('button', { name: 'Add goal' }))
    expect(api.addPlannerGoal).toHaveBeenCalledWith({ kind: 'target', item: '/Lotus/Weapons/Grimoire/GrimoireAlt' })
  })

  it('names the goal being planned for, then the rest in order', async () => {
    await open()
    expect(screen.getByText(/^Planning for/)).toHaveTextContent('Planning for Game completion, then Akbolto Prime, Next new primary')
  })

  it('adds a target picked by name, sending its path', async () => {
    const user = userEvent.setup()
    await open()
    await user.click(screen.getByRole('button', { name: 'Edit goals' }))
    api.addPlannerGoal.mockResolvedValue(copy())
    await user.type(screen.getByRole('combobox', { name: 'Item to aim for' }), 'Kronen Prime')
    await user.click(screen.getByRole('button', { name: 'Add goal' }))
    const kronen = real.sets.sets.find(entry => entry.name === 'Kronen Prime') as SetProgress
    expect(api.addPlannerGoal).toHaveBeenCalledWith({ kind: 'target', item: kronen.path })
  })

  it('refuses a goal already on the list and an item name it does not know', async () => {
    const user = userEvent.setup()
    await open()
    await user.click(screen.getByRole('button', { name: 'Edit goals' }))
    await user.click(screen.getByRole('button', { name: 'Completion' }))
    expect(screen.getByRole('button', { name: 'Already listed' })).toBeDisabled()
    await user.click(screen.getByRole('button', { name: 'One item' }))
    await user.type(screen.getByRole('combobox', { name: 'Item to aim for' }), 'Kronen Pri')
    expect(screen.getByRole('button', { name: 'Add goal' })).toBeDisabled()
  })

  it('moves and removes goals, but never the last one', async () => {
    const user = userEvent.setup()
    await open()
    await user.click(screen.getByRole('button', { name: 'Edit goals' }))
    api.movePlannerGoal.mockResolvedValue(copy())
    await user.click(screen.getByRole('button', { name: 'Move Next new primary up' }))
    expect(api.movePlannerGoal).toHaveBeenCalledWith(3, 1)
    expect(screen.getByRole('button', { name: 'Move Game completion up' })).toBeDisabled()

    const one = { ...copy(), goals: [real.goals[0]] }
    api.removePlannerGoal.mockResolvedValue(one)
    await user.click(screen.getByRole('button', { name: 'Remove Akbolto Prime' }))
    expect(api.removePlannerGoal).toHaveBeenCalledWith(2)
    expect(await screen.findByRole('button', { name: 'Remove Game completion' })).toBeDisabled()
  })

  it('reads the Now feed again for the new goal list when a goal is removed', async () => {
    const user = userEvent.setup()
    await open()
    await waitFor(() => expect(nowFeed.getNowFeed).toHaveBeenCalledTimes(1))
    await user.click(screen.getByRole('button', { name: 'Edit goals' }))
    api.removePlannerGoal.mockResolvedValue({ ...copy(), goals: [real.goals[0]] })
    await user.click(screen.getByRole('button', { name: 'Remove Akbolto Prime' }))
    await waitFor(() => expect(nowFeed.getNowFeed).toHaveBeenCalledTimes(2))
  })

  it('keeps the plan on screen and says so when a change fails', async () => {
    const user = userEvent.setup()
    await open()
    await user.click(screen.getByRole('button', { name: 'Edit goals' }))
    api.removePlannerGoal.mockRejectedValue(new Error('locked'))
    await user.click(screen.getByRole('button', { name: 'Remove Akbolto Prime' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not remove that goal.')
    expect(within(band('crack')).getByText('Axi C5')).toBeInTheDocument()
  })
})

describe('freshness', () => {
  it('lists every source with its age, or says it is not loaded', async () => {
    await open()
    const sources = screen.getByRole('region', { name: 'Data sources' })
    const rows = within(sources).getAllByRole('listitem')
    expect(rows.map(row => row.querySelector('.plan-source-name')?.textContent)).toEqual(['Inventory', 'Planner file', 'Item catalog', 'Public Export', 'Drop tables', 'Daily prices', 'warframe.market', 'Worldstate', 'Warframe wiki'])
    expect(rows[0]).toHaveClass('ready')
    expect(rows[0].querySelector('.plan-source-age')?.textContent).toMatch(/ago$/)
    expect(rows[3]).toHaveClass('idle')
    expect(rows[3].querySelector('.plan-source-age')?.textContent).toBe('not loaded')
    expect(rows[7]).toHaveClass('degraded')
  })

  it('reads the plan again once its inputs change in the background, such as the item graph loading', async () => {
    await open({ ...unavailable(), plan_unavailable: 'no_graph' })
    expect(api.getPlannerView).toHaveBeenCalledTimes(1)
    api.getPlannerView.mockResolvedValue(copy())
    await waitFor(() => expect(events.handlers.has('planner-inputs-changed')).toBe(true))
    events.handlers.get('planner-inputs-changed')!()
    expect(await screen.findByRole('table', { name: 'Sets' })).toBeInTheDocument()
    expect(api.getPlannerView).toHaveBeenCalledTimes(2)
  })

  it('reads the plan again when the worldstate is refreshed, so its Data sources row is current', async () => {
    await open()
    expect(api.getPlannerView).toHaveBeenCalledTimes(1)
    const stale = copy()
    stale.freshness = stale.freshness.map(row => row.source === 'worldstate' ? { ...row, state: 'degraded', message: 'Offline: counting down from the saved worldstate; invasions are hidden' } : row)
    api.getPlannerView.mockResolvedValue(stale)
    await waitFor(() => expect(events.handlers.has('now-feed-updated')).toBe(true))
    act(() => events.handlers.get('now-feed-updated')!())
    await waitFor(() => expect(api.getPlannerView).toHaveBeenCalledTimes(2))
    await waitFor(() => expect(screen.getByText('Worldstate').closest('li')).toHaveClass('degraded'))
  })

  it('reads the plan again when a new sync lands', async () => {
    const { rerender } = await open()
    expect(api.getPlannerView).toHaveBeenCalledTimes(1)
    rerender(<PlannerPage snapshotAt={1796583274} snapshotOnly={false}/>)
    expect(api.getPlannerView).toHaveBeenCalledTimes(1)
    rerender(<PlannerPage snapshotAt={1796590000} snapshotOnly={false}/>)
    await waitFor(() => expect(api.getPlannerView).toHaveBeenCalledTimes(2))
  })

  it('reads the plan again when a cached source updates, without a sync', async () => {
    api.getPlannerView.mockResolvedValue(copy())
    const { rerender } = render(<PlannerPage snapshotAt={1} sourcesRevision="a" snapshotOnly={false}/>)
    await screen.findByRole('button', { name: 'Edit goals' })
    rerender(<PlannerPage snapshotAt={1} sourcesRevision="b" snapshotOnly={false}/>)
    await waitFor(() => expect(api.getPlannerView).toHaveBeenCalledTimes(2))
  })

  it('says the plan comes from the saved snapshot below Full access', async () => {
    await open(copy(), { snapshotOnly: true })
    expect(screen.getByText(/planned from the saved snapshot/)).toBeInTheDocument()
  })
})

describe('wishlist (F17)', () => {
  /** The fixture with G4 added below the target, as the backend sends it once the plan is computed. */
  function wishlist(): PlannerView {
    const view = copy()
    view.goals = [...view.goals, { id: 4, goal: { kind: 'max_value' }, target_name: null }]
    const [target, nextOfType, completion] = view.wishlist.goals
    view.wishlist = { ...view.wishlist, available: true, active: true, goals: [target, nextOfType, { kind: 'max_value' }, completion] }
    const [first, second, third] = view.wishlist.relics
    view.wishlist.relics = [
      { ...first, scores: [first.scores[0], 0, 0, 0] },
      // Neo N2 serves G4: 6.85p per run at Intact in plat, 22 ducats.
      { ...second, serves: 2, scores: [0, 0, 6.85, 0] },
      { ...third, serves: 3, scores: [0, 0, 0, third.scores[2]] },
    ]
    return view
  }

  it('keeps F5\'s single-goal ranking while the wishlist is not on', async () => {
    await open()
    expect(within(band('crack')).getByText('Axi C5')).toBeInTheDocument()
  })

  // Seen in the running app: the line said "Planning for Gauss" while the badge sat on Game completion.
  it('puts the Planning for badge on the goal the line names', async () => {
    await open(wishlist())
    await userEvent.click(screen.getByRole('button', { name: 'Edit goals' }))
    const badged = within(screen.getByRole('list', { name: 'Goals' })).getAllByRole('listitem').filter(item => within(item).queryByText('Planning for'))
    expect(badged).toHaveLength(1)
    expect(badged[0]).toHaveTextContent('Akbolto Prime')
  })

  it('answers Crack next and the Relics view from the same wishlist ranking', async () => {
    await open(wishlist())
    expect(within(band('crack')).getByText('Meso G5')).toBeInTheDocument()
    expect(within(band('crack')).getByText('75% for Akbolto Prime')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: /Relics/ }))
    const table = screen.getByRole('table', { name: 'Relics for your goals' })
    expect(bodyRows(table).map(entry => within(entry).getByRole('rowheader').textContent)).toEqual(['Meso G5', 'Neo N2', 'Axi C5'])
    expect(within(row(table, 'Neo N2')!).getByText('Most value per run')).toBeInTheDocument()
    expect(within(row(table, 'Axi C5')!).getByText('Game completion')).toBeInTheDocument()
    expect(document.querySelector('.plan-view .plan-lead')).toHaveTextContent('Crack Meso G5 at Intact next: 75% for Akbolto Prime.')
    // The F5 table is not shown beside it: one ranking on screen.
    expect(screen.queryByRole('table', { name: 'Relics to crack' })).not.toBeInTheDocument()
  })

  it('says the order it plans in: G1 last, whatever the stored order', async () => {
    await open(wishlist())
    expect(screen.getByText(/Planning for/)).toHaveTextContent('Planning for Akbolto Prime, then Next new primary, Most value per run, Game completion')
  })

  it('changes the currency G4 counts in, and shows the run in it', async () => {
    const ducats = wishlist()
    ducats.settings = { ...ducats.settings, economy: 'ducats' }
    api.setPlannerEconomy.mockResolvedValue(ducats)
    await open(wishlist())
    await userEvent.click(screen.getByRole('button', { name: /Relics/ }))
    const table = screen.getByRole('table', { name: 'Relics for your goals' })
    expect(within(row(table, 'Neo N2')!).getByText('6.8p')).toBeInTheDocument()
    await userEvent.click(within(screen.getByRole('group', { name: 'Value in' })).getByRole('button', { name: 'Ducats' }))
    expect(api.setPlannerEconomy).toHaveBeenCalledWith('ducats')
    expect(await within(row(screen.getByRole('table', { name: 'Relics for your goals' }), 'Neo N2')!).findByText('22 ducats')).toBeInTheDocument()
    expect(within(screen.getByRole('group', { name: 'Value in' })).getByRole('button', { name: 'Ducats' })).toHaveAttribute('aria-pressed', 'true')
  })

  it('adds G4 from the goal picker, once', async () => {
    const added = copy()
    added.goals = [...added.goals, { id: 4, goal: { kind: 'max_value' }, target_name: null }]
    api.addPlannerGoal.mockResolvedValue(added)
    await open()
    await userEvent.click(screen.getByRole('button', { name: 'Edit goals' }))
    await userEvent.click(within(screen.getByRole('group', { name: 'Goal kind' })).getByRole('button', { name: 'Most value' }))
    await userEvent.click(screen.getByRole('button', { name: 'Add goal' }))
    expect(api.addPlannerGoal).toHaveBeenCalledWith({ kind: 'max_value' })
    expect(await screen.findByRole('button', { name: 'Already listed' })).toBeDisabled()
    expect(screen.getByRole('list', { name: 'Goals' })).toHaveTextContent('Most value per run')
  })
})
