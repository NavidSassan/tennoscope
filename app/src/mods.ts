// F12, mods and arcanes: the Planner tab's Mods view model. The backend computes it with the
// mods-planner crate (`crates/mods-planner`) from the planner's own snapshot (F3); these types
// mirror its JSON. Cards are keyed by internal game path; names are display only.

export type CardKind = 'mod' | 'arcane'
export type CardGroup = 'warframe' | 'primary' | 'secondary' | 'melee' | 'companion' | 'arcane' | 'other'
export interface FusionCost { endo: number; credits: number }

/** A card the account holds no copy of. `augment_for` names the held frames it augments;
 * `summary` is F6's route line, `null` until the source planner has run. */
export interface MissingCard {
  path: string
  name: string
  kind: CardKind
  group: CardGroup
  augment_for: string[]
  tradable: boolean
  platinum: number | null
  summary: string | null
  wiki_url?: string | null
}

/** An equipped mod below max rank. `cost` covers every installed copy, `null` when the rarity is unknown. */
export interface Upgrade { id: string; path: string; name: string; rank: number; max_rank: number; copies: number; cost: FusionCost | null }

/** `ready`: enough copies for max rank, not yet fused into one. */
export type ArcaneState = 'short' | 'ready' | 'spare' | 'maxed' | 'unknown'
/** Copies count a ranked arcane as the unranked copies it was fused from (rank r = (r+1)(r+2)/2). */
export interface ArcaneProgress {
  path: string
  name: string
  copies: number
  needed: number | null
  max_rank: number | null
  rank: number
  reachable_rank: number
  state: ArcaneState
}

export interface ModsView {
  available: boolean
  missing: MissingCard[]
  upgrades: Upgrade[]
  upgrade_total: FusionCost
  upgrades_unpriced: number
  upgrades_unknown: number
  /** Held mods below max rank whose installed count the read did not establish. */
  equipped_unknown: number
  endo: number | null
  credits: number | null
  /** Unix seconds of the stored sync every figure comes from. */
  observed_at: number | null
  arcanes: ArcaneProgress[]
}

export const groupLabel: Record<CardGroup, string> = {
  warframe: 'Warframe', primary: 'Primary', secondary: 'Secondary', melee: 'Melee', companion: 'Companion', arcane: 'Arcane', other: 'Other',
}

const count = (n: number, one: string, many = `${one}s`) => `${n.toLocaleString('en-US')} ${n === 1 ? one : many}`
const number = (n: number) => n.toLocaleString('en-US')

export const isAugment = (card: MissingCard) => card.augment_for.length > 0

/** The view's answer in one sentence: augments first, because the spec lists them first. */
export function modsLead(view: ModsView): string {
  const augments = view.missing.filter(isAugment)
  const parts: string[] = []
  if (augments.length) {
    const first = augments[0]
    parts.push(`${count(augments.length, 'augment')} for your Warframes ${augments.length === 1 ? 'is' : 'are'} missing, ${first.name} for ${first.augment_for.join(', ')} first${first.platinum === null ? '' : ` (${first.platinum}p)`}`)
  } else {
    parts.push(view.missing.length ? `${count(view.missing.length, 'card')} missing, no augment for your Warframes` : 'Every mod and arcane is held')
  }
  const ready = view.arcanes.filter(arcane => arcane.state === 'ready').length
  if (ready) parts.push(`${count(ready, 'arcane')} ready to fuse to max rank`)
  if (view.upgrades.length) parts.push(`${count(view.upgrades.length, 'equipped mod')} below max rank (${upgradeCost(view)})`)
  const short = view.arcanes.filter(arcane => arcane.state === 'short').length
  if (short) parts.push(`${count(short, 'arcane')} short of max rank`)
  return `${parts.join('; ')}.`
}

/** Why the rank-up list may be incomplete, or null when it is complete. Unknown is never read as done. */
export function upgradeGaps(view: ModsView): string | null {
  const gaps: string[] = []
  if (view.upgrades_unknown) gaps.push(`${count(view.upgrades_unknown, 'equipped mod')} with an unknown max rank`)
  if (view.equipped_unknown) gaps.push(`${count(view.equipped_unknown, 'mod')} whose equipped count is unknown`)
  return gaps.length ? gaps.join(' · ') : null
}

/** The Endo to finish the list, as a known subtotal when some costs are unknown: never "0 Endo"
 * for a list whose every cost is unknown. */
export function upgradeCost(view: ModsView): string {
  const priced = view.upgrades.length - view.upgrades_unpriced
  if (priced === 0) return 'cost unknown'
  const endo = `${number(view.upgrade_total.endo)} Endo`
  return view.upgrades_unpriced ? `${endo} for ${priced} of them, the rest unknown` : endo
}

/** "6 Dec 2026": the sync the figures come from. Held values are that sync's, not live. */
export function syncLabel(observedAt: number | null): string {
  if (observedAt === null) return 'the last sync'
  return `the sync of ${new Date(observedAt * 1000).toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' })}`
}

export const fusionLabel = (cost: FusionCost | null) => cost ? `${number(cost.endo)} Endo · ${number(cost.credits)} credits` : 'cost unknown'

/** "1,800 of 12,000 Endo held" or "short 600 Endo"; an unknown wallet says so instead of 0. */
export function walletLabel(needed: number, held: number | null, unit: string): string {
  if (held === null) return `${number(needed)} ${unit}, held unknown`
  return held >= needed ? `${number(needed)} of ${number(held)} ${unit} held` : `${number(needed)} ${unit}, short ${number(needed - held)}`
}

const stateLabel: Record<ArcaneState, string> = { short: 'Short', ready: 'Ready to fuse', spare: 'Spare', maxed: 'Maxed', unknown: 'Max rank unknown' }

/** "11/21 copies · rank 3 now" for an arcane short of max, "1 spare copy" past it. */
export function arcaneLabel(arcane: ArcaneProgress): string {
  if (arcane.needed === null) return `${count(arcane.copies, 'copy', 'copies')} · ${stateLabel.unknown.toLowerCase()}`
  if (arcane.state === 'ready') return `${arcane.copies}/${arcane.needed} copies · fuse to rank ${arcane.max_rank} now${arcane.copies > arcane.needed ? `, ${count(arcane.copies - arcane.needed, 'spare copy', 'spare copies')} after` : ''}`
  if (arcane.state === 'spare') return `${arcane.copies}/${arcane.needed} copies · ${count(arcane.copies - arcane.needed, 'spare copy', 'spare copies')}`
  if (arcane.state === 'maxed') return `${arcane.copies}/${arcane.needed} copies · maxed`
  return `${arcane.copies}/${arcane.needed} copies · rank ${arcane.reachable_rank} of ${arcane.max_rank} reachable now`
}

export const arcaneStateLabel = (state: ArcaneState) => stateLabel[state]

export type MissingFilter = 'augments' | 'all' | CardGroup

export function filterMissing(cards: MissingCard[], filter: MissingFilter): MissingCard[] {
  if (filter === 'all') return cards
  if (filter === 'augments') return cards.filter(isAugment)
  return cards.filter(card => card.group === filter)
}
