import { useEffect, useState } from 'react'
import { Plus, Trash2 } from 'lucide-react'
import { api } from '../lib/api'
import { useStore } from '../lib/store'
import VideoFields from '../components/VideoFields'

export default function Profiles() {
  const settings = useStore((s) => s.settings)!
  const update = useStore((s) => s.update)
  const [chosen, setChosen] = useState(0)
  const [exe, setExe] = useState('')
  const [running, setRunning] = useState<string[]>([])
  useEffect(() => void api.runningApps().then(setRunning).catch(() => {}), [])

  const { profiles } = settings
  const profile = profiles[Math.min(chosen, profiles.length - 1)]
  const add = () => {
    let name = exe.trim()
    if (!name) return
    if (!name.toLowerCase().endsWith('.exe')) name += '.exe'
    const at = profiles.findIndex((p) => p.exe.toLowerCase() === name.toLowerCase())
    if (at >= 0) return setChosen(at)
    void update({ profiles: [...profiles, { exe: name, name: name.slice(0, -4), video: { ...settings.video } }] })
    setChosen(profiles.length)
    setExe('')
  }

  return (
    <div className="flex h-full min-h-0 gap-3">
      <div className="glass no-shrink flex w-64 shrink-0 flex-col gap-2 overflow-y-auto rounded-2xl p-3">
        <h2 className="font-semibold">Game <span className="text-sky-300">Profiles</span></h2>
        <p className="text-[12px] text-slate-500">Applied the moment the game comes forward. A listed game is recorded even when windowed.</p>
        <form className="flex gap-2" onSubmit={(e) => { e.preventDefault(); add() }}>
          <input className="field" list="running" placeholder="game.exe" value={exe} onChange={(e) => setExe(e.target.value)} />
          <datalist id="running">{running.map((r) => <option key={r} value={r} />)}</datalist>
          <button className="btn" aria-label="Add profile"><Plus className="size-4" /></button>
        </form>
        <div className="stagger space-y-1.5">
          {profiles.map((p) => (
            <button key={p.exe} className={`btn w-full !justify-start ${p === profile ? 'btn-primary' : ''}`} onClick={() => setChosen(profiles.indexOf(p))}>{p.name}</button>
          ))}
        </div>
      </div>
      <div className="glass min-w-0 flex-1 overflow-y-auto rounded-2xl p-4">
        {profile ? (
          <div key={profile.exe} className="view">
            <div className="mb-2 flex items-center justify-between">
              <h2 className="text-base font-semibold">{profile.name} <span className="text-[12px] font-normal text-slate-500">{profile.exe}</span></h2>
              <button className="btn" onClick={() => update({ profiles: profiles.filter((p) => p !== profile) })}><Trash2 className="size-4" /> Remove</button>
            </div>
            <VideoFields video={profile.video} onChange={(video) => update({ profiles: profiles.map((p) => (p === profile ? { ...p, video } : p)) })} />
          </div>
        ) : (
          <div className="rise flex h-full items-center justify-center text-center text-slate-400">Add a game to give it its own quality,<br />such as 1440p for a shooter and 1080p for something slower.</div>
        )}
      </div>
    </div>
  )
}
