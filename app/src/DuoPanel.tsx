import { useEffect, useState } from 'react'
import { writeText } from '@tauri-apps/plugin-clipboard-manager'
import {
  cardFor,
  clearDuoPartner,
  exportDuoNeeds,
  getDuoView,
  importDuoNeeds,
  percent,
  REFINEMENTS,
  refinementLabel,
  type DuoView,
} from './planner'

/** The backend's own words when it has them: they are written for the player and never repeat
 * the file's text. */
const reason = (error: unknown, fallback: string) => typeof error === 'string' && error ? error : fallback

/** F16: swap needed parts with one partner and rank my relics by both lists. Only item paths
 * cross: the file carries no name, ID or anything else about either player. */
export function DuoPanel({ planRevision = '' }: { planRevision?: string }) {
  const [duo, setDuo] = useState<DuoView | null>(null)
  const [text, setText] = useState('')
  const [error, setError] = useState<string | null>(null)
  const [copied, setCopied] = useState(false)
  const [busy, setBusy] = useState(false)

  useEffect(() => {
    let active = true
    getDuoView()
      .then(next => { if (active) setDuo(next) })
      .catch(failure => { if (active) setError(reason(failure, 'The duo plan could not be read.')) })
    return () => { active = false }
    // Ranked again when the plan changes (goals, scoring, a sync): the copy button exports the
    // new goal list, so the table must not show the old one. A late answer for an older plan is
    // dropped, and the pasted text is separate state, so it stays.
  }, [planRevision])

  async function run(operation: () => Promise<void>, fallback: string) {
    setBusy(true)
    setError(null)
    try {
      await operation()
    } catch (failure) {
      setError(reason(failure, fallback))
    } finally {
      setBusy(false)
    }
  }

  const copy = () => run(async () => {
    setCopied(false)
    await writeText(await exportDuoNeeds())
    setCopied(true)
  }, 'Your needs could not be copied.')

  const load = () => run(async () => {
    setDuo(await importDuoNeeds(text))
    setText('')
  }, "Your partner's needs could not be imported.")

  const forget = () => run(async () => setDuo(await clearDuoPartner()), 'The partner could not be forgotten.')

  return <div className="register plan-view duo">
    <p className="plan-lead">{duo?.partner
      ? <>Your partner needs {duo.partner.parts} parts. {duo.relics[0]
        ? <>Crack <b>{duo.relics[0].name}</b> at {refinementLabel(REFINEMENTS[duo.relics[0].refinement])} together.</>
        : 'None of your relics drops a part either of you needs.'}</>
      : 'No partner imported. Send them your needs, paste theirs, and your relics are ranked for both of you.'}</p>
    {error && <p className="error-banner" role="alert">{error}</p>}
    <div className="duo-exchange">
      <button type="button" className="stamp" disabled={busy} onClick={copy}><span>Copy my needs</span></button>
      {copied && <span className="register-line" role="status">Copied. Only item paths, nothing about you.</span>}
      <label className="duo-paste">
        <span>Partner's needs</span>
        <textarea rows={2} spellCheck={false} value={text} onChange={event => setText(event.target.value)}/>
      </label>
      <button type="button" className="stamp" disabled={busy || !text.trim()} onClick={load}><span>Import</span></button>
      {duo?.partner && <button type="button" className="stamp" disabled={busy} onClick={forget}><span>Forget partner</span></button>}
    </div>
    {duo && duo.relics.length > 0 && <table className="plan-table" aria-label="Relics for both of you">
      <thead><tr><th scope="col">Relic</th><th scope="col">Run at</th><th scope="col">You</th><th scope="col">Partner</th><th scope="col">Cards to take</th></tr></thead>
      <tbody>
        {duo.relics.map(relic => <tr key={relic.path}>
          <th scope="row">{relic.name}</th>
          <td>{refinementLabel(REFINEMENTS[relic.refinement])}</td>
          <td className="plan-figure">{percent(relic.mine)}</td>
          <td className="plan-figure">{percent(relic.partner)}</td>
          <td><ul className="duo-cards">
            {relic.rewards.map(reward => <li key={reward.path}><span>{reward.name}</span> <em>{cardFor(reward)}</em></li>)}
          </ul></td>
        </tr>)}
      </tbody>
    </table>}
  </div>
}
