// F11's mastery report as `get_mastery_report` serializes it (crates/progression), and the
// readings the Mastery tab makes of it. An unknown stays unknown: struck as a dash, or as a
// bound ("≤") when the evidence caps it, never as zero.

export type Source =
  | 'warframes' | 'primary' | 'secondary' | 'melee' | 'companions' | 'archwing' | 'zaw' | 'kitgun'
  | 'amp' | 'k_drive' | 'moa' | 'hound' | 'star_chart' | 'steel_path' | 'railjack_intrinsics'
  | 'drifter_intrinsics'
export type GearState = 'leveling' | 'missing' | 'unmastered' | 'unknown' | 'mastered'
export type Element = 'heat' | 'cold' | 'electricity' | 'toxin' | 'magnetic' | 'radiation' | 'impact'

export type RankProgress = {
  rank: number | null
  earned: number | null
  earned_at_least: number
  next_rank_at: number | null
  to_next: number | null
  missing: string[]
  unpriced: string[]
}
export type SourceProgress = {
  source: Source
  done: number
  unknown: number
  total: number
  xp_total: number
  xp_left: number | null
  xp_left_at_most: number
}
export type GearLine = {
  path: string
  name: string
  aliases: string[]
  source: Source
  xp: number
  max_rank: number
  state: GearState
  rank: number | null
  xp_earned: number | null
  xp_proven: number
}
export type NodeLine = {
  tag: string
  name: string
  system: string
  xp: number
  junction: boolean
  done: boolean | null
  steel_path: boolean | null
}
export type IntrinsicLine = { key: string; school: 'railjack' | 'drifter'; name: string; rank: number | null; max_rank: number }
export type FrameRef = { path: string; name: string }
export type HelminthReport = { subsumed: FrameRef[]; feed_next: FrameRef[]; keep: FrameRef[]; subsumable: number }
export type Evolution = { state: 'unknown' } | { state: 'none' } | { state: 'evolved'; rank: number | null }
export type IncarnonLine = {
  path: string
  name: string
  base: string
  weapon: string
  genesis_held: number
  installed: boolean | null
  evolution: Evolution
}
export type NemesisLine = {
  path: string
  name: string
  family: 'kuva' | 'tenet' | 'coda'
  state: GearState
  element: Element | null
  bonus_pct: number | null
}
export type ProgenitorLine = { element: Element; frames: Array<{ path: string; name: string; held: boolean }> }
export type ArchonShardLine = { path: string; name: string; tauforged: boolean; held: number; installed: number | null }
export type QuestLine = { path: string; name: string; done: boolean | null }

export type Progression = {
  rank: RankProgress
  sources: SourceProgress[]
  gear: GearLine[]
  star_chart: NodeLine[]
  intrinsics: IntrinsicLine[]
  intrinsic_points: { railjack: number; drifter: number } | null
  helminth: HelminthReport | null
  helminth_resources: { path: string; name: string; amount: number }[] | null
  incarnon: IncarnonLine[]
  nemesis_weapons: NemesisLine[]
  progenitors: ProgenitorLine[]
  archon_shards: ArchonShardLine[]
  archon_shards_unknown_colour: number | null
  quests: QuestLine[]
}

export type MasteryReport =
  | { state: 'needs_full' }
  | { state: 'no_planner_file' }
  | { state: 'planner_unreadable' }
  | { state: 'no_sync' }
  | { state: 'no_graph' }
  | { state: 'ready'; observed_at: number; report: Progression }

export const DASH = '—'

const SOURCE_LABELS: Record<Source, string> = {
  warframes: 'Warframes',
  primary: 'Primary',
  secondary: 'Secondary',
  melee: 'Melee',
  companions: 'Companions',
  archwing: 'Archwing',
  zaw: 'Zaws',
  kitgun: 'Kitguns',
  amp: 'Amps',
  k_drive: 'K-Drives',
  moa: 'MOAs',
  hound: 'Hounds',
  star_chart: 'Star Chart',
  steel_path: 'Steel Path',
  railjack_intrinsics: 'Railjack intrinsics',
  drifter_intrinsics: 'Drifter intrinsics',
}

export const sourceLabel = (source: Source) => SOURCE_LABELS[source]

export const xp = (value: number) => value.toLocaleString('en-US')

/** XP a source still pays: exact when every entry is known, else the cap the evidence proves. */
export function xpLeft(source: SourceProgress): string {
  if (source.xp_left !== null) return xp(source.xp_left)
  return `≤ ${xp(source.xp_left_at_most)}`
}

/** The headline reading of Mastery Rank progress. */
export function rankReading(rank: RankProgress): { rank: string; next: string; earned: string } {
  const label = rank.rank === null ? DASH : `MR ${rank.rank}`
  const earned = rank.earned !== null ? xp(rank.earned) : `≥ ${xp(rank.earned_at_least)}`
  if (rank.rank === null || rank.next_rank_at === null) return { rank: label, next: DASH, earned }
  const nextRank = rank.rank + 1
  // XP past the threshold doesn't raise the rank by itself: the player takes the rank test.
  if ((rank.earned ?? rank.earned_at_least) >= rank.next_rank_at) return { rank: label, next: `MR ${nextRank} test unlocked`, earned }
  if (rank.to_next !== null) return { rank: label, next: `${xp(rank.to_next)} XP to MR ${nextRank}`, earned }
  // Earned is at least the proven total, so what's left to the next rank is at most this.
  const atMost = Math.max(0, rank.next_rank_at - rank.earned_at_least)
  return { rank: label, next: `≤ ${xp(atMost)} XP to MR ${nextRank}`, earned }
}

/** XP an item still pays: its full value less what the evidence proves it has paid already. */
export function gearXpLeft(line: GearLine): string {
  if (line.xp_earned !== null) return xp(Math.max(0, line.xp - line.xp_earned))
  return `≤ ${xp(Math.max(0, line.xp - line.xp_proven))}`
}

const STATE_LABELS: Record<GearState, string> = {
  leveling: 'Held, level it',
  missing: 'Not held',
  unmastered: 'Not mastered',
  unknown: DASH,
  mastered: 'Mastered',
}

export const stateLabel = (state: GearState) => STATE_LABELS[state]

export const ELEMENT_LABELS: Record<Element, string> = {
  heat: 'Heat',
  cold: 'Cold',
  electricity: 'Electricity',
  toxin: 'Toxin',
  magnetic: 'Magnetic',
  radiation: 'Radiation',
  impact: 'Impact',
}

export function evolutionReading(evolution: Evolution): string {
  if (evolution.state === 'unknown') return DASH
  if (evolution.state === 'none') return 'Not started'
  return evolution.rank === null ? 'Started' : `Evolution ${evolution.rank}`
}

/** A node still pays when its normal or Steel Path win is known not to be done. Unknown nodes
 * aren't listed as open: the tab says the star chart is unknown instead. */
export const nodeOpen = (node: NodeLine) => node.done === false || node.steel_path === false

export const laneReading = (done: boolean | null) => done === null ? DASH : done ? 'Done' : 'Open'
