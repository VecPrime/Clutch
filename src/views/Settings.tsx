import { useEffect, useState } from 'react'
import { api } from '../lib/api'
import { useStore } from '../lib/store'
import type { Encoder, Hotkeys } from '../lib/types'
import { AppList, Card, Field, NumberInput, Segmented, Toggle } from '../components/controls'
import VideoFields from '../components/VideoFields'
import BenchmarkCard from '../components/BenchmarkCard'
import PageHead from '../components/PageHead'

const NAMES: Record<keyof Hotkeys, string> = { short: 'Save short replay', long: 'Save long replay', record: 'Start or stop recording', marker: 'Drop a marker' }
const LENGTHS = [15, 30, 60, 90, 120, 300]
const label = (s: number) => (s < 120 ? `${s}s` : `${s / 60}m`)

/** Keys that do not type anything, so they are safe to take over on their own. */
const ALONE = /^(F\d+|Insert|Home|End|PageUp|PageDown|Pause|ScrollLock|Numpad\w+)$/
/** Every key Windows lets a program claim, by its browser name. */
const USABLE = /^([A-Z0-9]|F\d+|Numpad(\d|Add|Subtract|Multiply|Divide|Decimal|Enter)|Arrow(Up|Down|Left|Right)|Insert|Home|End|PageUp|PageDown|Pause|ScrollLock|Space|Enter|Minus|Equal|Comma|Period|Slash|Semicolon|Quote|Backquote|Backslash|Bracket(Left|Right))$/

/** Turns a key press into "Alt+F9". */
function HotkeyBox({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const [listening, setListening] = useState(false)
  const [held, setHeld] = useState('')
  const [problem, setProblem] = useState('')
  const stop = () => {
    setListening(false)
    setHeld('')
    void api.listenHotkeys(true).catch(() => {})
  }
  return (
    <span className="flex flex-col items-end gap-1">
      <input className={`field !w-44 cursor-pointer text-center ${listening ? '!border-sky-400' : ''}`} readOnly
        value={listening ? held || 'Press keys…' : value} placeholder="Off" title="Click, then press the keys. Backspace turns it off, Esc cancels."
        onFocus={() => { setListening(true); setProblem(''); void api.listenHotkeys(false).catch(() => {}) }}
        onBlur={stop}
        onKeyUp={() => setHeld('')}
        onKeyDown={(e) => {
          if (e.key === 'Tab') return
          e.preventDefault()
          const box = e.currentTarget
          if (e.key === 'Escape') return box.blur()
          if (e.key === 'Backspace' || e.key === 'Delete') { onChange(''); return box.blur() }
          const mods = [e.ctrlKey && 'Ctrl', e.altKey && 'Alt', e.shiftKey && 'Shift'].filter(Boolean)
          if (['Control', 'Shift', 'Alt', 'AltGraph', 'Meta'].includes(e.key)) return setHeld(mods.length ? `${mods.join('+')}+…` : '')
          const key = e.code.replace(/^Key|^Digit/, '')
          if (!USABLE.test(key)) return setProblem('That key can’t be a hotkey.')
          // A bare letter as a global hotkey would swallow it everywhere.
          if (!mods.length && !ALONE.test(key)) return setProblem('Add Ctrl, Alt or Shift.')
          onChange([...mods, key].join('+'))
          box.blur()
        }} />
      {listening && problem && <span className="text-[12px] text-amber-300" role="alert">{problem}</span>}
    </span>
  )
}

/** Which source goes to which track of the saved file. */
function Matrix() {
  const s = useStore((x) => x.settings)!
  const update = useStore((x) => x.update)
  const [running, setRunning] = useState<string[]>([])
  const [mics, setMics] = useState<string[]>([])
  useEffect(() => {
    void api.runningApps().then(setRunning).catch(() => {})
    void api.microphones().then(setMics).catch(() => {})
  }, [])

  type Route = 'voice' | 'never' | 'none'
  const apps = [...s.voiceApps, ...s.excludedApps]
  const route = (app: string, to: Route) => update({
    voiceApps: to === 'voice' ? [...s.voiceApps.filter((a) => a !== app), app] : s.voiceApps.filter((a) => a !== app),
    excludedApps: to === 'never' ? [...s.excludedApps.filter((a) => a !== app), app] : s.excludedApps.filter((a) => a !== app),
  })
  const dot = (on: boolean, click: () => void, name: string) => (
    <button type="button" aria-label={name} aria-pressed={on} onClick={click} className={`mx-auto block size-4 cursor-pointer rounded-full border transition-transform hover:scale-125 ${on ? 'border-sky-400 bg-sky-400' : 'border-white/30'}`} />
  )

  return (
    <Card title="Audio routing">
      <table className="w-full text-left">
        <thead className="text-[11px] text-slate-500">
          <tr><th className="font-normal">Source</th><th className="w-20 text-center font-normal">1 · Game</th><th className="w-20 text-center font-normal">2 · Chat</th><th className="w-20 text-center font-normal">3 · Mic</th><th className="w-20 text-center font-normal">Never</th></tr>
        </thead>
        <tbody>
          <tr className="border-t border-white/10"><td className="py-1.5">The game</td><td>{dot(s.recordGameAudio, () => update({ recordGameAudio: !s.recordGameAudio }), 'Record game audio')}</td><td /><td /><td /></tr>
          <tr className="border-t border-white/10"><td className="py-1.5">Microphone</td><td /><td /><td>{dot(s.recordMic, () => update({ recordMic: !s.recordMic }), 'Record microphone')}</td><td /></tr>
          {apps.map((app) => (
            <tr key={app} className="border-t border-white/10">
              <td className="py-1.5">{app}</td><td />
              <td>{dot(s.voiceApps.includes(app), () => route(app, s.voiceApps.includes(app) ? 'none' : 'voice'), `${app} to chat track`)}</td><td />
              <td>{dot(s.excludedApps.includes(app), () => route(app, s.excludedApps.includes(app) ? 'none' : 'never'), `Never record ${app}`)}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <div className="mt-2"><AppList addOnly items={[]} running={running} placeholder="Add a chat app, e.g. TeamSpeak.exe" onChange={([app]) => route(app, 'voice')} /></div>
      <p className="mt-2 text-[12px] text-slate-500">Only the game and the apps on the chat track are captured, so music and browsers stay out. On the desktop, track 1 is everything you hear, minus one running app from the Never column.</p>
      <Toggle label="Record chat track" on={s.recordVoice} onChange={(recordVoice) => update({ recordVoice })} />
      <Field label="Microphone">
        <select className="field !w-60" value={s.micDevice} onChange={(e) => update({ micDevice: e.target.value })}>
          <option value="">Windows default</option>
          {mics.map((m) => <option key={m}>{m}</option>)}
        </select>
      </Field>
      <Toggle label="Noise suppression" hint="Applied to the mic track when a clip is saved." on={s.noiseSuppression} onChange={(noiseSuppression) => update({ noiseSuppression })} />
      <Field label="Push to talk" hint="The mic is recorded only while this is held. Use the same key as your voice chat.">
        <select className="field !w-40" value={s.pushToTalk} onChange={(e) => update({ pushToTalk: e.target.value })}>
          <option value="">Always on</option>
          {['V', 'B', 'T', 'G', 'C', 'CapsLock', 'Shift', 'Ctrl', 'Alt', 'Mouse4', 'Mouse5'].map((k) => <option key={k}>{k}</option>)}
        </select>
      </Field>
    </Card>
  )
}

const gb = (bytes: number) => `${(bytes / 2 ** 30).toFixed(bytes < 10 * 2 ** 30 ? 1 : 0)} GB`

/** Kills and wins that games report themselves, and saving without a keyboard. */
function Automatic() {
  const s = useStore((x) => x.settings)!
  const update = useStore((x) => x.update)
  const toast = useStore((x) => x.toast)
  // Saved only if the file in the game's folder could be written.
  const link = (game: 'cs2' | 'dota', key: 'autoCs2' | 'autoDota', on: boolean) =>
    api.connectGame(game, on).then(() => update({ [key]: on })).catch(toast)
  return (
    <Card title="Automatic clips">
      <Toggle label="League of Legends" hint="Kills and wins. Nothing to set up." on={s.autoLeague} onChange={(autoLeague) => update({ autoLeague })} />
      <Toggle label="Counter-Strike 2" hint="Adds one small settings file to the game. Restart CS2 after turning this on." on={s.autoCs2} onChange={(on) => link('cs2', 'autoCs2', on)} />
      <Toggle label="Dota 2" hint="Also add -gamestateintegration to Dota’s launch options in Steam, then restart it." on={s.autoDota} onChange={(on) => link('dota', 'autoDota', on)} />
      <Toggle label="Save a clip each time" hint="Off: kills are only marked on clips you save yourself. A streak becomes one clip." on={s.autoSave} onChange={(autoSave) => update({ autoSave })} />
      <p className="pb-2 text-[12px] text-slate-500">These use each game’s own live data feed. Fortnite does not have one.</p>
      <Field label="Save from a controller" hint="Saves the short replay. Xbox pads, and others through Steam Input.">
        <select className="field !w-56" value={s.pad} onChange={(e) => update({ pad: e.target.value as typeof s.pad })}>
          <option value="off">Off</option>
          <option value="viewY">Hold View, press Y</option>
          <option value="viewRb">Hold View, press RB</option>
          <option value="sticks">Click both sticks</option>
        </select>
      </Field>
      <Toggle label="Recap after a game" hint="When a game closes, show what you saved so you can keep the best." on={s.recap} onChange={(recap) => update({ recap })} />
    </Card>
  )
}

/** Clips are kept for ever unless the user turns on tidying, and says yes to what it will do now. */
function Storage() {
  const s = useStore((x) => x.settings)!
  const update = useStore((x) => x.update)
  const clips = useStore((x) => x.clips) ?? []
  const [asking, setAsking] = useState<number | null>(null)
  const total = clips.reduce((sum, c) => sum + c.bytes, 0)

  // The same rule the recorder uses: oldest first, never the newest, starred or marked.
  const overBy = (cap: number) => {
    let left = total
    return clips.slice(1).reverse().filter((c) => {
      if (left <= cap * 2 ** 30 || !c.ours || c.meta.starred || (c.meta.markers.length && !c.meta.auto)) return false
      left -= c.bytes
      return true
    }).length
  }
  const limit = (capGb: number) => {
    const over = overBy(capGb)
    if (over) setAsking(capGb)
    else void update({ autoDelete: true, capGb })
  }

  return (
    <>
      <Field label="Your clips" hint="Clutch keeps every clip unless you turn on the setting below.">
        <span className="tabular-nums text-slate-400">{clips.length} · {gb(total)}</span>
      </Field>
      <Toggle label="Delete old clips automatically" hint="Off: nothing is ever removed for you." on={s.autoDelete}
        onChange={(on) => { setAsking(null); if (on) limit(s.capGb); else void update({ autoDelete: false }) }} />
      {s.autoDelete && (
        <Field label="When clips pass" hint="The oldest go to the Recycle Bin. Starred clips, ones you marked and exported files stay.">
          <NumberInput value={s.capGb} min={5} max={20000} suffix="GB" onChange={limit} />
        </Field>
      )}
      {asking !== null && (
        <div className="pop my-1.5 rounded-xl border border-amber-300/50 p-3" role="alert">
          <p>A {asking} GB limit means <b>{overBy(asking)} of your oldest clips</b> will move to the Recycle Bin after your next save.</p>
          <div className="mt-2 flex gap-2">
            <button type="button" className="btn btn-primary" onClick={() => setAsking(null)}>Keep my clips</button>
            <button type="button" className="btn" onClick={() => { void update({ autoDelete: true, capGb: asking }); setAsking(null) }}>Turn on anyway</button>
          </div>
        </div>
      )}
    </>
  )
}

export default function Settings() {
  const s = useStore((x) => x.settings)!
  const boot = useStore((x) => x.boot)!
  const caps = useStore((x) => x.caps)
  const update = useStore((x) => x.update)
  const toast = useStore((x) => x.toast)
  const [autostart, setAutostart] = useState(boot.autostart)
  const [running, setRunning] = useState<string[]>([])
  useEffect(() => void api.runningApps().then(setRunning).catch(() => {}), [])

  const found = (['nvenc', 'amf', 'qsv'] as const).filter((e) => caps?.[e])
  const names: Record<Encoder, string> = { auto: 'Auto', nvenc: 'NVENC', amf: 'AMF', qsv: 'QSV', x264: 'CPU' }
  const ramMb = Math.round(((s.bufferSecs + s.video.keyframeSecs + 1) * (s.video.rateMode === 'cqp' ? Math.max(50, s.video.mbps) : s.video.mbps) * 1.3) / 8 + s.bufferSecs * 0.55)
  // One combination does one thing: choosing a used one takes it from the other action.
  const bind = (key: keyof Hotkeys, v: string) => {
    const hotkeys = { ...s.hotkeys }
    for (const other of Object.keys(hotkeys) as (keyof Hotkeys)[]) {
      if (v && other !== key && hotkeys[other] === v) {
        hotkeys[other] = ''
        toast(`${v} was taken off “${NAMES[other]}”`)
      }
    }
    void update({ hotkeys: { ...hotkeys, [key]: v } })
  }
  const hotkey = (key: keyof Hotkeys) => <Field label={NAMES[key]}><HotkeyBox value={s.hotkeys[key]} onChange={(v) => bind(key, v)} /></Field>

  return (
    <div className="h-full space-y-3 overflow-y-auto pr-1">
      <PageHead title="Recorder" accent="Settings" text="Changes apply straight away." />
      <div className="stagger grid items-start gap-3 lg:grid-cols-2">
        <Card title="Video, for games without a profile">
          <VideoFields video={s.video} onChange={(video) => update({ video })} />
          <Field label="Encoder" hint={caps && !found.length ? 'No hardware encoder was found, so the processor will be used. This costs frame rate.' : `Found: ${found.map((e) => names[e]).join(', ') || '…'}`}>
            <Segmented value={s.encoder} onChange={(encoder) => update({ encoder })} options={(['auto', 'nvenc', 'amf', 'qsv', 'x264'] as const).map((e) => ({ value: e, label: names[e], disabled: e !== 'auto' && e !== 'x264' && !caps?.[e] }))} />
          </Field>
        </Card>

        <Card title="Replay buffer and hotkeys">
          <Field label="Keep the last"><Segmented value={s.bufferSecs} onChange={(bufferSecs) => update({ bufferSecs, shortSecs: Math.min(s.shortSecs, bufferSecs), longSecs: Math.min(s.longSecs, bufferSecs) })} options={LENGTHS.map((v) => ({ value: v, label: label(v) }))} /></Field>
          <Field label="Buffer lives in" hint={s.bufferMode === 'ram' ? `About ${ramMb} MB of memory while a game runs. No drive wear.` : 'Small files on your drive, which leaves memory to the game.'}>
            <Segmented value={s.bufferMode} onChange={(bufferMode) => update({ bufferMode })} options={[{ value: 'ram', label: 'RAM' }, { value: 'disk', label: 'SSD cache' }]} />
          </Field>
          <Field label="Short replay saves"><NumberInput value={s.shortSecs} min={5} max={s.bufferSecs} suffix="seconds" onChange={(shortSecs) => update({ shortSecs })} /></Field>
          <Field label="Long replay saves"><NumberInput value={s.longSecs} min={5} max={s.bufferSecs} suffix="seconds" onChange={(longSecs) => update({ longSecs })} /></Field>
          {hotkey('short')}
          {hotkey('long')}
          {hotkey('record')}
          {hotkey('marker')}
          {boot.hotkeyProblems.length > 0 && <p className="text-[12px] text-amber-300">Already used by another program: {boot.hotkeyProblems.join(', ')}. The NVIDIA overlay often owns Alt+F9 and Alt+F10.</p>}
          <Toggle label="Sounds" hint="A chime when a clip saves, and a low tone when something fails." on={s.chime} onChange={(chime) => update({ chime })} />
          <Toggle label="In-game notices" hint="Small corner popups for saves and problems. Exclusive fullscreen games can hide them." on={s.popup} onChange={(popup) => update({ popup })} />
          <Toggle label="Copy Discord exports" hint="Press Ctrl+V in a chat to send one." on={s.copyDiscord} onChange={(copyDiscord) => update({ copyDiscord })} />
        </Card>

        <Automatic />

        <Matrix />

        <Card title="When to record">
          <Toggle label="Record desktop" hint="Keep buffering when no game is in front." on={s.recordDesktop} onChange={(recordDesktop) => update({ recordDesktop })} />
          <Toggle label="Pause on battery" on={s.pauseOnBattery} onChange={(pauseOnBattery) => update({ pauseOnBattery })} />
          <Toggle label="Pause while an editor renders" hint="Premiere Pro, After Effects, Resolve, Blender, CapCut." on={s.pauseWhileEditing} onChange={(pauseWhileEditing) => update({ pauseWhileEditing })} />
          <Toggle label="Pause on protected windows" hint="These would record as a black picture." on={s.pauseProtected} onChange={(pauseProtected) => update({ pauseProtected })} />
          <div className="py-1.5">
            <div className="mb-1">Always treat as games</div>
            <AppList items={s.games} running={running} placeholder="windowed-game.exe" onChange={(games) => update({ games })} />
          </div>
        </Card>

        <Card title="Storage and startup">
          <Field label="Clip folder" hint={s.folder}>
            <button className="btn" onClick={async () => { const folder = await api.chooseFolder(); if (folder) await update({ folder }) }}>Change…</button>
          </Field>
          <Storage />
          <Toggle label="Start with Windows" hint="Starts in the tray without loading this window." on={autostart}
            onChange={(on) => api.setAutostart(on).then(() => setAutostart(on)).catch(toast)} />
          <Field label="Picture and sound check"><button className="btn" onClick={() => update({ setupDone: false })}>Run again</button></Field>
          <p className="pt-2 text-[12px] text-slate-500">Clutch {boot.version}</p>
        </Card>

        <BenchmarkCard />
      </div>
    </div>
  )
}
