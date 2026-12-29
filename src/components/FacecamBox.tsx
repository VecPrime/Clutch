import { useLayoutEffect, useRef, useState } from 'react'
import type { Area } from '../lib/types'

/** A box over the video: drag it onto your camera, drag its corner to size it. */
export default function FacecamBox({ aspect, value, onChange }: { aspect: number; value: Area; onChange: (a: Area) => void }) {
  const outer = useRef<HTMLDivElement>(null)
  const inner = useRef<HTMLDivElement>(null)
  const from = useRef<{ x: number; y: number; area: Area; size: boolean } | null>(null)
  const [fit, setFit] = useState({ left: 0, top: 0, width: 0, height: 0 })
  // Where the picture actually sits inside the letterboxed player.
  useLayoutEffect(() => {
    const measure = () => {
      const { clientWidth: w, clientHeight: h } = outer.current!
      const width = Math.min(w, h * aspect), height = width / aspect
      setFit({ left: (w - width) / 2, top: (h - height) / 2, width, height })
    }
    measure()
    const watch = new ResizeObserver(measure)
    watch.observe(outer.current!)
    return () => watch.disconnect()
  }, [aspect])

  const start = (size: boolean) => (e: React.PointerEvent) => {
    e.stopPropagation()
    from.current = { x: e.clientX, y: e.clientY, area: value, size }
    inner.current!.setPointerCapture(e.pointerId)
  }
  const move = (e: React.PointerEvent) => {
    const f = from.current
    if (!f || !fit.width) return
    const dx = (e.clientX - f.x) / fit.width, dy = (e.clientY - f.y) / fit.height
    const clamp = (v: number, low: number, high: number) => Math.min(high, Math.max(low, v))
    onChange(f.size
      ? { ...f.area, w: clamp(f.area.w + dx, 0.08, 1 - f.area.x), h: clamp(f.area.h + dy, 0.08, 1 - f.area.y) }
      : { ...f.area, x: clamp(f.area.x + dx, 0, 1 - f.area.w), y: clamp(f.area.y + dy, 0, 1 - f.area.h) })
  }
  return (
    <div ref={outer} className="pointer-events-none absolute inset-0">
      <div className="absolute" style={fit}>
        <div ref={inner} aria-label="Facecam area" className="pop pointer-events-auto absolute cursor-move touch-none rounded-md border-2 border-sky-400 bg-sky-400/10"
          style={{ left: `${value.x * 100}%`, top: `${value.y * 100}%`, width: `${value.w * 100}%`, height: `${value.h * 100}%` }}
          onPointerDown={start(false)} onPointerMove={move} onPointerUp={() => (from.current = null)}>
          <span className="tag absolute left-1 top-1">Facecam</span>
          <span onPointerDown={start(true)} className="absolute -bottom-2 -right-2 size-4 cursor-nwse-resize rounded-sm bg-sky-400" />
        </div>
      </div>
    </div>
  )
}
