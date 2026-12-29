import { useEffect, useRef, useState } from 'react'
import { ArrowDown, ArrowUp, Film, X } from 'lucide-react'
import { api } from '../lib/api'
import { useStore } from '../lib/store'
import type { Clip } from '../lib/types'
import { clock, title } from '../views/Library'
import { Segmented } from './controls'

interface Item { clip: Clip; start: number; end: number; length: number }
type Shape = 'wide' | 'blur' | 'crop'

/** A marked clip starts just before its first moment and ends just after its last. */
function item(clip: Clip): Item {
  const { duration: length, markers } = clip.meta
  if (!markers.length || !length) return { clip, start: 0, end: length, length }
  return { clip, start: Math.max(0, Math.min(...markers) - 8), end: Math.min(length, Math.max(...markers) + 4), length }
}

export default function Montage() {
  const clips = useStore((s) => s.montage)
  return clips ? <Editor clips={clips} /> : null
}

function Editor({ clips }: { clips: Clip[] }) {
  const [items, setItems] = useState(() => clips.map(item))
  const [at, setAt] = useState(0)
  const [shape, setShape] = useState<Shape>('wide')
  const [busy, setBusy] = useState(false)
  const video = useRef<HTMLVideoElement>(null)
  const { set, toast } = useStore.getState()
  const current = items[Math.min(at, items.length - 1)]
  const total = items.reduce((n, i) => n + Math.max(0, i.end - i.start), 0)

  const patch = (next: Partial<Item>) => setItems((list) => list.map((i) => (i.clip.path === current.clip.path ? { ...i, ...next } : i)))
  const seek = (to: number) => {
    if (video.current) video.current.currentTime = to
  }
  const move = (from: number, by: number) => {
    const next = [...items]
    next.splice(from + by, 0, ...next.splice(from, 1))
    setItems(next)
    setAt(from + by)
  }
  const remove = (index: number) => {
    setItems(items.filter((_, i) => i !== index))
    setAt(Math.max(0, at - (index <= at ? 1 : 0)))
  }

  useEffect(() => {
    const close = (e: KeyboardEvent) => e.key === 'Escape' && !busy && set({ montage: null })
    window.addEventListener('keydown', close)
    return () => window.removeEventListener('keydown', close)
  }, [busy, set])

  const make = async () => {
    setBusy(true)
    try {
      await api.montage(items.map((i) => ({ path: i.clip.path, start: i.start, end: i.end || 1e9 })), shape === 'wide' ? null : shape)
      toast('Montage saved to your Library')
      set({ montage: null })
    } catch (e) {
      toast(e)
      setBusy(false)
    }
  }

  const slider = (name: 'start' | 'end') => (
    <label className="flex items-center gap-2 text-[12px]">
      <span className="w-9 text-slate-400">{name === 'start' ? 'Start' : 'End'}</span>
      <input type="range" className="min-w-0 flex-1" min={0} max={current.length || 1} step={0.1} value={current[name]}
        onChange={(e) => {
          const v = +e.target.value
          const next = name === 'start' ? Math.min(v, current.end - 0.5) : Math.max(v, current.start + 0.5)
          patch({ [name]: Math.max(0, next) })
          seek(next)
        }} />
      <span className="w-10 text-right tabular-nums">{clock(current[name])}</span>
    </label>
  )

  return (
    <div className="fade-in fixed inset-0 z-40 flex items-center justify-center bg-[#000]/70 p-5" role="dialog" aria-modal="true" aria-label="Make a montage">
      <div className="glass solid pop flex max-h-full w-full max-w-4xl flex-col gap-3 rounded-2xl p-4">
        <div className="flex items-center gap-3">
          <h2 className="flex-1 text-lg font-bold">Make a <span className="text-sky-300">montage</span></h2>
          <span className="tabular-nums text-slate-400">{items.length} clips · {clock(total)}</span>
        </div>
        <div className="grid min-h-0 flex-1 gap-3 md:grid-cols-[1fr_300px]">
          <div className="min-h-0 space-y-2">
            {current && <>
              <video key={current.clip.path} ref={video} controls className="aspect-video w-full rounded-xl bg-[#000]" src={api.fileUrl(current.clip.path)}
                onLoadedMetadata={(e) => {
                  const length = e.currentTarget.duration
                  if (!current.length && Number.isFinite(length)) patch({ length, end: length })
                  seek(current.start)
                }}
                onTimeUpdate={(e) => {
                  if (!e.currentTarget.paused && current.end && e.currentTarget.currentTime >= current.end) e.currentTarget.pause()
                }} />
              {slider('start')}
              {slider('end')}
            </>}
          </div>
          <ol className="max-h-[50vh] min-h-0 space-y-1.5 overflow-y-auto pr-1">
            {items.map((i, index) => (
              <li key={i.clip.path} className={`flex items-center gap-1 rounded-xl border p-2 ${index === at ? 'border-sky-400' : 'border-white/10'}`}>
                <button className="min-w-0 flex-1 cursor-pointer text-left" onClick={() => setAt(index)}>
                  <span className="block truncate font-semibold">{index + 1}. {i.clip.game}</span>
                  <span className="block truncate text-[11px] text-slate-500">{title(i.clip.name)} · {clock(i.end - i.start)}</span>
                </button>
                <button className="btn !p-1.5" aria-label="Move earlier" disabled={busy || index === 0} onClick={() => move(index, -1)}><ArrowUp className="size-3.5" /></button>
                <button className="btn !p-1.5" aria-label="Move later" disabled={busy || index === items.length - 1} onClick={() => move(index, 1)}><ArrowDown className="size-3.5" /></button>
                <button className="btn !p-1.5" aria-label="Leave out" disabled={busy} onClick={() => remove(index)}><X className="size-3.5" /></button>
              </li>
            ))}
          </ol>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Segmented value={shape} onChange={setShape} options={[{ value: 'wide', label: '16:9' }, { value: 'blur', label: '9:16 blurred' }, { value: 'crop', label: '9:16 cropped' }]} />
          <span className="flex-1 text-[12px] text-slate-500">{busy ? 'This can take a few minutes. It runs behind your game.' : 'All sound tracks are mixed together.'}</span>
          <button className="btn" disabled={busy} onClick={() => set({ montage: null })}>Cancel</button>
          <button className="btn btn-primary" disabled={busy || items.length < 2} onClick={make}><Film className="size-4" /> {busy ? 'Making…' : 'Make video'}</button>
        </div>
      </div>
    </div>
  )
}
