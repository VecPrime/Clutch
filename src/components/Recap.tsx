import { Film, Star, Trash2 } from 'lucide-react'
import { api } from '../lib/api'
import { useStore } from '../lib/store'
import { Picture, title } from '../views/Library'

/** After a game closes: keep the good ones while you still remember them. */
export default function Recap() {
  const recap = useStore((s) => s.recap)
  const all = useStore((s) => s.clips)
  if (!recap) return null
  const { set, toast, refreshClips, openClip } = useStore.getState()
  const clips = (all ?? []).filter((c) => recap.paths.includes(c.path)).reverse()
  const close = () => set({ recap: null })
  const run = (work: Promise<unknown>) => work.then(refreshClips).catch(toast)

  return (
    <div className="fade-in fixed inset-0 z-40 flex items-center justify-center bg-[#000]/70 p-5" role="dialog" aria-modal="true" aria-label="Session recap">
      <div className="glass solid pop flex max-h-full w-full max-w-3xl flex-col gap-3 rounded-2xl p-4">
        <div>
          <h2 className="text-lg font-bold">Your <span className="text-sky-300">{recap.game}</span> session</h2>
          <p className="text-slate-400">{clips.length ? `${clips.length} clip${clips.length === 1 ? '' : 's'}. Star the keepers and bin the rest.` : 'All cleared.'}</p>
        </div>
        <ul className="grid min-h-0 flex-1 grid-cols-[repeat(auto-fill,minmax(210px,1fr))] gap-3 overflow-y-auto pr-1">
          {clips.map((c) => (
            <li key={c.path} className={`rounded-xl border p-2 ${c.meta.starred ? 'border-amber-300' : 'border-white/10'}`}>
              <button className="block w-full cursor-pointer" aria-label={`Open ${c.name}`} onClick={() => { close(); openClip(c) }}><Picture clip={c} /></button>
              <div className="mt-2 flex items-center gap-1">
                <span className="min-w-0 flex-1 truncate">{title(c.name)}</span>
                <button className="btn !p-1.5" aria-label={c.meta.starred ? 'Unstar' : 'Star'} aria-pressed={c.meta.starred} onClick={() => run(api.setStarred(c.path, !c.meta.starred))}><Star className={`size-4 ${c.meta.starred ? 'fill-amber-300 text-amber-300' : ''}`} /></button>
                <button className="btn !p-1.5" aria-label="Move to Recycle Bin" title="Move to Recycle Bin" onClick={() => run(api.deleteClip(c.path))}><Trash2 className="size-4" /></button>
              </div>
            </li>
          ))}
        </ul>
        <div className="flex justify-end gap-2">
          {clips.length > 1 && clips.length <= 30 && <button className="btn" onClick={() => { close(); set({ montage: clips }) }}><Film className="size-4" /> Make montage</button>}
          <button className="btn btn-primary" onClick={close}>Done</button>
        </div>
      </div>
    </div>
  )
}
