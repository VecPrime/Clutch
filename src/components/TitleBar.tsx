import { ChevronRight, Minus, Square, X } from 'lucide-react'
import { api } from '../lib/api'
import { useStore } from '../lib/store'
import { PAGES } from './Sidebar'

export default function TitleBar() {
  const tab = useStore((s) => s.tab)
  const page = PAGES.find((p) => p.value === tab)!
  const window = api.window()
  return (
    <header data-tauri-drag-region className="enter-top flex h-12 shrink-0 items-center gap-3 border-b border-white/[0.06] px-5">
      <page.icon className="size-4 text-slate-500" />
      <ChevronRight className="size-3.5 text-slate-500" />
      <span data-tauri-drag-region className="flex-1">{page.label}</span>
      <span className="-mr-3 flex gap-1">
        <button className="btn !border-0 !bg-none !px-2 !shadow-none" aria-label="Minimise to tray" title="Minimise to tray" onClick={() => void window?.minimize()}><Minus className="size-4" /></button>
        <button className="btn !border-0 !bg-none !px-2 !shadow-none" aria-label="Maximise" onClick={() => void window?.toggleMaximize()}><Square className="size-3.5" /></button>
        <button className="btn !px-2" aria-label="Close to tray" title="Close to tray; recording carries on" onClick={() => void window?.close()}><X className="size-4" /></button>
      </span>
    </header>
  )
}
