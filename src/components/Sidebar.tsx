import { Clapperboard, Library, Palette, Settings2, SlidersHorizontal } from 'lucide-react'
import { useStore, type Tab } from '../lib/store'

export const PAGES: { value: Tab; icon: typeof Library; label: string; group: string }[] = [
  { value: 'library', icon: Library, label: 'Library', group: 'Clips' },
  { value: 'trimmer', icon: Clapperboard, label: 'Trimmer', group: 'Clips' },
  { value: 'profiles', icon: SlidersHorizontal, label: 'Game Profiles', group: 'Setup' },
  { value: 'settings', icon: Settings2, label: 'Settings', group: 'Setup' },
  { value: 'appearance', icon: Palette, label: 'Appearance', group: 'Setup' },
]

export default function Sidebar() {
  const tab = useStore((s) => s.tab)
  const set = useStore((s) => s.set)
  const clips = useStore((s) => s.clips?.length ?? 0)
  const version = useStore((s) => s.boot?.version)
  return (
    <aside className="side enter-left flex w-[212px] shrink-0 flex-col px-3 py-3 max-[900px]:w-[64px]">
      <div data-tauri-drag-region className="mb-4 flex items-center gap-2.5 px-1 text-sm font-semibold">
        <span className="grid size-8 place-items-center rounded-lg bg-gradient-to-br from-sky-300 to-sky-500 text-[15px] font-extrabold text-[#16210a] shadow-[0_0_16px_color-mix(in_oklab,var(--color-sky-400)_45%,transparent)]">C</span>
        <span data-tauri-drag-region className="max-[900px]:hidden">Clutch</span>
      </div>
      <nav className="flex-1">
        {PAGES.map((p, i) => (
          <div key={p.value}>
            {PAGES[i - 1]?.group !== p.group && <div className="px-1 pb-1.5 pt-3 text-[12px] text-slate-500 max-[900px]:invisible">{p.group}</div>}
            <button className="nav mb-0.5" aria-current={tab === p.value ? 'page' : undefined} aria-label={p.label} title={p.label} onClick={() => set({ tab: p.value })}>
              <p.icon className="size-[18px] shrink-0" strokeWidth={1.7} />
              <span className="max-[900px]:hidden">{p.label}</span>
              {p.value === 'library' && clips > 0 && <span className="ml-auto rounded-[5px] bg-white/10 px-1.5 text-[10px] text-slate-400 max-[900px]:hidden">{clips}</span>}
            </button>
          </div>
        ))}
      </nav>
      {version && <div className="px-1 text-[11px] text-slate-500 max-[900px]:hidden">Version {version}</div>}
    </aside>
  )
}
