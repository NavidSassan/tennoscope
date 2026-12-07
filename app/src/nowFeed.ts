import { invoke } from '@tauri-apps/api/core'

/** Mirrors `now_feed::Kind`. */
export type NowKind =
  | 'baro' | 'invasion' | 'fissure' | 'varzia_relics' | 'circuit' | 'darvo' | 'varzia_items'
  | 'bounty' | 'sortie' | 'archon_hunt' | 'arbitration' | 'teshin' | 'nightwave'

export interface NowEntry {
  kind: NowKind
  /** About 40 characters, without the time left; empty for platinum purchases. */
  short: string
  text: string
  /** Unix seconds; null when the worldstate gives no end. */
  expiresAt: number | null
  score: number
  paths: string[]
}

/** Mirrors `app_core::PlanUnavailable`: why the feed has nothing to match against. */
export type PlanUnavailable = 'no_planner_file' | 'no_sync' | 'no_graph' | 'planner_unreadable'

export interface NowFeed {
  entries: NowEntry[]
  freshness: { fetchedAt: number | null; dataAt: number | null; offline: boolean }
  state: 'live' | 'lagging' | 'offline' | 'unavailable'
  /** Set when there is no plan, so no entries can be known to serve the goal. */
  unavailable: PlanUnavailable | null
}

/** Re-read after every `now-feed-updated` event; between them, count down with `timeLeft`. */
export const getNowFeed = () => invoke<NowFeed>('get_now_feed')
export const NOW_FEED_UPDATED = 'now-feed-updated'

/** `3d 4h`, `2h 5m`, `41m`, or `ending` under a minute: `now_feed::time_left`'s wording. */
export function timeLeft(expiresAt: number | null, now: Date): string {
  if (expiresAt === null) return ''
  const left = expiresAt - Math.floor(now.getTime() / 1000)
  if (left < 60) return 'ending'
  const days = Math.floor(left / 86_400)
  const hours = Math.floor((left % 86_400) / 3600)
  const minutes = Math.floor((left % 3600) / 60)
  if (days > 0) return `${days}d ${hours}h`
  if (hours > 0) return `${hours}h ${minutes}m`
  return `${minutes}m`
}

/** The entries still running at `now`, in the feed's order. */
export function liveEntries(feed: NowFeed, now: Date): NowEntry[] {
  const unix = Math.floor(now.getTime() / 1000)
  return feed.entries.filter(entry => entry.expiresAt === null || entry.expiresAt > unix)
}
