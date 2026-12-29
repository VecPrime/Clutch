import { Bookmark, Circle, Pause, Play, Square } from 'lucide-react'
import { api } from '../lib/api'
import { useStore } from '../lib/store'

const length = (s: number) => (s < 60 ? `${s}s` : `${Math.floor(s / 60)}m${s % 60 ? ` ${s % 60}s` : ''}`)

export default function StatusBar() {
  const status = useStore((s) => s.status)
  const settings = useStore((s) => s.settings)
  if (!status || !settings) return null
  const colour = status.manual ? 'bg-rose-500' : status.recording ? 'bg-emerald-400' : 'bg-amber-400'
  return (
    <footer className="glass dots enter-bottom flex shrink-0 flex-wrap items-center gap-3 rounded-2xl px-4 py-2.5 [&>*]:relative [&>*]:z-10">
      <span className={`size-2.5 rounded-full ${colour} ${status.recording ? 'live' : ''}`} />
      <span className="min-w-0 flex-1">
        <span className="block truncate font-semibold">
          {status.manual ? 'Recording' : status.recording ? 'Replay ready' : 'Paused'}{status.game && ` · ${status.game}`}
        </span>
        <span className="block truncate text-[12px] text-slate-500">
          {status.bufferedSecs > 0 ? `${length(status.bufferedSecs)} held` : 'Nothing held yet'}
          {status.recording ? ` · ${status.encoder}` : ` · ${status.detail}`}
        </span>
      </span>
      <button className="btn" title={status.pausedByUser ? 'Resume' : 'Pause'} aria-label={status.pausedByUser ? 'Resume' : 'Pause'} onClick={() => api.action('pause')}>
        {status.pausedByUser ? <Play className="size-4" /> : <Pause className="size-4" />}
      </button>
      <button className="btn" disabled={!status.recording} title={settings.hotkeys.marker} onClick={() => api.action('marker')}><Bookmark className="size-4" /> Marker</button>
      <button className="btn" disabled={!status.recording && !status.manual} title={settings.hotkeys.record} onClick={() => api.action('record')}>
        {status.manual ? <><Square className="size-3.5 text-rose-400" /> Stop</> : <><Circle className="size-3.5 text-rose-400" /> Record</>}
      </button>
      <button className="btn" disabled={!status.bufferedSecs} title={settings.hotkeys.short} onClick={() => api.action('short')}>Save {length(settings.shortSecs)}</button>
      <button className="btn btn-primary" disabled={!status.bufferedSecs} title={settings.hotkeys.long} onClick={() => api.action('long')}>Save {length(settings.longSecs)}</button>
    </footer>
  )
}
