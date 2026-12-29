import { useEffect, useState } from 'react'
import { useStore } from '../lib/store'

/** Stays exactly as long as the recorder takes to answer, then cross-fades away. */
export default function Splash() {
  const booted = useStore((s) => s.boot !== null)
  const ready = useStore((s) => s.boot !== null && s.caps !== null && s.clips !== null)
  const [late, setLate] = useState(false)
  const [gone, setGone] = useState(false)
  const leaving = ready || late

  useEffect(() => {
    // A graphics driver that never answers must not lock anyone out.
    const t = setTimeout(() => setLate(true), 12000)
    return () => clearTimeout(t)
  }, [])
  useEffect(() => {
    if (!leaving) return
    const t = setTimeout(() => setGone(true), 450)
    return () => clearTimeout(t)
  }, [leaving])

  if (gone) return null
  return (
    <div data-tauri-drag-region className={`fixed inset-0 z-[60] flex flex-col items-center justify-center gap-4 transition-[opacity,transform] duration-400 ${leaving ? 'pointer-events-none scale-105 opacity-0' : ''}`} style={{ background: 'var(--bg)' }}>
      <div className="relative">
        <span className="pulse-ring absolute inset-0 rounded-full border-2 border-sky-400" />
        <svg viewBox="0 0 100 100" className="breathe size-28" fill="none" strokeLinecap="round" strokeLinejoin="round">
          <defs>
            <linearGradient id="gc" x1="0" y1="0" x2="1" y2="1">
              <stop offset="0" style={{ stopColor: 'var(--color-sky-400)' }} />
              <stop offset="1" style={{ stopColor: 'var(--color-violet-500)' }} />
            </linearGradient>
          </defs>
          <path className="draw" d="M50 18a32 32 0 1 1-30 21" stroke="url(#gc)" strokeWidth="7" pathLength={1} />
          <path className="draw delay" d="M44 38 L66 50 L44 62 Z" stroke="url(#gc)" strokeWidth="6" pathLength={1} />
        </svg>
      </div>
      <div className="rise text-2xl font-semibold tracking-tight">Clutch</div>
      <div className="rise text-slate-400" role="status">{ready ? 'Ready' : booted ? 'Detecting GPU encoder…' : 'Starting capture daemon…'}</div>
      <div className="h-1 w-44 overflow-hidden rounded-full bg-white/10">
        <div className="loading-bar h-full w-1/3 rounded-full bg-gradient-to-r from-sky-400 to-violet-500" />
      </div>
    </div>
  )
}
