import type { FoundryView } from './foundry'
import { invoke } from '@tauri-apps/api/core'
import type { BackendHealth } from './backend'
import type { ModsView } from './mods'

// The Planner tab's view model (F7). The backend assembles it from F3 (goals, settings), F4 (sets),
// F5 (relics, refining) and F6 (routes); the tab only lays it out. `crates/planner-view` holds
// the same shape in Rust, and `planner.fixture.json` is the payload both sides are tested against.
// Items are keyed by internal game path; names are display only.

export type GearType = 'warframe' | 'primary' | 'secondary' | 'melee' | 'archgun' | 'archmelee' | 'archwing' | 'pet' | 'sentinel' | 'misc'

/** G1 game completion, G2 one target item, G3 the next new item of a type, G4 the most value per
 * run in the economy setting's currency. F3's own shape. */
export type Goal =
  | { kind: 'completion' }
  | { kind: 'target'; item: string }
  | { kind: 'next_of_type'; gear: GearType }
  | { kind: 'max_value' }

/** One goal list entry; the list is in priority order and the first entry is the one planned for.
 * `target_name` is the target item's display name, filled by the backend. */
export interface GoalEntry { id: number; goal: Goal; target_name: string | null; hidden?: true }

export type Sources = 'relics_only' | 'everything'
export type Scoring = 'chance' | 'weighted'
export type Economy = 'both' | 'platinum' | 'ducats'
export interface PlannerSettings { sources: Sources; scoring: Scoring; economy: Economy }

export type SourceId = 'inventory' | 'planner' | 'catalog' | 'public_export' | 'drop_tables' | 'prices' | 'market' | 'worldstate' | 'wiki'
/** When each source was last read. `last_success` is Unix seconds as a string, like every health row. */
export interface SourceFreshness extends BackendHealth { source: SourceId }

/** F4's item states, in the order an item moves through them. */
export type ItemState = 'not_started' | 'some_parts' | 'all_parts' | 'building' | 'built' | 'mastered'
/** F1's vault status for a Prime item; `null` for anything relics never drop. */
export type RelicStatus = 'in_relics' | 'vaulted' | 'not_in_relics'

/** A top-level component still missing, as sets.py lists it. An ingredient weapon stays one
 * entry (2× Bronco Prime for Akbronco Prime) with `masterable` set. */
export interface PartNeed { path: string; name: string; held: number; needed: number; masterable: boolean }
export interface ResourceNeed { path: string; name: string; held: number; needed: number }

/** One item with recipe parts. `parts_held` is the sum of min(held, needed) over its top-level
 * components, counting built copies, blueprints and Foundry builds. */
export interface SetProgress {
  path: string
  name: string
  gear: GearType
  prime: boolean
  /** The catalog's vaulted flag: sets.py's Vaulted column. */
  vaulted: boolean
  relic_status: RelicStatus | null
  mastery_rank: number | null
  state: ItemState
  parts_held: number
  parts_needed: number
  missing_parts: PartNeed[]
  missing_resources: ResourceNeed[]
  /** Credits for the main recipe and every unbuilt component recipe. */
  credits_needed: number
  /** Credits short of that, `null` while the wallet is unknown. */
  credits_short: number | null
  /** Parts counted as held only because they are building in the Foundry: the set waits for them. */
  awaiting: Array<{ path: string; name: string }>
}
/** F4's list, sets.py's universe and order: held over needed parts descending, then fewest
 * missing, then name. `built` is sets.py's "owned". */
export interface SetsView { available: boolean; sets: SetProgress[] }

export type Refinement = 'intact' | 'exceptional' | 'flawless' | 'radiant'
export type Rarity = 'common' | 'uncommon' | 'rare'
/** Four numbers, one per refinement in `Refinement` order. Chances are 0–1. */
export type PerRefinement = [number, number, number, number]

/** `last_part`: this reward is the last part some item is missing. `vaulted_only`: only vaulted
 * relics drop it, the (V) mark. */
export interface RelicReward { path: string | null; name: string; rarity: Rarity; chances: PerRefinement; needed: boolean; last_part: boolean; vaulted_only: boolean }
/** An owned relic that drops a needed part, ranked for the first goal. `chance` is the summed
 * chance of a needed part; `use` is the held refinement that scores best. */
export interface RankedRelic {
  path: string
  name: string
  vaulted: boolean
  held: PerRefinement
  /** The best refinement held. */
  use: Refinement
  /** The best copy held after the trace plan (a held Radiant beats a planned Flawless); the list is sorted by the score there. */
  run_refinement: Refinement
  chance: PerRefinement
  score: number
  /** Drops the last part some item is missing. */
  last_part: boolean
  /** Chance that one of four Radiant copies in a radshare drops a needed part. */
  radshare: number
  rewards: RelicReward[]
}
/** An unvaulted relic you don't hold that drops a part you need, with its best farming spot. */
export interface FarmRelic { path: string; name: string; chance: number; score: number; held: number; where: string | null }
export interface RelicsView { available: boolean; relics: RankedRelic[]; farm: FarmRelic[] }

export type RefineVerdict = 'refine' | 'later' | 'no'
/** F5's trace plan. `refine` rows come first, in the greedy order they fit the traces held;
 * `later` is worth it but over budget; `no` gains too little. */
/** One row per held stack: a relic held at Intact and Radiant has two rows, keyed by path and `from`.
 * Chances are of a needed part (what traces are spent on); scores follow the scoring setting. */
export interface RefineAdvice {
  relic_path: string
  relic_name: string
  verdict: RefineVerdict
  from: Refinement
  to: Refinement | null
  /** Copies refined now; for `later`, `traces` is the cost of one copy. */
  copies: number
  traces: number
  chance_before: number
  chance_after: number
  score_before: number
  score_after: number
}
export interface RefiningView { available: boolean; traces_held: number | null; traces_planned: number; relics: RefineAdvice[] }

/** F6's routes. `runs` is the expected number of runs (or cracks) for the copies still needed. */
// Every cost is per unit; `units` (or `runs`) says how many the missing count takes.
export type Route =
  | { kind: 'relic'; relic_path: string; relic_name: string; refinement: Refinement; chance: number; runs: number; held: number | null; vaulted: boolean }
  | { kind: 'farm'; source: 'mission' | 'bounty' | 'activity' | 'enemy' | 'other'; place: string; activity: string | null; stage: string | null; rotation: string | null; chance: number; quantity: number; runs: number }
  | { kind: 'buy'; total_live: number | null; unit_daily: number | null; total_daily: number | null }
  | { kind: 'vendor'; vendor: string; currency: string; currency_name: string; cost: number; credits: number | null; units: number; held: number | null; until: number | null; relic: { relic_path: string; relic_name: string; chance: number } | null }
  | { kind: 'standing'; syndicate: string; vendor: string | null; rank: string | null; standing: number | null; held_standing: number | null; rank_held: number | null }
  | { kind: 'market'; credits: number | null; platinum: number | null; units: number }
  | { kind: 'research'; lab: string | null; hours: number | null }
  | { kind: 'event'; event: 'quest' | 'invasion' | 'circuit' | 'nightwave' | 'kuva_lich' | 'sister_of_parvos' | 'technocyte_coda'; name: string | null; cost: number | null }
  | { kind: 'location'; places: string }
  // One per recipe, with what that recipe takes. `ready`: its blueprints, ingredients and credits
  // for every build are known to be held.
  | { kind: 'craft'; blueprint_held: boolean; ready: boolean; build: BuildCost }
  | { kind: 'text'; text: string; credit: 'wiki'; url: string }

/** What building an item costs once its parts are in hand, counted once per item, not per route.
 * `credits` covers every missing copy and `build_secs` one build; null when the recipe doesn't say. */
export interface ResourceUse { path: string; name: string; held: number | null; needed: number }
export interface BuildCost { builds: number; blueprint: ResourceUse | null; credits: number | null; build_secs: number | null; resources: ResourceUse[] }

/** Every route to one missing item, cheapest first, and F6's one-line summary of them. */
export interface ItemRoutes {
  path: string
  name: string
  /** Copies still needed. */
  count: number
  /** The items this part completes; one part can serve several (Bronco Prime Barrel). */
  for_items: Array<{ path: string; name: string }>
  vaulted: boolean
  summary: string
  routes: Route[]
  build: BuildCost | null
}
/** `hidden_by_sources` counts items left out because the sources toggle is on relics only. */
export interface RoutesView { available: boolean; items: ItemRoutes[]; no_source: Array<{ path: string; name: string }>; hidden_by_sources: number }

/** Why the engine sections are empty; `null` once the plan is computed. */
export type PlanUnavailable = 'no_planner_file' | 'no_sync' | 'no_graph' | 'planner_unreadable'
/** A held relic ranked for the whole goal list (F17). `serves` indexes `WishlistView.goals`, the
 * first goal it advances; `scores` has one entry per goal. `plat`, `ducats` and `value` are the
 * expected take per run; `value` is in plat, or in ducats when the economy is ducats. */
export interface WishRelic {
  path: string
  name: string
  vaulted: boolean
  held: PerRefinement
  use: Refinement
  serves: number
  scores: number[]
  plat: PerRefinement
  ducats: PerRefinement
  value: PerRefinement
}
/** F17's ranking. `goals` is the list as planned: the stored order with G1 moved last, finished
 * targets left out. `active` means the list is more than G1 alone, so the tab shows this ranking
 * instead of `relics`. `finished` targets leave the stored list at the next sync. */
export interface WishlistView { available: boolean; active: boolean; finished: number[]; fallback: boolean; goals: Goal[]; relics: WishRelic[] }

export interface PlannerView {
  plan_unavailable: PlanUnavailable | null
  /** F3's planner file is open; false disables every goal and setting control. */
  goals_available: boolean
  goals: GoalEntry[]
  settings: PlannerSettings
  freshness: SourceFreshness[]
  sets: SetsView
  relics: RelicsView
  refining: RefiningView
  routes: RoutesView
  /** F10, from the same plan inputs; `available: false` until they exist. */
  foundry: FoundryView
  /** F12, from `crates/mods-planner`; its types are in `mods.ts`. */
  mods: ModsView
  wishlist: WishlistView
}

export const getPlannerView = () => invoke<PlannerView>('get_planner_view')
export const addPlannerGoal = (goal: Goal) => invoke<PlannerView>('add_planner_goal', { goal })
export const removePlannerGoal = (id: number) => invoke<PlannerView>('remove_planner_goal', { id })
export const movePlannerGoal = (id: number, index: number) => invoke<PlannerView>('move_planner_goal', { id, index })
export const setPlannerSources = (sources: Sources) => invoke<PlannerView>('set_planner_sources', { sources })
export const setPlannerScoring = (scoring: Scoring) => invoke<PlannerView>('set_planner_scoring', { scoring })
export const setPlannerEconomy = (economy: Economy) => invoke<PlannerView>('set_planner_economy', { economy })

/** What one press of "Refresh live prices" did: listings asked, and listings still due. */
export type LivePriceRefresh = { asked: number; remaining: number; rate_limited: boolean }
/** Asks warframe.market for the live sell orders of the plan's missing items. Never on a timer. */
export const refreshLivePrices = () => invoke<LivePriceRefresh>('refresh_live_prices')

export const refreshWikiSources = (scope: 'routes' | 'mods') =>
  invoke<{ fetched: number; remaining: number; stopped: boolean }>('refresh_wiki_sources', { scope })

/** The line beside the button: progress while a press is `running`, the outcome after it. */
export function livePriceNote({ asked, remaining, rate_limited }: LivePriceRefresh, running = false): string {
  if (running && remaining > 0 && !rate_limited) return `Asking warframe.market: ${asked} done, ${remaining} to go…`
  const items = `${asked} item${asked === 1 ? '' : 's'}`
  if (rate_limited) return `warframe.market asked for a pause${asked > 0 ? ` after ${items}` : ''}; ${remaining} more to ask: try again in a minute.`
  const did = asked > 0 ? `Asked warframe.market about ${items}` : ''
  if (remaining > 0) return `${did}; ${remaining} more to ask: press again.`
  return asked > 0 ? `${did}. Live prices are up to date.` : 'Live prices are up to date.'
}

// ---- F16: duo planner ------------------------------------------------------------------------
// Two players swap the parts they need as item paths only, and each ranks their own relics by
// both lists. The partner's paths stay in the planner file; the page sees only their count.

/** A reward someone needs: a card to take. Each player gets their own copy of the card they pick. */
/** `mine`/`partner`: who needs the part. `pick_mine`/`pick_partner`: the one card of the relic
 * each player takes when several needed ones show. */
export interface DuoReward { path: string; name: string; mine: boolean; partner: boolean; pick_mine: boolean; pick_partner: boolean }
/** One of my held relics. `refinement` indexes `REFINEMENTS`; `mine` and `partner` are each
 * player's chance (0–1) of a needed part at it, and `score` is the combined value it is ranked by. */
export interface DuoRelic {
  path: string
  name: string
  held: PerRefinement
  refinement: number
  score: number
  mine: number
  partner: number
  rewards: DuoReward[]
}
/** `partner` is null until a file is imported; `relics` is empty without one. */
export interface DuoView { partner: { parts: number; imported_at: number } | null; relics: DuoRelic[] }

export const getDuoView = () => invoke<DuoView>('get_duo_view')
export const exportDuoNeeds = () => invoke<string>('export_duo_needs')
export const importDuoNeeds = (text: string) => invoke<DuoView>('import_duo_needs', { text })
export const clearDuoPartner = () => invoke<DuoView>('clear_duo_partner')

/** Who a card is for, as the duo table reads it. */
export function cardFor(reward: DuoReward): string {
  const who = (mine: boolean, partner: boolean) => mine && partner ? 'both' : mine ? 'you' : partner ? 'partner' : null
  const takes = who(reward.pick_mine, reward.pick_partner)
  const also = who(reward.mine && !reward.pick_mine, reward.partner && !reward.pick_partner)
  return [
    takes && { both: 'Both take', you: 'You take', partner: 'Partner takes' }[takes],
    also && `also for ${also}`,
  ].filter(Boolean).join(', ')
}

const gearNames: Record<GearType, { plural: string; singular: string }> = {
  warframe: { plural: 'Warframes', singular: 'Warframe' },
  primary: { plural: 'Primary', singular: 'primary' },
  secondary: { plural: 'Secondary', singular: 'secondary' },
  melee: { plural: 'Melee', singular: 'melee weapon' },
  archgun: { plural: 'Archguns', singular: 'archgun' },
  archmelee: { plural: 'Archmelee', singular: 'archmelee' },
  archwing: { plural: 'Archwings', singular: 'archwing' },
  pet: { plural: 'Pets', singular: 'pet' },
  sentinel: { plural: 'Sentinels', singular: 'sentinel' },
  misc: { plural: 'Misc', singular: 'misc item' },
}
export const GEAR_TYPES = Object.keys(gearNames) as GearType[]
export const gearLabel = (gear: GearType) => gearNames[gear].plural
/** One item's type, as a table cell reads it: "Warframe", "Melee weapon". */
export const gearTypeLabel = (gear: GearType) => gearNames[gear].singular[0].toUpperCase() + gearNames[gear].singular.slice(1)

export const REFINEMENTS: Refinement[] = ['intact', 'exceptional', 'flawless', 'radiant']
export const refinementLabel = (refinement: Refinement) => refinement[0].toUpperCase() + refinement.slice(1)

const count = (value: number) => value.toLocaleString('en-US')

/** A 0–1 chance as a whole percent. A real chance under 0.5% reads "<1%": "0%" would say it can't drop. */
export function percent(chance: number): string {
  if (chance > 0 && chance < 0.005) return '<1%'
  return `${Math.round(chance * 100)}%`
}

export function goalLabel(entry: GoalEntry): string {
  const { goal } = entry
  if (goal.kind === 'completion') return 'Game completion'
  if (goal.kind === 'target') return entry.target_name ?? goal.item
  if (goal.kind === 'max_value') return 'Most value per run'
  return `Next new ${gearNames[goal.gear].singular}`
}

/** The same goal: F3 refuses a second copy, so the picker says "Already listed" first. */
export function sameGoal(left: Goal, right: Goal): boolean {
  if (left.kind === 'target' && right.kind === 'target') return left.item === right.item
  if (left.kind === 'next_of_type' && right.kind === 'next_of_type') return left.gear === right.gear
  return left.kind === right.kind
}

/** The wishlist ranking is on screen: computed, and the list is more than G1 alone. */
export const wishlistActive = (plan: PlannerView) => plan.wishlist.available && plan.wishlist.active

/** The label of a planned goal, with the target's name from the stored entry. The planned list can
 * hold a G1 the stored one lacks (the fallback), so a goal without an entry is labelled alone. */
export function plannedGoalLabel(plan: PlannerView, goal: Goal): string {
  return goalLabel(plan.goals.find(entry => sameGoal(entry.goal, goal)) ?? { id: 0, goal, target_name: null })
}

export const ECONOMIES: Array<[Economy, string]> = [['both', 'Plat or ducats'], ['platinum', 'Plat'], ['ducats', 'Ducats']]

/** A run's expected take at the refinement it is cracked at, in the economy's currency. Both reads
 * as plat: a ducat part is counted at ducats ÷ 10, the rate where Baro beats the market. */
export function runValueLabel(relic: WishRelic, economy: Economy): string {
  const at = REFINEMENTS.indexOf(relic.use)
  if (economy === 'ducats') return `${Math.round(relic.ducats[at]).toLocaleString('en-US')} ducats`
  const plat = economy === 'platinum' ? relic.plat[at] : relic.value[at]
  return `${plat.toFixed(1)}p`
}

/** A part's name without the set name its row already shows: "Receiver" under Akbolto Prime. */
export function partLabel(partName: string, setName: string): string {
  return partName.startsWith(`${setName} `) ? partName.slice(setName.length + 1) : partName
}

export const partsFraction = (set: SetProgress) => `${set.parts_held}/${set.parts_needed}`

/** F4 sorts complete sets (1/1) first; "closest" is the first one still missing a part. */
export function closestSet(sets: SetProgress[]): SetProgress | null {
  return sets.find(entry => entry.state === 'some_parts') ?? null
}

/** The set list's groups, named by what the player does next: finish, build, level or start. */
export type SetGroup = 'next' | 'started' | 'ready' | 'blocked' | 'level' | 'not_started' | 'all'
/** `all` is every type but misc, as sets.py shows by default; misc is picked on its own. */
export interface SetFilter { group: SetGroup; gear: GearType | 'all'; prime: 'all' | 'prime' | 'non_prime' }
const groupStates: Record<SetGroup, ItemState[]> = {
  next: ['all_parts', 'some_parts'],
  started: ['some_parts'],
  ready: ['all_parts'],
  blocked: ['all_parts'],
  level: ['building', 'built'],
  not_started: ['not_started'],
  all: ['some_parts', 'all_parts', 'building', 'built', 'not_started'],
}
export function filterSets(sets: SetProgress[], filter: SetFilter): SetProgress[] {
  const states = groupStates[filter.group]
  const ready = (entry: SetProgress) => entry.state === 'all_parts' && !buildBlocked(entry)
  const rows = sets.filter(entry => states.includes(entry.state)
    && (filter.group === 'ready' ? ready(entry) : filter.group === 'blocked' ? buildBlocked(entry) : true)
    // What to do next is a build that can start now or a set to finish; a build short of
    // resources is neither, and has its own group.
    && (filter.group !== 'next' || entry.state === 'some_parts' || ready(entry))
    && (filter.gear === 'all' ? entry.gear !== 'misc' : entry.gear === filter.gear)
    && (filter.prime === 'all' || entry.prime === (filter.prime === 'prime')))
  // F4 orders by parts held and then by name, which buries a build that can start now among
  // the rest. It leads here; the sort is stable, so F4's order holds within each half.
  return filter.group === 'next' ? rows.sort((a, b) => Number(ready(b)) - Number(ready(a))) : rows
}

const eventNames: Record<Extract<Route, { kind: 'event' }>['event'], string> = {
  quest: 'Quest', invasion: 'Invasion', circuit: 'The Circuit', nightwave: 'Nightwave',
  kuva_lich: 'Kuva Lich', sister_of_parvos: 'Sister of Parvos', technocyte_coda: 'Technocyte Coda',
}

/** Changes whenever a cached source the plan reads changes state, not only when it succeeds again:
 * a failed price reload keeps its last success but turns degraded, and the strip must say so. */
export function sourcesRevision(sources: BackendHealth[]): string {
  return JSON.stringify(sources.map(health => [health.state, health.message, health.last_success]))
}

/** One route in a line. Wiki text is shown as it is, next to its credit, by the caller. */
export function routeLabel(route: Route): string {
  switch (route.kind) {
    case 'relic': {
      const refinement = route.refinement === 'intact' ? '' : ` ${refinementLabel(route.refinement)}`
      // Held is the stock at this refinement; null means the inventory isn't known, not none.
      const held = route.held ? ` ×${route.held}` : ''
      return `${route.relic_name}${refinement}${held} · ${percent(route.chance)} · ~${Math.round(route.runs)} cracks`
    }
    case 'farm': {
      const activity = route.activity ? ` (${route.activity})` : ''
      const stage = route.stage ? `, ${route.stage}` : ''
      const rotation = route.rotation ? `, rot. ${route.rotation}` : ''
      const where = `${route.place}${activity}${stage}${rotation} · ${percent(route.chance)}`
      // A chance per kill is no chance per mission, and an untyped location is neither.
      if (route.source === 'enemy') return `${where} per kill · ~${Math.round(route.runs)} kills`
      if (route.source === 'other') return where
      return `${where} · ~${Math.round(route.runs)} runs`
    }
    case 'buy':
      // Totals for the whole missing count; the daily figure is an estimate, so it carries "~".
      if (route.total_live === null) return route.total_daily === null ? 'Buy (no price yet)' : `Buy ~${Math.round(route.total_daily)}p`
      return `Buy ${route.total_live}p live${route.total_daily !== null ? ` · ~${Math.round(route.total_daily)}p daily` : ''}`
    case 'vendor': {
      const what = route.relic ? ` (${route.relic.relic_name}, ${percent(route.relic.chance)})` : ''
      const units = route.units > 1 ? `${Math.ceil(route.units)}× ` : ''
      const credits = route.credits ? ` + ${count(route.credits)} credits` : ''
      return `${route.vendor}${what} · ${units}${count(route.cost)} ${route.currency_name}${credits}${route.held !== null ? ` (${count(route.held)} held)` : ''}`
    }
    case 'standing':
      return `${route.syndicate}${route.vendor ? ` (${route.vendor})` : ''}${route.rank !== null ? ` · ${route.rank}` : ''}${route.standing !== null ? ` · ${count(route.standing)} standing` : ''}`
    // Two separate routes: credits buy the blueprint (then build it); platinum buys the finished item.
    case 'market': {
      const units = route.units > 1 ? `${route.units}× ` : ''
      if (route.platinum !== null) return `Market · ${units}${route.platinum}p, finished`
      return `Market blueprint${route.credits !== null ? ` · ${units}${count(route.credits)} credits` : ''}, then build`
    }
    case 'event': {
      const label = eventNames[route.event]
      return `${route.name ?? label}${route.name ? ` (${label})` : ''}${route.cost !== null ? ` · ${count(route.cost)} cred` : ''}`
    }
    case 'location':
      return route.places
    case 'craft':
      if (route.ready) return 'Ready to build'
      return route.blueprint_held ? 'Blueprint held: build it' : 'Craft it from its recipe'
    case 'research':
      return `Dojo research${route.lab ? ` (${route.lab})` : ''}${route.hours !== null ? ` · ${route.hours} h` : ''}`
    case 'text':
      return route.text
  }
}

/** All parts counted, but the build can't start: resources or known credits are short (over the
 * whole build, components included), or a part is still building in the Foundry. An unknown
 * wallet (`credits_short: null`) is not a shortfall. */
export function buildBlocked(set: SetProgress): boolean {
  return set.missing_resources.length > 0 || (set.credits_short ?? 0) > 0 || set.awaiting.length > 0
}

/** Goal targets, one per item path. Items sharing a display name (Grimoire) get the last path
 * segment added, so each stays selectable. Mastered items are left out. */
export function targetChoices(sets: SetProgress[]): Array<{ path: string; label: string }> {
  const open = sets.filter(entry => entry.state !== 'mastered')
  const counts = new Map<string, number>()
  for (const entry of open) counts.set(entry.name, (counts.get(entry.name) ?? 0) + 1)
  return open
    .map(entry => ({ path: entry.path, label: (counts.get(entry.name) ?? 0) > 1 ? `${entry.name} (${entry.path.split('/').pop()})` : entry.name }))
    .sort((left, right) => left.label.localeCompare(right.label))
}

/** What the refine rows of a trace plan prescribe: copies refined, and how many distinct relics. */
export function refineTotals(advice: RefineAdvice[]): { copies: number; relics: number } {
  const refine = advice.filter(entry => entry.verdict === 'refine')
  return { copies: refine.reduce((sum, entry) => sum + entry.copies, 0), relics: new Set(refine.map(entry => entry.relic_path)).size }
}

/** A build time in its two largest units: "3 d 2 h", "12 h", "1 min". */
export function durationLabel(seconds: number): string {
  const days = Math.floor(seconds / 86400)
  const hours = Math.floor((seconds % 86400) / 3600)
  const minutes = Math.floor((seconds % 3600) / 60)
  if (days) return hours ? `${days} d ${hours} h` : `${days} d`
  if (hours) return minutes ? `${hours} h ${minutes} min` : `${hours} h`
  return `${Math.max(minutes, 1)} min`
}
