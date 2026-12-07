/** F10 Foundry manager: the shape of `crates/foundry`'s `FoundryView` (serde, snake_case), and the
 * one-line answer the Planner tab opens the Foundry view with. The line is composed here, not in
 * Rust, because builds finish between syncs and only the UI has a running clock. */

export type Named = { path: string; name: string }

export type BuildTimer = {
  recipe: string
  result: string | null
  name: string
  /** Unix milliseconds; null when the inventory's date was unreadable. */
  completes_at_ms: number | null
  /** As of the sync; use `readyBuilds` for the live answer. */
  ready: boolean
}

export type ResourceShort = { path: string; name: string; needed: number; held: number; short: number }

/** A part a set waits on in the Foundry. */
export type Awaited = { recipe: string; name: string; completes_at_ms: number | null }

export type NextBuild = {
  path: string
  name: string
  /** What to put in the Foundry now, named by what it builds: unbuilt components, else the set. */
  start: Named[]
  /** Parts still in the Foundry; claim or wait for these first. */
  awaiting: Awaited[]
  credits_needed: number
  /** null when the wallet is unknown. */
  credits_short: number | null
  short: ResourceShort[]
}

export type Shortfall = {
  path: string; name: string; needed: number; held: number; short: number
  for_items: Named[]
  farm: string | null
}

export type CreditShortfall = { needed: number; held: number | null; short: number | null; for_items: Named[] }

export type MissionRun = { place: string; label: string; count: number; resources: Named[] }
export type MissionPlan = { runs: MissionRun[]; covers: Named[]; unblocks: Named[] }

export type FoundryView = {
  available: boolean
  builds_known: boolean
  builds: BuildTimer[]
  ready: NextBuild[]
  /** False when the ready sets compete for the same stock or credits: pick one. */
  ready_together: boolean
  blocked: NextBuild[]
  /** All parts held once a part still in the Foundry is claimed. */
  waiting: NextBuild[]
  shortfall: Shortfall[]
  credits: CreditShortfall | null
  missions: MissionPlan | null
}

export function emptyFoundryView(): FoundryView {
  return { available: false, builds_known: false, builds: [], ready: [], ready_together: true, blocked: [], waiting: [], shortfall: [], credits: null, missions: null }
}

export const isDone = (b: BuildTimer, now: number) => b.completes_at_ms !== null && b.completes_at_ms <= now

/** Builds finished as of `now`, soonest first. */
export function readyBuilds(view: FoundryView, now: number): BuildTimer[] {
  return view.builds.filter(b => isDone(b, now)).sort((a, b) => (a.completes_at_ms ?? 0) - (b.completes_at_ms ?? 0))
}

export function timeLeft(completesAt: number, now: number): string {
  const minutes = Math.floor((completesAt - now) / 60_000)
  if (minutes < 1) return 'under a minute'
  const days = Math.floor(minutes / 1440)
  const hours = Math.floor(minutes / 60) % 24
  if (days > 0) return `${days}d ${hours}h`
  if (hours > 0) return `${hours}h ${minutes % 60}m`
  return `${minutes}m`
}

/** Has something to start and the resources and credits for it (matches Rust `startable`). */
export const startable = (b: NextBuild) => b.start.length > 0 && b.short.length === 0 && !b.credits_short

/** What to put in the Foundry now (matches Rust `start_names`): ready sets, then waiting sets'
 * sibling components. When they compete for stock, only the first set plus how many alternatives. */
export function startChoice(view: FoundryView): { names: string[]; alternatives: number } {
  const sets = [...view.ready, ...view.waiting.filter(startable)]
  const shown = view.ready_together || sets.length < 2 ? sets : sets.slice(0, 1)
  return { names: shown.flatMap(b => b.start.map(s => s.name)), alternatives: sets.length - shown.length }
}

/** "Gauss Prime is ready to claim; start Garuda next; 2 sets short on resources". */
export function foundryHeadline(view: FoundryView, now: number): string {
  if (!view.available) return 'Foundry plan not computed yet'
  const parts: string[] = []
  const claimable = readyBuilds(view, now)
  if (claimable.length === 1) parts.push(`${claimable[0].name} is ready to claim`)
  else if (claimable.length > 1) parts.push(`${claimable.length} builds are ready to claim`)
  // Claimable builds occupy nothing, so a Foundry holding only those is idle.
  const running = view.builds.filter(b => !isDone(b, now))
  const idle = view.builds_known && running.length === 0
  // Name what goes into the Foundry (the component), not the set it eventually makes.
  const { names: start, alternatives } = startChoice(view)
  if (start.length > 0) {
    const more = alternatives > 0 ? ` (or ${alternatives} more)` : start.length > 1 ? ` (+${start.length - 1} more)` : ''
    parts.push(idle ? `the Foundry is idle: start ${start[0]}${more}` : `start ${start[0]} next${more}`)
  }
  if (view.blocked.length === 1) parts.push(`${view.blocked[0].name} is short on resources`)
  else if (view.blocked.length > 1) parts.push(`${view.blocked.length} sets short on resources`)
  if (view.waiting.length === 1) parts.push(`${view.waiting[0].name} waits on ${view.waiting[0].awaiting.map(a => a.name).join(', ')}`)
  else if (view.waiting.length > 1) parts.push(`${view.waiting.length} sets wait on parts in the Foundry`)
  if (view.ready.length === 0 && view.blocked.length === 0 && view.waiting.length === 0) {
    const soonest = running
      .filter((b): b is BuildTimer & { completes_at_ms: number } => b.completes_at_ms !== null)
      .sort((a, b) => a.completes_at_ms - b.completes_at_ms)[0]
    if (soonest) parts.push(`${soonest.name} finishes in ${timeLeft(soonest.completes_at_ms, now)}`)
    else if (parts.length === 0) parts.push(idle ? 'the Foundry is idle and no set has all its parts yet' : 'no set has all its parts yet')
  }
  const line = parts.join('; ')
  return line.charAt(0).toUpperCase() + line.slice(1)
}
