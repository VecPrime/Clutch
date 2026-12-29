import { useEffect, useRef, useState } from 'react'
import { api } from '../lib/api'

interface Props {
  path: string
  duration: number
  time: number
  range: [number, number]
  markers: number[]
  onSeek: (t: number) => void
  onRange: (r: [number, number]) => void
}

/** One strip of frames to scrub, with a handle at each end of the part to keep. */
export default function Timeline({ path, duration, time, range, markers, onSeek, onRange }: Props) {
  const box = useRef<HTMLDivElement>(null)
  const drag = useRef<'seek' | 0 | 1 | null>(null)
  const [strip, setStrip] = useState<string | null>(null)
  useEffect(() => {
    let stale = false
    setStrip(null)
    api.filmstrip(path).then((p) => !stale && setStrip(api.fileUrl(p))).catch(() => {})
    return () => { stale = true }
  }, [path])

  const percent = (t: number) => `${duration ? Math.min(100, Math.max(0, (t / duration) * 100)) : 0}%`
  const move = (e: React.PointerEvent) => {
    if (drag.current === null || !duration) return
    const r = box.current!.getBoundingClientRect()
    const t = Math.min(duration, Math.max(0, ((e.clientX - r.left) / r.width) * duration))
    if (drag.current === 'seek') return onSeek(t)
    const next: [number, number] = drag.current === 0 ? [Math.max(0, Math.min(t, range[1] - 0.2)), range[1]] : [range[0], Math.min(duration, Math.max(t, range[0] + 0.2))]
    onRange(next)
    onSeek(next[drag.current])
  }
  const start = (what: 'seek' | 0 | 1) => (e: React.PointerEvent) => {
    e.stopPropagation()
    drag.current = what
    box.current!.setPointerCapture(e.pointerId)
    if (what === 'seek') move(e)
  }
  const nudge = (side: 0 | 1) => (e: React.KeyboardEvent) => {
    const step = e.key === 'ArrowLeft' ? -0.1 : e.key === 'ArrowRight' ? 0.1 : 0
    if (!step) return
    e.preventDefault()
    e.stopPropagation()
    onRange(side === 0 ? [Math.max(0, Math.min(range[0] + step, range[1] - 0.2)), range[1]] : [range[0], Math.min(duration, Math.max(range[1] + step, range[0] + 0.2))])
  }
  return (
    <div className="px-2.5">
      <div ref={box} className="relative h-14 cursor-pointer touch-none" onPointerDown={start('seek')} onPointerMove={move} onPointerUp={() => (drag.current = null)} onPointerCancel={() => (drag.current = null)}>
        <div className="absolute inset-0 overflow-hidden rounded-lg bg-black/40">
          {strip ? <img src={strip} alt="" draggable={false} className="fade-in h-full w-full object-fill" /> : <div className="shimmer h-full w-full" />}
          <div className="absolute inset-y-0 left-0 bg-[#000]/65" style={{ width: percent(range[0]) }} />
          <div className="absolute inset-y-0 right-0 bg-[#000]/65" style={{ left: percent(range[1]) }} />
        </div>
        <div className="pointer-events-none absolute inset-y-0 border-y-2 border-sky-400" style={{ left: percent(range[0]), right: `calc(100% - ${percent(range[1])})` }} />
        {([0, 1] as const).map((side) => (
          <div key={side} role="slider" tabIndex={0} aria-label={side ? 'Out point' : 'In point'} aria-valuemin={0} aria-valuemax={duration} aria-valuenow={range[side]}
            onPointerDown={start(side)} onKeyDown={nudge(side)}
            className={`absolute inset-y-0 w-2.5 cursor-ew-resize bg-sky-400 shadow-[0_0_10px_var(--color-sky-400)] ${side ? 'rounded-r-md' : '-translate-x-full rounded-l-md'}`} style={{ left: percent(range[side]) }} />
        ))}
        {markers.map((m) => <button key={m} aria-label={`Marker at ${m.toFixed(1)} seconds`} onPointerDown={(e) => e.stopPropagation()} onClick={() => onSeek(m)} className="absolute -top-1.5 h-3.5 w-2 -translate-x-1/2 cursor-pointer rounded-sm bg-amber-300" style={{ left: percent(m) }} />)}
        <div className="pointer-events-none absolute -inset-y-1 w-0.5 bg-[#fff] shadow" style={{ left: percent(time) }} />
      </div>
    </div>
  )
}
