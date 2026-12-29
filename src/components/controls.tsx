import { useLayoutEffect, useRef, useState, type ReactNode } from 'react'

export function Toggle({ on, onChange, label, hint }: { on: boolean; onChange: (on: boolean) => void; label: string; hint?: string }) {
  return (
    <label className="flex cursor-pointer items-center justify-between gap-4 py-1.5">
      <span>
        <span className="block">{label}</span>
        {hint && <span className="block text-[12px] text-slate-500">{hint}</span>}
      </span>
      <button type="button" role="switch" aria-checked={on} aria-label={label} onClick={() => onChange(!on)}
        className={`relative h-6 w-11 shrink-0 cursor-pointer rounded-full transition-colors duration-300 ${on ? 'bg-sky-500' : 'bg-slate-500/40'}`}>
        <span className={`slide absolute left-0.5 top-0.5 size-5 rounded-full bg-[#fff] shadow ${on ? 'translate-x-5' : ''}`} />
      </button>
    </label>
  )
}

/** A row of choices with a pill that slides to the chosen one. */
export function Segmented<T extends string | number>({ value, options, onChange, quiet }: { value: T; options: { value: T; label: ReactNode; disabled?: boolean }[]; onChange: (v: T) => void; quiet?: boolean }) {
  const box = useRef<HTMLDivElement>(null)
  const [pill, setPill] = useState<{ x: number; y: number; w: number; h: number } | null>(null)
  useLayoutEffect(() => {
    const measure = () => {
      const chosen = box.current?.querySelector<HTMLElement>('[aria-pressed="true"]')
      setPill(chosen ? { x: chosen.offsetLeft, y: chosen.offsetTop, w: chosen.offsetWidth, h: chosen.offsetHeight } : null)
    }
    measure()
    const watch = new ResizeObserver(measure)
    watch.observe(box.current!)
    return () => watch.disconnect()
  }, [value, options.length])
  return (
    <div ref={box} className="relative inline-flex flex-wrap rounded-xl border border-white/10 bg-black/20 p-[3px]">
      {pill && <span className={`slide absolute left-0 top-0 rounded-[9px] ${quiet ? 'bg-white/12' : 'accent-fill'}`} style={{ width: pill.w, height: pill.h, transform: `translate(${pill.x}px, ${pill.y}px)` }} />}
      {options.map((o) => (
        <button key={o.value} type="button" disabled={o.disabled} aria-pressed={o.value === value} onClick={() => onChange(o.value)}
          className={`relative cursor-pointer rounded-[9px] px-3 py-1 whitespace-nowrap transition-colors disabled:cursor-default disabled:opacity-35 ${o.value === value ? (quiet ? 'font-semibold' : 'font-semibold text-[#fff]') : 'text-slate-400'}`}>
          {o.label}
        </button>
      ))}
    </div>
  )
}

export function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 py-1.5">
      <span>
        <span className="block">{label}</span>
        {hint && <span className="block max-w-xs text-[12px] text-slate-500">{hint}</span>}
      </span>
      {children}
    </div>
  )
}

export function Card({ title, icon, aside, children }: { title: string; icon?: ReactNode; aside?: ReactNode; children: ReactNode }) {
  return (
    <section className="glass rounded-2xl p-4">
      <div className="mb-3 flex items-center justify-between gap-3">
        <h2 className="flex items-center gap-2 text-sm font-semibold">{icon}{title}</h2>
        {aside}
      </div>
      {children}
    </section>
  )
}

/** A number box that saves when you leave it, not on every keystroke. */
export function NumberInput({ value, min, max, onChange, suffix }: { value: number; min: number; max: number; onChange: (v: number) => void; suffix?: string }) {
  const [text, setText] = useState<string | null>(null)
  const commit = () => {
    const n = Number(text)
    if (text !== null && text.trim() && Number.isFinite(n)) onChange(Math.round(Math.min(max, Math.max(min, n))))
    setText(null)
  }
  return (
    <span className="flex items-center gap-1.5">
      <input className="field !w-20 text-right" inputMode="numeric" value={text ?? value} onChange={(e) => setText(e.target.value)} onBlur={commit} onKeyDown={(e) => e.key === 'Enter' && commit()} />
      {suffix && <span className="text-slate-500">{suffix}</span>}
    </span>
  )
}

/** A list of program names, such as "Discord.exe". */
export function AppList({ items, onChange, running, placeholder, addOnly }: { items: string[]; onChange: (v: string[]) => void; running: string[]; placeholder: string; addOnly?: boolean }) {
  const [text, setText] = useState('')
  const add = (name: string) => {
    let exe = name.trim()
    if (!exe) return
    if (!exe.toLowerCase().endsWith('.exe')) exe += '.exe'
    if (!items.some((i) => i.toLowerCase() === exe.toLowerCase())) onChange([...items, exe])
    setText('')
  }
  const list = `apps-${placeholder.replace(/\W/g, '')}`
  return (
    <div className="space-y-2">
      <div className="flex flex-wrap gap-1.5">
        {items.map((i) => (
          <button key={i} type="button" className="btn pop !py-0.5" title="Remove" onClick={() => onChange(items.filter((x) => x !== i))}>{i} <span className="text-slate-500">×</span></button>
        ))}
        {!items.length && !addOnly && <span className="text-slate-500">None</span>}
      </div>
      <form className="flex gap-2" onSubmit={(e) => { e.preventDefault(); add(text) }}>
        <input className="field" list={list} value={text} placeholder={placeholder} onChange={(e) => setText(e.target.value)} />
        <datalist id={list}>{running.map((r) => <option key={r} value={r} />)}</datalist>
        <button className="btn" type="submit">Add</button>
      </form>
    </div>
  )
}
