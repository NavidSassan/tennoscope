import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { listen } from '@tauri-apps/api/event'
import { openUrl } from '@tauri-apps/plugin-opener'
import { DuoPanel } from './DuoPanel'
import { EmptyState } from './EmptyState'
import { FoundryPanel } from './FoundryPanel'
import { readyBuilds } from './foundry'
import { NowPanel } from './NowPanel'
import { NOW_FEED_UPDATED } from './nowFeed'
import { isAugment } from './mods'
import { ModsView } from './ModsView'
import { ResetsView } from './ResetsView'
import { stampReading } from './freshness'
import {
  addPlannerGoal,
  closestSet,
  durationLabel,
  refineTotals,
  targetChoices,
  filterSets,
  GEAR_TYPES,
  gearLabel,
  gearTypeLabel,
  getPlannerView,
  goalLabel,
  livePriceNote,
  movePlannerGoal,
  partLabel,
  partsFraction,
  percent,
  REFINEMENTS,
  refinementLabel,
  refreshLivePrices,
  refreshWikiSources,
  removePlannerGoal,
  routeLabel,
  ECONOMIES,
  plannedGoalLabel,
  runValueLabel,
  sameGoal,
  setPlannerEconomy,
  setPlannerScoring,
  setPlannerSources,
  wishlistActive,
  type GearType,
  type Goal,
  type GoalEntry,
  type ItemRoutes,
  type PlannerView,
  type RankedRelic,
  type RefineAdvice,
  type RefineVerdict,
  type SetFilter,
  type SetGroup,
  type PlanUnavailable,
  type SetProgress,
  type SourceFreshness,
  type SourceId,
  type WishRelic,
} from './planner'

type PlanView = 'sets' | 'relics' | 'refining' | 'routes' | 'foundry' | 'mods' | 'resets' | 'duo'

/** Rows a view shows before "Show all": what fits one screen at the shipped 760px height, so the
 * answer and its runners-up are read in one look, without scrolling. */
export const PLAN_ROWS = 8

const viewLabel: Record<PlanView, string> = { sets: 'Sets', relics: 'Relics', refining: 'Refining', routes: 'Routes', foundry: 'Foundry', mods: 'Mods', resets: 'Resets', duo: 'Duo' }

const sourceLabel: Record<SourceId, string> = {
  inventory: 'Inventory',
  planner: 'Planner file',
  catalog: 'Item catalog',
  public_export: 'Public Export',
  drop_tables: 'Drop tables',
  prices: 'Daily prices',
  market: 'warframe.market',
  worldstate: 'Worldstate',
  wiki: 'Warframe wiki',
}

const groupLabel: Record<SetGroup, string> = {
  next: 'Do next',
  started: 'Started',
  ready: 'Ready to build',
  blocked: 'Short or waiting',
  level: 'To level',
  not_started: 'Not started',
  all: 'All unmastered',
}

const verdictLabel: Record<RefineVerdict, string> = { refine: 'Refine', later: 'Later', no: 'No' }

/** The Planner tab: what to run, build, refine and buy for the first goal on the list. It reads
 * the saved inventory and cached data only, so it works in every access mode. */
/** `sourcesRevision` changes whenever a cached source the plan reads (catalog, daily prices) changes state or is
 * updated, so the plan is read again without touching the game. */
export function PlannerPage({ snapshotAt, sourcesRevision = '', snapshotOnly }: { snapshotAt: number | null; sourcesRevision?: string; snapshotOnly: boolean }) {
  const [plan, setPlan] = useState<PlannerView | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [liveNote, setLiveNote] = useState<string | null>(null)
  const [pricing, setPricing] = useState(false)
  const [lookingUpWiki, setLookingUpWiki] = useState(false)
  const [wikiNotes, setWikiNotes] = useState<Partial<Record<'routes' | 'mods', string>>>({})
  const pricingRef = useRef(false)
  const stopPricing = useRef(false)
  const [view, setView] = useState<PlanView>('sets')
  // The Foundry view's clock: builds turn ready between syncs without a refresh.
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    const tick = setInterval(() => setNow(Date.now()), 60_000)
    return () => clearInterval(tick)
  }, [])

  // Inputs that change without a sync or a health row (F1's item graph finishing its load).
  const [inputsRevision, setInputsRevision] = useState(0)
  useEffect(() => {
    let stop: (() => void) | undefined
    let active = true
    void listen('planner-inputs-changed', () => setInputsRevision(value => value + 1)).then(unlisten => {
      if (active) stop = unlisten
      else unlisten()
    })
    return () => { active = false; stop?.() }
  }, [])

  // The Data sources panel states the worldstate's freshness, which changes with every fetch.
  const [worldRevision, setWorldRevision] = useState(0)
  useEffect(() => {
    let stop: (() => void) | undefined
    let active = true
    void listen(NOW_FEED_UPDATED, () => setWorldRevision(value => value + 1)).then(unlisten => {
      if (active) stop = unlisten
      else unlisten()
    })
    return () => { active = false; stop?.() }
  }, [])

  // Read again when a new inventory sync lands: every section is computed from it.
  useEffect(() => {
    let active = true
    getPlannerView()
      .then(next => { if (active) { setPlan(next); setError(null) } })
      .catch(() => { if (active) setError('The plan could not be computed.') })
    return () => { active = false }
  }, [snapshotAt, sourcesRevision, inputsRevision, worldRevision])

  // What the Now feed and the duo ranking are computed against. They read their own commands,
  // so they are told when the goals, the settings or the plan's background inputs change.
  const planRevision = useMemo(() => plan ? JSON.stringify([plan.goals, plan.settings, inputsRevision]) : '', [plan, inputsRevision])

  const change = useCallback(async (operation: () => Promise<PlannerView>, failure: string) => {
    setBusy(true)
    try {
      setPlan(await operation())
      setError(null)
    } catch {
      setError(failure)
    } finally {
      setBusy(false)
    }
  }, [])

  // Leaving the page ends a refresh at its current batch instead of asking on unseen.
  useEffect(() => () => { stopPricing.current = true }, [])

  // The player's press, never a timer: batches of public reads until nothing is due, the plan
  // read again after each so the buy routes fill in as they are priced. It runs beside the
  // other controls rather than under `busy`, because a long list takes a couple of minutes.
  const livePrices = useCallback(async () => {
    if (pricingRef.current) { stopPricing.current = true; return }
    pricingRef.current = true
    stopPricing.current = false
    setPricing(true)
    setLiveNote('Asking warframe.market…')
    const total = { asked: 0, remaining: 0, rate_limited: false }
    try {
      for (;;) {
        const batch = await refreshLivePrices()
        total.asked += batch.asked
        total.remaining = batch.remaining
        total.rate_limited = batch.rate_limited
        setPlan(await getPlannerView())
        // A batch that asked nothing with listings still due would loop for ever: stop on it.
        const more = batch.remaining > 0 && batch.asked > 0 && !batch.rate_limited && !stopPricing.current
        setLiveNote(livePriceNote(total, more))
        if (!more) break
      }
    } catch {
      setLiveNote('warframe.market could not be reached. The prices shown are the last ones read.')
    } finally {
      pricingRef.current = false
      setPricing(false)
    }
  }, [])

  const lookupWiki = async (scope: 'routes' | 'mods') => {
    const setNote = (note: string) => setWikiNotes(notes => ({ ...notes, [scope]: note }))
    setLookingUpWiki(true)
    setNote('Checking Warframe Wiki…')
    try {
      const { fetched, remaining, stopped } = await refreshWikiSources(scope)
      setPlan(await getPlannerView())
      const read = fetched ? `Checked ${fetched} wiki ${fetched === 1 ? 'page' : 'pages'}.` : ''
      const next = stopped ? 'Wiki lookup stopped early. Last cached sources are kept.'
        : remaining > 0 ? `${remaining} still due. Press again to continue.`
          : !fetched ? 'No wiki pages due for this view.' : ''
      setNote([read, next].filter(Boolean).join(' '))
    } catch (reason) {
      setNote(String(reason))
    } finally {
      setLookingUpWiki(false)
    }
  }

  return <section className="page planner" aria-labelledby="planner-title">
    <div className="mark-head">
      <h1 id="planner-title" className="mark">Planner</h1>
      <p className="prose">{snapshotOnly
        ? 'What to do next for your goal, planned from the saved snapshot. Read only, held locally.'
        : 'What to do next for your goal: what to run, refine, build and buy. Read only, held locally.'}</p>
    </div>
    {error && <p className="error-banner" role="alert">{error}</p>}
    {!plan
      ? !error && <p className="register-line" aria-live="polite">Computing the plan…</p>
      : <>
        <GoalPanel plan={plan} busy={busy}
          onAdd={goal => change(() => addPlannerGoal(goal), 'Could not add that goal.')}
          onRemove={id => change(() => removePlannerGoal(id), 'Could not remove that goal.')}
          onMove={(id, index) => change(() => movePlannerGoal(id, index), 'Could not reorder the goals.')}/>
        <LeadBand plan={plan}/>
        <NowPanel snapshotAt={snapshotAt} sourcesRevision={sourcesRevision} planRevision={planRevision}/>
        <div className="shield-strip plan-views" role="group" aria-label="Planner views">
          {(['sets', 'relics', 'refining', 'routes', 'foundry', 'mods', 'resets', 'duo'] as const).map(item => <button
            type="button"
            key={item}
            className="shield"
            aria-pressed={view === item}
            onClick={() => setView(item)}
          ><span className="shield-face"><b aria-hidden="true">{viewCount(plan, item, now)}</b>{viewLabel[item]}</span></button>)}
        </div>
        {view === 'sets' && <SetsPanel plan={plan}/>}
        {view === 'relics' && <RelicsPanel plan={plan} busy={busy}
          onScoring={scoring => change(() => setPlannerScoring(scoring), 'Could not change the scoring.')}
          onEconomy={economy => change(() => setPlannerEconomy(economy), 'Could not change the currency.')}/>}
        {view === 'refining' && <RefiningPanel plan={plan}/>}
        {((view === 'routes' && plan.routes.available && plan.settings.sources === 'everything') ||
          (view === 'mods' && plan.mods.available && plan.mods.missing.length > 0)) && <div className="register-filters">
          <button type="button" className="stamp" disabled={lookingUpWiki} onClick={() => { void lookupWiki(view) }}><span>Look up missing sources on wiki</span></button>
          <span className="register-line" role="status">{wikiNotes[view]}</span>
        </div>}
        {view === 'mods' && <ModsView view={plan.mods} rows={PLAN_ROWS}/>}
        {view === 'resets' && <ResetsView canMark={plan.goals_available} snapshotAt={snapshotAt}/>}
        {view === 'duo' && <DuoPanel planRevision={`${planRevision}|${snapshotAt}|${sourcesRevision}`}/>}
        {view === 'routes' && <RoutesPanel plan={plan} busy={busy} pricing={pricing} liveNote={liveNote} onLivePrices={() => { void livePrices() }} onSources={sources => change(() => setPlannerSources(sources), 'Could not change the sources.')}/>}
        {view === 'foundry' && <FoundryPanel view={plan.foundry} now={now}/>}
        <FreshnessPanel rows={plan.freshness}/>
      </>}
  </section>
}

function viewCount(plan: PlannerView, view: PlanView, now: number): string {
  // F14 reads its own report, not the plan; it has no count to show here.
  if (view === 'resets') return '·'
  // The duo view reads its own state; it has no count until it is opened.
  if (view === 'duo') return '×2'
  const section = plan[view]
  if (!section.available) return '–'
  if (view === 'sets') return String(filterSets(plan.sets.sets, { group: 'next', gear: 'all', prime: 'all' }).length)
  if (view === 'relics') return String(wishlistActive(plan) ? plan.wishlist.relics.length : plan.relics.relics.length)
  if (view === 'refining') return String(refineTotals(plan.refining.relics).copies)
  // Builds ready to claim: the one thing the Foundry view must never leave unsaid.
  if (view === 'foundry') return String(readyBuilds(plan.foundry, now).length)
  // The view opens on the augments for held Warframes, so that is what the count counts.
  if (view === 'mods') return String(plan.mods.missing.filter(isAugment).length)
  return String(plan.routes.items.length)
}

// ---- goals ----------------------------------------------------------------------------------

type GoalKind = Goal['kind']

function GoalPanel({ plan, busy, onAdd, onRemove, onMove }: { plan: PlannerView; busy: boolean; onAdd: (goal: Goal) => void; onRemove: (id: number) => void; onMove: (id: number, index: number) => void }) {
  const [kind, setKind] = useState<GoalKind>('target')
  const [query, setQuery] = useState('')
  const [gear, setGear] = useState<GearType>('warframe')
  // A target is an item still to master; the sets list is exactly that list, by path.
  // One choice per path; items that share a name (Grimoire) carry their path segment, so each
  // can be picked. The typed text is matched against those labels, never against bare names.
  const targets = useMemo(() => targetChoices(plan.sets.sets), [plan.sets.sets])
  const target = targets.find(entry => entry.label.toLocaleLowerCase() === query.trim().toLocaleLowerCase())
  const listed = (goal: Goal) => plan.goals.some(entry => sameGoal(entry.goal, goal))
  const candidate: Goal | null = kind === 'completion'
    ? { kind: 'completion' }
    : kind === 'max_value'
      ? { kind: 'max_value' }
    : kind === 'target'
      ? target ? { kind: 'target', item: target.path } : null
      : { kind: 'next_of_type', gear }
  const last = plan.goals.length === 1
  const [editing, setEditing] = useState(false)
  // The wishlist plans in its own order (G1 last, finished targets gone); say that order.
  const showEffectiveGoals = plan.wishlist.available && (plan.wishlist.active || plan.goals.some(entry => entry.hidden))
  const visibleGoals = plan.goals.filter(entry => !entry.hidden)
  const planned = showEffectiveGoals ? plan.wishlist.goals.map(goal => plannedGoalLabel(plan, goal)) : visibleGoals.map(goalLabel)
  const [first = 'Game completion', ...rest] = planned
  // The goal planned for first: the wishlist's own first, which need not be the stored first.
  const leading = showEffectiveGoals ? visibleGoals.find(entry => sameGoal(entry.goal, plan.wishlist.goals[0])) : visibleGoals[0]

  // One line until the player wants to change it: the goal frames the answers below, and a full
  // editor above them would push the answer band off the first screen.
  return <div className="goal-panel">
    <div className="goal-head">
      <p className="plan-lead">Planning for <b>{first}</b>{rest.length > 0 && <>, then {rest.join(', ')}</>}</p>
      <button type="button" className="stamp" aria-expanded={editing} disabled={!plan.goals_available} aria-describedby={plan.goals_available ? undefined : 'goals-unavailable'} onClick={() => setEditing(value => !value)}><span>{editing ? 'Done' : 'Edit goals'}</span></button>
    </div>
    {!plan.goals_available && <p id="goals-unavailable" className="register-line">Goals can be changed once the planner's own file is part of this build.</p>}
    {editing && plan.goals_available && <>
    <ol className="goal-list" aria-label="Goals">
      {plan.goals.map((entry, index) => <li key={entry.id} className="goal-line" data-active={entry === leading || undefined}>
        <span className="goal-rank" aria-hidden="true">{index + 1}</span>
        <span className="goal-name">{goalLabel(entry)}</span>
        {entry.hidden && <span className="hallmark">Hidden in Settings</span>}
        {entry === leading && <span className="hallmark owned">Planning for</span>}
        <span className="goal-actions">
          <button type="button" className="stamp" disabled={busy || index === 0} aria-label={`Move ${goalLabel(entry)} up`} onClick={() => onMove(entry.id, index - 1)}><span>Up</span></button>
          {/* The planner keeps at least one goal (F3); an empty list would leave nothing to plan for. */}
          <button type="button" className="stamp" disabled={busy || last} aria-label={`Remove ${goalLabel(entry)}`} onClick={() => onRemove(entry.id)}><span>Remove</span></button>
        </span>
      </li>)}
    </ol>
    <form className="goal-add" aria-label="Add a goal" onSubmit={event => {
      event.preventDefault()
      if (candidate && !listed(candidate)) {
        onAdd(candidate)
        setQuery('')
      }
    }}>
      <div className="tally" role="group" aria-label="Goal kind">
        {([['completion', 'Completion'], ['target', 'One item'], ['next_of_type', 'Next of a type'], ['max_value', 'Most value']] as const).map(([value, label]) => <button
          type="button" key={value} aria-pressed={kind === value} onClick={() => setKind(value)}>{label}</button>)}
      </div>
      {kind === 'target' && <label className="search-slot goal-search">
        <span className="sr-only">Item to aim for</span>
        <input type="search" aria-label="Item to aim for" placeholder="Item to aim for…" list="planner-targets" value={query} onChange={event => setQuery(event.target.value)}/>
        <datalist id="planner-targets">{targets.map(entry => <option key={entry.path} value={entry.label}/>)}</datalist>
      </label>}
      {kind === 'next_of_type' && <label className="goal-gear">
        <span className="sr-only">Type</span>
        <select aria-label="Type" value={gear} onChange={event => setGear(event.target.value as GearType)}>
          {GEAR_TYPES.map(value => <option key={value} value={value}>{gearLabel(value)}</option>)}
        </select>
      </label>}
      <button type="submit" className="stamp" disabled={busy || !candidate || listed(candidate)}><span>{candidate && listed(candidate) ? 'Already listed' : 'Add goal'}</span></button>
    </form>
    </>}
  </div>
}

// ---- the answer band ------------------------------------------------------------------------

/** Four answers, one per view, so the band alone says what to do next. */
function LeadBand({ plan }: { plan: PlannerView }) {
  const relic = plan.relics.relics[0]
  const wish = wishlistActive(plan) ? plan.wishlist.relics[0] ?? null : undefined
  const set = closestSet(plan.sets.sets)
  const refine = refineTotals(plan.refining.relics)
  const farm = plan.relics.farm[0]
  return <div className="assay-band plan-band">
    {/* The band and the Relics view read the same ranking, so they never disagree. */}
    {wish !== undefined
      ? <LeadCell kind="crack" label="Crack next" available
        value={wish ? `${wish.name}${wish.use === 'intact' ? '' : ` ${refinementLabel(wish.use)}`}` : undefined}
        note={wish ? wishNote(plan, wish) : 'No held relic serves a goal on your list'}/>
      : <LeadCell kind="crack" label="Crack next" available={plan.relics.available}
        value={relic && `${relic.name}${relic.run_refinement === 'intact' ? '' : ` ${refinementLabel(relic.run_refinement)}`}`}
        note={relic ? `${percent(runChance(relic))} for a part you need${relic.last_part ? ', including a last part' : ''}` : 'No held relic drops a part you need'}/>}
    <LeadCell kind="closest" label="Closest set" available={plan.sets.available}
      value={set?.name}
      note={set ? `${partsFraction(set)} parts · missing ${set.missing_parts.map(part => partLabel(part.name, set.name)).join(', ')}` : 'No set is started'}/>
    <LeadCell kind="refine" label="Refine" available={plan.refining.available}
      value={refine.copies ? `${refine.copies} cop${refine.copies === 1 ? 'y' : 'ies'}` : 'Nothing'}
      note={plan.refining.traces_held === null
        ? 'Void Traces held are unknown'
        : `${refine.relics ? `${refine.relics} relic${refine.relics === 1 ? '' : 's'} · ` : ''}${plan.refining.traces_planned.toLocaleString('en-US')} of ${plan.refining.traces_held.toLocaleString('en-US')} Void Traces`}/>
    <LeadCell kind="farm" label="Farm next" available={plan.relics.available}
      value={farm?.name}
      note={farm ? `${percent(farm.chance)} · ${farm.where ?? 'no drop location known'}` : 'No unvaulted relic drops a part you need'}/>
  </div>
}

/** Why a wishlist relic is next: the goal it serves, and what it pays when that goal is G4. */
function wishNote(plan: PlannerView, relic: WishRelic): string {
  const goal = plan.wishlist.goals[relic.serves]
  if (goal.kind === 'max_value') return `${runValueLabel(relic, plan.settings.economy)} per run`
  const label = plannedGoalLabel(plan, goal)
  // Under chance scoring a goal's score is the chance of one of its parts; weighted, it is not a
  // chance at all, so only the goal is named.
  return plan.settings.scoring === 'chance' ? `${percent(relic.scores[relic.serves])} for ${label}` : `Best for ${label}`
}

function LeadCell({ kind, label, available, value, note }: { kind: string; label: string; available: boolean; value: string | undefined; note: string }) {
  return <div className={`band-cell plan-cell ${kind}`} data-summary={kind}>
    <span className="band-figure">{available ? value ?? 'None' : '–'}</span>
    <span className="band-label">{label}</span>
    <p className="band-note">{available ? note : 'Not computed yet'}</p>
  </div>
}

function chanceAt(relic: RankedRelic): number {
  return relic.chance[REFINEMENTS.indexOf(relic.use)]
}

function runChance(relic: RankedRelic): number {
  return relic.chance[REFINEMENTS.indexOf(relic.run_refinement)]
}

// ---- views ----------------------------------------------------------------------------------

const unavailableDetail: Record<PlanUnavailable, string> = {
  no_planner_file: "The planner's own file could not be opened; the Data sources row says why.",
  no_sync: 'Refresh the inventory once; the plan is computed from the stored sync.',
  no_graph: 'The item catalog is still loading. This view fills in once it has loaded.',
  planner_unreadable: "The planner's own file could not be read. Restart TennoScope; if it persists, check the Data sources row.",
}

/** `reason` null with the section unavailable: the engine behind it is not wired in this build. */
function Unavailable({ what, reason }: { what: string; reason: PlanUnavailable | null }) {
  return <EmptyState title={`${what} not computed yet`} detail={reason ? unavailableDetail[reason] : 'The planner engine behind this view is not part of this build yet. A sync does not change that.'}/>
}

/** "Show all" below a list cut to PLAN_ROWS, so the first screen stays a short answer. */
function useCut<T>(rows: T[]): { shown: T[]; more: React.ReactNode } {
  const [all, setAll] = useState(false)
  const shown = all ? rows : rows.slice(0, PLAN_ROWS)
  const more = rows.length > PLAN_ROWS
    ? <button type="button" className="stamp plan-more" onClick={() => setAll(value => !value)}><span>{all ? 'Show fewer' : `Show all ${rows.length}`}</span></button>
    : null
  return { shown, more }
}

function SetsPanel({ plan }: { plan: PlannerView }) {
  const [filter, setFilter] = useState<SetFilter>({ group: 'next', gear: 'all', prime: 'all' })
  const rows = useMemo(() => filterSets(plan.sets.sets, filter), [plan.sets.sets, filter])
  const routes = useMemo(() => new Map(plan.routes.items.map(item => [item.path, item])), [plan.routes.items])
  const { shown, more } = useCut(rows)
  if (!plan.sets.available) return <Unavailable what="Sets" reason={plan.plan_unavailable}/>
  const set = closestSet(plan.sets.sets)
  return <div className="register plan-view">
    <p className="plan-lead">{set
      ? <>Closest: <b>{set.name}</b>, {partsFraction(set)} parts, missing {set.missing_parts.map(part => partLabel(part.name, set.name)).join(', ')}.</>
      : 'No set is started yet.'}</p>
    <div className="register-filters">
      <div className="tally" role="group" aria-label="Set state">
        {(Object.keys(groupLabel) as SetGroup[]).map(group => <button type="button" key={group} aria-pressed={filter.group === group} onClick={() => setFilter(value => ({ ...value, group }))}>{groupLabel[group]}</button>)}
      </div>
      <div className="tally" role="group" aria-label="Prime">
        {([['all', 'All'], ['prime', 'Prime'], ['non_prime', 'Non-Prime']] as const).map(([prime, label]) => <button type="button" key={prime} aria-pressed={filter.prime === prime} onClick={() => setFilter(value => ({ ...value, prime }))}>{label}</button>)}
      </div>
      <label className="goal-gear">
        <span className="sr-only">Gear type</span>
        <select aria-label="Gear type" value={filter.gear} onChange={event => setFilter(value => ({ ...value, gear: event.target.value as GearType | 'all' }))}>
          <option value="all">All but misc</option>
          {GEAR_TYPES.map(value => <option key={value} value={value}>{gearLabel(value)}</option>)}
        </select>
      </label>
    </div>
    {rows.length
      ? <>
        {/* Navid's sets.py columns, in his order: this is the table he reads today. */}
        <table className="plan-table" aria-label="Sets">
          <thead><tr><th scope="col">Parts</th><th scope="col">Set</th><th scope="col">Type</th><th scope="col">Vaulted</th><th scope="col">Status</th><th scope="col">Missing parts</th><th scope="col">Missing ingredients</th></tr></thead>
          <tbody>{shown.map(entry => <SetRow key={entry.path} set={entry} routes={routes}/>)}</tbody>
        </table>
        {more}
      </>
      : <EmptyState title="Nothing in this group" detail="Try another state or type."/>}
  </div>
}

const stateLabel: Record<SetProgress['state'], string> = {
  not_started: 'Not started', some_parts: 'Some parts', all_parts: 'All parts', building: 'Building', built: 'Built', mastered: 'Mastered',
}

function SetRow({ set, routes }: { set: SetProgress; routes: Map<string, ItemRoutes> }) {
  const progress = set.parts_needed ? Math.min(set.parts_held / set.parts_needed, 1) : 0
  const ingredients = set.missing_resources.map(resource => `${resource.name} ${resource.held.toLocaleString('en-US')}/${resource.needed.toLocaleString('en-US')}`)
  for (const part of set.awaiting) ingredients.push(`${partLabel(part.name, set.name)} building`)
  if (set.credits_short) ingredients.push(`${set.credits_short.toLocaleString('en-US')} credits`)
  // A wallet nobody has read is not a shortfall, but the player should know it wasn't checked.
  else if (set.credits_short === null && set.state === 'all_parts' && set.credits_needed > 0) ingredients.push(`${set.credits_needed.toLocaleString('en-US')} credits (wallet unknown)`)
  return <tr data-state={set.state}>
    <td className="plan-parts">
      <span className="plan-figure">{partsFraction(set)}</span>
      <span className="plan-meter" aria-hidden="true"><i style={{ width: `${progress * 100}%` }}/></span>
    </td>
    <th scope="row">{set.name}{set.mastery_rank !== null && <span className="hallmark">MR {set.mastery_rank}</span>}</th>
    <td>{gearTypeLabel(set.gear)}{set.prime && ' · Prime'}</td>
    <td>{set.vaulted ? <span className="hallmark doubt">Vaulted</span> : '–'}</td>
    <td>{stateLabel[set.state]}</td>
    <td className="plan-missing">{set.missing_parts.length
      ? set.missing_parts.map(part => {
        const route = routes.get(part.path)
        return <span key={part.path} className="plan-part">
          <b>{partLabel(part.name, set.name)}</b>{part.needed - part.held > 1 && ` ×${part.needed - part.held}`}
          {route && <em> {route.summary}</em>}
        </span>
      })
      : '–'}</td>
    <td className="plan-ingredients">{ingredients.length ? ingredients.join(' · ') : '–'}</td>
  </tr>
}

function RelicsPanel({ plan, busy, onScoring, onEconomy }: { plan: PlannerView; busy: boolean; onScoring: (scoring: PlannerView['settings']['scoring']) => void; onEconomy: (economy: PlannerView['settings']['economy']) => void }) {
  const { shown, more } = useCut(plan.relics.relics)
  // F5 gives one row per held stack, so a relic can have several; the cell shows the one that acts.
  const advice = useMemo(() => {
    const rank: Record<RefineVerdict, number> = { refine: 0, later: 1, no: 2 }
    const byRelic = new Map<string, RefineAdvice>()
    for (const entry of plan.refining.relics) {
      const held = byRelic.get(entry.relic_path)
      if (!held || rank[entry.verdict] < rank[held.verdict]) byRelic.set(entry.relic_path, entry)
    }
    return byRelic
  }, [plan.refining.relics])
  const settings = <div className="register-filters">
    <div className="tally" role="group" aria-label="Scoring">
      {([['chance', 'By chance'], ['weighted', 'Weighted by plat']] as const).map(([scoring, label]) => <button type="button" key={scoring} disabled={busy || !plan.goals_available} aria-pressed={plan.settings.scoring === scoring} onClick={() => onScoring(scoring)}>{label}</button>)}
    </div>
    {/* G4's currency; F13's sell list reads the same setting. */}
    <div className="tally" role="group" aria-label="Value in">
      {ECONOMIES.map(([economy, label]) => <button type="button" key={economy} disabled={busy || !plan.goals_available} aria-pressed={plan.settings.economy === economy} onClick={() => onEconomy(economy)}>{label}</button>)}
    </div>
  </div>
  if (wishlistActive(plan)) return <WishlistRelics plan={plan} settings={settings}/>
  if (!plan.relics.available) return <Unavailable what="Relics" reason={plan.plan_unavailable}/>
  const top = plan.relics.relics[0]
  return <div className="register plan-view">
    <p className="plan-lead">{top
      ? <>Crack <b>{top.name}</b> at {refinementLabel(top.run_refinement)} next: {percent(runChance(top))} for a part you need{top.run_refinement !== top.use && ', after refining'}.</>
      : 'None of your relics drops a part you need.'}</p>
    {settings}
    {plan.relics.relics.length > 0 && <>
      {/* Navid's relics.py columns, in his order. */}
      <table className="plan-table" aria-label="Relics to crack">
        <thead><tr><th scope="col">Relic</th><th scope="col">Owned</th><th scope="col">Vaulted</th><th scope="col">Chance</th><th scope="col">Refine?</th><th scope="col">Needed parts</th></tr></thead>
        <tbody>
          {shown.map(relic => <tr key={relic.path}>
            <th scope="row">{relic.name}</th>
            <td className="plan-held">{relic.held.map((copies, index) => copies ? `${copies} ${refinementLabel(REFINEMENTS[index])}` : null).filter(Boolean).join(' · ')}</td>
            <td>{relic.vaulted ? <span className="hallmark doubt">Vaulted</span> : '–'}</td>
            {/* relics.py's "49% -> 60%": the chance as held, then at the refinement the trace plan runs it at. */}
            <td className="plan-figure plan-held" title={`Radiant ${percent(relic.chance[3])}`}>{relic.run_refinement === relic.use
              ? <><b>{percent(chanceAt(relic))}</b> <em>{refinementLabel(relic.use)}</em></>
              : <>{percent(chanceAt(relic))} → <b>{percent(runChance(relic))}</b> <em>{refinementLabel(relic.run_refinement)}</em></>}</td>
            <td className="plan-held"><RefineCell advice={advice.get(relic.path)} available={plan.refining.available}/></td>
            <td>{relic.rewards.filter(reward => reward.needed).map(reward => `${reward.name}${reward.vaulted_only ? ' (V)' : ''}`).join(', ')}{relic.last_part && <span className="hallmark owned">Last part</span>}</td>
          </tr>)}
        </tbody>
      </table>
      {more}
    </>}
    {plan.relics.farm.length > 0 && <div className="plan-aside">
      <h2>Farm these</h2>
      <p className="register-line">Unvaulted relics you don't hold that drop a part you need</p>
      <ul className="plan-farm">
        {plan.relics.farm.slice(0, 5).map(farm => <li key={farm.path}><b>{farm.name}</b> {percent(farm.chance)} <em>{farm.where ?? 'no drop location known'}</em></li>)}
      </ul>
    </div>}
  </div>
}

/** F17: the held relics ranked across the whole goal list, each with the goal it serves first. */
function WishlistRelics({ plan, settings }: { plan: PlannerView; settings: React.ReactNode }) {
  const { relics } = plan.wishlist
  const { shown, more } = useCut(relics)
  const top = relics[0]
  return <div className="register plan-view">
    <p className="plan-lead">{top
      ? <>Crack <b>{top.name}</b> at {refinementLabel(top.use)} next: {wishNote(plan, top)}.</>
      : 'None of your relics serves a goal on your list.'}</p>
    {settings}
    {relics.length > 0 && <>
      <table className="plan-table" aria-label="Relics for your goals">
        <thead><tr><th scope="col">Relic</th><th scope="col">Owned</th><th scope="col">Vaulted</th><th scope="col">Crack at</th><th scope="col">Serves</th><th scope="col">Per run</th></tr></thead>
        <tbody>
          {shown.map(relic => <tr key={relic.path}>
            <th scope="row">{relic.name}</th>
            <td className="plan-held">{relic.held.map((copies, index) => copies ? `${copies} ${refinementLabel(REFINEMENTS[index])}` : null).filter(Boolean).join(' · ')}</td>
            <td>{relic.vaulted ? <span className="hallmark doubt">Vaulted</span> : '–'}</td>
            <td>{refinementLabel(relic.use)}</td>
            <td>{plannedGoalLabel(plan, plan.wishlist.goals[relic.serves])}</td>
            <td className="plan-figure">{runValueLabel(relic, plan.settings.economy)}</td>
          </tr>)}
        </tbody>
      </table>
      {more}
    </>}
  </div>
}

/** F5's advice for one relic, in the words relics.py's "Refine?" column uses. */
function RefineCell({ advice, available }: { advice: RefineAdvice | undefined; available: boolean }) {
  if (!available || !advice) return <>–</>
  if (advice.verdict === 'refine' && advice.to) return <span className="hallmark verdict refine">Refine → {refinementLabel(advice.to)}{advice.copies > 1 ? ` ×${advice.copies}` : ''}</span>
  if (advice.verdict === 'later' && advice.to) return <>Later → {refinementLabel(advice.to)}</>
  return <>No</>
}

function RefiningPanel({ plan }: { plan: PlannerView }) {
  const { refining } = plan
  const { shown, more } = useCut(refining.relics)
  if (!refining.available) return <Unavailable what="Refining" reason={plan.plan_unavailable}/>
  const refine = refineTotals(refining.relics)
  return <div className="register plan-view">
    <p className="plan-lead">{refine.copies
      ? <>Refine <b>{refine.copies} cop{refine.copies === 1 ? 'y' : 'ies'}</b> of {refine.relics} relic{refine.relics === 1 ? '' : 's'} for {refining.traces_planned.toLocaleString('en-US')} Void Traces{refining.traces_held !== null && <> of the {refining.traces_held.toLocaleString('en-US')} you hold</>}.</>
      : refining.traces_held === null ? 'Void Traces held are unknown, so nothing is planned.' : 'No refinement is worth its traces right now.'}</p>
    {refining.relics.length > 0 && <>
      <table className="plan-table" aria-label="Refining plan">
        <thead><tr><th scope="col">Relic</th><th scope="col">Advice</th><th scope="col">Refine</th><th scope="col">Copies</th><th scope="col">Traces</th><th scope="col">Chance</th></tr></thead>
        <tbody>{shown.map(entry => <RefineRow key={`${entry.relic_path}-${entry.from}`} entry={entry}/>)}</tbody>
      </table>
      {more}
    </>}
  </div>
}

function RefineRow({ entry }: { entry: RefineAdvice }) {
  return <tr data-verdict={entry.verdict}>
    <th scope="row">{entry.relic_name}</th>
    <td><span className={`hallmark verdict ${entry.verdict}`}>{verdictLabel[entry.verdict]}</span></td>
    <td>{entry.to ? `${refinementLabel(entry.from)} → ${refinementLabel(entry.to)}` : refinementLabel(entry.from)}</td>
    <td className="plan-figure">{entry.verdict === 'refine' ? entry.copies : '–'}</td>
    <td className="plan-figure">{entry.traces ? entry.traces.toLocaleString('en-US') : '–'}{entry.verdict === 'later' && entry.traces ? ' each' : ''}</td>
    <td className="plan-figure">{entry.to ? <>{percent(entry.chance_before)} → <b>{percent(entry.chance_after)}</b></> : percent(entry.chance_before)}</td>
  </tr>
}

function RoutesPanel({ plan, busy, pricing, liveNote, onLivePrices, onSources }: { plan: PlannerView; busy: boolean; pricing: boolean; liveNote: string | null; onLivePrices: () => void; onSources: (sources: PlannerView['settings']['sources']) => void }) {
  const { routes } = plan
  const { shown, more } = useCut(routes.items)
  if (!routes.available) return <Unavailable what="Routes" reason={null}/>
  return <div className="register plan-view">
    <p className="plan-lead"><b>{routes.items.length + routes.no_source.length} item{routes.items.length + routes.no_source.length === 1 ? '' : 's'}</b> to get: {routes.items.length} with a route{routes.no_source.length > 0 && <>, {routes.no_source.length} with no known source</>}.</p>
    <div className="register-filters">
      <div className="tally" role="group" aria-label="Sources">
        {([['everything', 'Every source'], ['relics_only', 'Relics only']] as const).map(([sources, label]) => <button type="button" key={sources} disabled={busy || !plan.goals_available} aria-pressed={plan.settings.sources === sources} onClick={() => onSources(sources)}>{label}</button>)}
      </div>
      <button type="button" className="stamp" disabled={routes.items.length === 0} aria-pressed={pricing} onClick={onLivePrices}><span>{pricing ? 'Stop asking' : 'Refresh live prices'}</span></button>
      {liveNote && <span className="register-line" aria-live="polite">{liveNote}</span>}
      {routes.hidden_by_sources > 0 && <span className="register-line">{routes.hidden_by_sources} item{routes.hidden_by_sources === 1 ? '' : 's'} hidden: no relic drops {routes.hidden_by_sources === 1 ? 'it' : 'them'}</span>}
    </div>
    {routes.items.length > 0 && <>
      <ul className="docket plan-docket" aria-label="Routes">
        {shown.map(item => <li key={item.path}><RouteLine item={item}/></li>)}
      </ul>
      {more}
    </>}
    {routes.no_source.length > 0 && <div className="plan-aside">
      <h2>No known source</h2>
      <p className="register-line">{routes.no_source.map(item => item.name).join(' · ')}</p>
    </div>}
  </div>
}

function RouteLine({ item }: { item: ItemRoutes }) {
  return <article className="plan-line route-line" aria-label={item.name}>
    <div className="plan-name">
      <h2>{item.name}{item.count > 1 && ` ×${item.count}`}</h2>
      <div className="marks">
        {item.vaulted && <span className="hallmark doubt">Vaulted: buy</span>}
        {item.for_items.length > 0 && <span className="register-line">for {item.for_items.map(entry => entry.name).join(', ')}</span>}
      </div>
    </div>
    <p className="route-summary">{item.summary}</p>
    <ul className="route-list">
      {item.routes.map((route, index) => <li key={index} data-kind={route.kind}>
        {/* The build cost belongs to the craft route only: a finished-item purchase builds nothing.
            Each recipe's craft route carries its own. */}
        {route.kind === 'craft' ? buildLabel(route.build, route.ready) : routeLabel(route)}
        {/* Wiki text is CC BY-NC-SA: it is fetched on this machine and always shown with its credit. */}
        {route.kind === 'text' && <> <a href={route.url} onClick={event => { event.preventDefault(); void openUrl(route.url) }}>Warframe wiki, CC BY-NC-SA</a></>}
      </li>)}
    </ul>
  </article>
}

/** "Build: 25,000 credits · Eidolon Shard 4/5". Unknown amounts are left out or shown as "?", never as 0. */
function buildLabel(build: NonNullable<ItemRoutes['build']>, ready = false): string {
  const parts = build.credits === null ? [] : [`${build.credits.toLocaleString('en-US')} credits`]
  if (build.blueprint) parts.unshift(`${build.blueprint.name} ${build.blueprint.held === null ? '?' : build.blueprint.held}/${build.blueprint.needed}`)
  if (build.build_secs !== null) parts.push(durationLabel(build.build_secs))
  for (const resource of build.resources) parts.push(`${resource.name} ${resource.held === null ? '?' : resource.held.toLocaleString('en-US')}/${resource.needed.toLocaleString('en-US')}`)
  return `${ready ? 'Ready to build' : 'Build'}: ${parts.length ? parts.join(' · ') : 'cost unknown'}`
}

// ---- freshness ------------------------------------------------------------------------------

function FreshnessPanel({ rows }: { rows: SourceFreshness[] }) {
  return <section className="plan-sources" aria-labelledby="plan-sources-title">
    <h2 id="plan-sources-title" className="register-line">Data sources</h2>
    <ul>
      {rows.map(row => {
        const reading = row.last_success ? stampReading(row.last_success) : null
        return <li key={row.source} className={`plan-source ${row.state}`} title={reading ? `${reading.exact} · ${row.message}` : row.message}>
          <span className="state-mark" aria-hidden="true"/>
          <span className="plan-source-name">{sourceLabel[row.source]}</span>
          <span className="plan-source-age">{reading ? reading.relative : row.state === 'ready' ? 'ready' : 'not loaded'}</span>
        </li>
      })}
    </ul>
  </section>
}

export type { GoalEntry }
