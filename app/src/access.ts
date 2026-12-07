import type { AccessMode } from './backend'

export interface AccessModeDefinition {
  id: AccessMode
  name: string
  boundary: string
  added: readonly string[]
}

export const ALWAYS_OFF = [
  'Memory writes or injection',
  'Game-file writes',
  'Automated input',
  'Traffic redirection',
  'TennoScope telemetry',
] as const

export const ACCESS_MODES: readonly AccessModeDefinition[] = [
  {
    id: 'companion',
    name: 'Companion',
    boundary: 'No Warframe reads, tools stay available',
    added: ['Nothing read from Warframe, saved data, prices, and trading stay available'],
  },
  {
    id: 'overlay',
    name: 'Overlay',
    boundary: 'Adds EE.log + visible reward pixels',
    added: ['Warframe process presence', 'EE.log', 'Visible-pixel OCR', 'Click-through overlay'],
  },
  {
    id: 'full',
    name: 'Full',
    boundary: 'Adds read-only memory + inventory',
    added: ['Read-only process memory', 'Inventory acquisition'],
  },
] as const

export function accessMode(id: AccessMode): AccessModeDefinition {
  return ACCESS_MODES.find(mode => mode.id === id)!
}

export function accessLevel(id: AccessMode): number {
  return ACCESS_MODES.findIndex(mode => mode.id === id)
}

export function accessGrantedBetween(from: AccessMode, to: AccessMode): readonly string[] {
  const fromLevel = accessLevel(from)
  return ACCESS_MODES.slice(fromLevel + 1, accessLevel(to) + 1).flatMap(mode => mode.added)
}

export interface NetworkHost {
  host: string
  purpose: string
  feature: string
}

/**
 * Every host TennoScope contacts, in one list: the access screen renders it and the README
 * mirrors it. A feature that adds a host adds its row here.
 */
export const NETWORK_HOSTS: readonly NetworkHost[] = [
  { host: 'mobile.warframe.com', purpose: 'Your inventory, with the account ID and nonce read from the game (Full only)', feature: 'Inventory sync' },
  { host: 'api.warframestat.us', purpose: 'WFCD item catalog', feature: 'Collection' },
  { host: 'api.warframestat.us', purpose: 'Live worldstate (fissures, Baro, Varzia, invasions, weekly rotations), every 5 min at most', feature: 'Now feed' },
  { host: 'raw.githubusercontent.com', purpose: 'WFCD relic table and item images', feature: 'Collection, reward overlay' },
  { host: 'relics.run', purpose: 'Daily warframe.market price summary', feature: 'Prices' },
  { host: 'api.warframe.market', purpose: 'Live orders, and your listings once you link an account; for Economy, order books, the riven tables and riven auctions (v1 /auctions/search, deprecated)', feature: 'warframe.market, Economy' },
  { host: 'github.com', purpose: 'Update checks', feature: 'Updates' },
  { host: 'content.warframe.com', purpose: "DE's public recipe export: credits and build times, at most daily", feature: 'Item graph' },
  { host: 'drops.warframestat.us', purpose: 'Official drop tables: bounty stages, standing prices, which relics are vaulted; at most daily', feature: 'Item graph' },
  { host: 'wiki.warframe.com', purpose: "On request, acquisition text where no structured source exists; cached on your device, credited under CC BY-NC-SA 3.0", feature: 'Planner routes, Mods' },
  { host: 'cdn.jsdelivr.net', purpose: 'Syndicate offerings, rank ladders and vendor stock from warframe-public-export-plus (MIT), one pinned version, at most weekly', feature: 'Resets' },
  { host: 'wiki.warframe.com', purpose: "The Circuit's reward rotations and Ergo Glast's reroll timer (CC BY-NC-SA 3.0), fetched on your machine and credited, never bundled; at most daily", feature: 'Resets' },
] as const
