import type { ReactNode } from 'react'

/** A page title with one word in the accent colour. */
export default function PageHead({ title, accent, text, children }: { title: string; accent: string; text: string; children?: ReactNode }) {
  return (
    <div className="flex shrink-0 flex-wrap items-end justify-between gap-3">
      <div>
        <h1 className="text-[22px] font-bold tracking-tight">{title} <span className="text-sky-300">{accent}</span></h1>
        <p className="text-slate-400">{text}</p>
      </div>
      <div className="flex flex-wrap items-center gap-2">{children}</div>
    </div>
  )
}
