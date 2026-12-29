import { useEffect, useMemo, useRef, useState } from 'react'
import { Bookmark, Check, Copy, FolderOpen, Film, ListChecks, Pencil, Star, Trash2 } from 'lucide-react'
import PageHead from '../components/PageHead'
import { api } from '../lib/api'
import { useStore } from '../lib/store'
import type { Clip } from '../lib/types'

export const clock = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`
const size = (b: number) => (b > 1e9 ? `${(b / 2 ** 30).toFixed(1)} GB` : `${Math.max(1, Math.round(b / 2 ** 20))} MB`)

// Pictures are made two at a time, so scrolling never starts dozens of decoders.
let active = 0
const waiting: (() => void)[] = []
async function turn<T>(work: () => Promise<T>): Promise<T> {
  if (active >= 2) await new Promise<void>((go) => waiting.push(go))
  else active++
  try {
    return await work()
  } finally {
    const next = waiting.shift()
    if (next) next()
    else active--
  }
}

/** Asks for the picture only once the card is on screen. */
export function Picture({ clip }: { clip: Clip }) {
  const box = useRef<HTMLDivElement>(null)
  const [url, setUrl] = useState<string | null>(null)
  const [loaded, setLoaded] = useState(false)
  const [failed, setFailed] = useState(false)
  useEffect(() => {
    let gone = false
    const watch = new IntersectionObserver((entries) => {
      if (!entries.some((e) => e.isIntersecting)) return
      watch.disconnect()
      void turn(async () => {
        if (gone) return
        try {
          const path = await api.cardPicture(clip.path)
          if (!gone) setUrl(api.fileUrl(path))
        } catch {
          if (!gone) setFailed(true)
        }
      })
    }, { rootMargin: '200px' })
    watch.observe(box.current!)
    return () => {
      gone = true
      watch.disconnect()
    }
  }, [clip.path, clip.modified])
  return (
    <div ref={box} className="relative aspect-video overflow-hidden rounded-xl bg-black/30">
      {!loaded && !failed && <div className="shimmer absolute inset-0 bg-white/5" />}
      {failed && <div className="absolute inset-0 flex items-center justify-center text-slate-500">No preview</div>}
      {url && <img src={url} alt="" onLoad={() => setLoaded(true)} onError={() => setFailed(true)} className={`h-full w-full object-cover transition-opacity duration-500 ${loaded ? 'opacity-100' : 'opacity-0'}`} />}
      {clip.meta.duration > 0 && <span className="absolute bottom-1.5 right-1.5 rounded-md bg-[#000]/70 px-1.5 text-[11px] text-[#fff]">{clock(clip.meta.duration)}</span>}
    </div>
  )
}

/** "2026-12-29_18-04-55_trim" reads as "6:04 PM · trim"; a name you chose stays as it is. */
export function title(name: string) {
  const stem = name.replace(/\.(mp4|mkv)$/i, '')
  const found = stem.match(/^\d{4}-\d\d-\d\d_(\d\d)-(\d\d)-(\d\d)(?:_(.*))?$/)
  if (!found) return stem
  const time = new Date(2000, 0, 1, +found[1], +found[2]).toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' })
  return found[4] ? `${time} · ${found[4].replace(/_/g, ' ')}` : time
}

function Card({ clip, order, selected, onSelect }: { clip: Clip; order: number; selected: boolean; onSelect: (() => void) | null }) {
  const { openClip, refreshClips, toast } = useStore.getState()
  const [sure, setSure] = useState(false)
  const [name, setName] = useState<string | null>(null)
  const run = (work: Promise<unknown>) => work.then(refreshClips).catch(toast)
  const rename = () => {
    const next = name?.trim()
    setName(null)
    if (next && next !== clip.name.replace(/\.(mp4|mkv)$/i, '')) void run(api.renameClip(clip.path, next))
  }
  const action = 'btn !border-white/15 !bg-none !bg-[#000]/70 !p-1.5 !text-[#fff]'
  return (
    <li className="rise" style={{ animationDelay: `${Math.min(order, 12) * 35}ms` }}>
      <div className={`card glass rounded-2xl p-2 ${selected ? '!border-sky-400' : ''}`}>
        <div className="relative">
          <button className="block w-full cursor-pointer text-left" onClick={onSelect ?? (() => openClip(clip))} aria-label={`${onSelect ? 'Select' : 'Open'} ${clip.name}`} aria-pressed={onSelect ? selected : undefined}>
            <Picture clip={clip} />
          </button>
          {onSelect && <span className={`pointer-events-none absolute left-2 top-2 grid size-6 place-items-center rounded-md border ${selected ? 'accent-fill' : 'border-[#fff]/60 bg-[#000]/60'}`}>{selected && <Check className="size-4" />}</span>}
          {clip.meta.starred && <Star className="pop pointer-events-none absolute bottom-2 left-2 size-4 fill-amber-300 text-amber-300 drop-shadow" />}
          {!onSelect && (
            <div className="clip-actions absolute right-2 top-2 flex gap-1">
              <button className={action} aria-label={clip.meta.starred ? 'Unstar' : 'Star'} title="Starred clips are never auto-deleted" onClick={() => run(api.setStarred(clip.path, !clip.meta.starred))}><Star className={`size-4 ${clip.meta.starred ? 'fill-amber-300 text-amber-300' : ''}`} /></button>
              <button className={action} aria-label="Copy file" title="Copy, then Ctrl+V in Discord" onClick={() => api.copyClip(clip.path).then(() => toast('Copied. Press Ctrl+V to paste it.')).catch(toast)}><Copy className="size-4" /></button>
              <button className={action} aria-label="Rename" title="Rename" onClick={() => setName(clip.name.replace(/\.(mp4|mkv)$/i, ''))}><Pencil className="size-4" /></button>
              <button className={action} aria-label="Show in folder" title="Show in folder" onClick={() => api.reveal(clip.path).catch(toast)}><FolderOpen className="size-4" /></button>
              <button className={`${action} ${sure ? '!bg-rose-600' : ''}`} aria-label="Delete" title="Move to Recycle Bin" onMouseLeave={() => setSure(false)} onBlur={() => setSure(false)} onClick={() => (sure ? run(api.deleteClip(clip.path)) : setSure(true))}>
                {sure ? 'Delete?' : <Trash2 className="size-4" />}
              </button>
            </div>
          )}
        </div>
        <div className="mt-2 flex items-center gap-2 px-1">
          {name === null ? (
            <span className="min-w-0 flex-1 truncate font-semibold" title={clip.name} onDoubleClick={() => setName(clip.name.replace(/\.(mp4|mkv)$/i, ''))}>{title(clip.name)}</span>
          ) : (
            <form className="min-w-0 flex-1" onSubmit={(e) => { e.preventDefault(); rename() }}>
              <input className="field !py-0.5" autoFocus value={name} aria-label="New name" onChange={(e) => setName(e.target.value)} onBlur={rename} onKeyDown={(e) => e.key === 'Escape' && setName(null)} />
            </form>
          )}
          <span className="flex shrink-0 items-center gap-1.5 text-[11px] text-slate-500">
            {clip.meta.markers.length > 0 && <><Bookmark className="size-3" />{clip.meta.markers.length}</>}
            {size(clip.bytes)}
          </span>
        </div>
      </div>
    </li>
  )
}

function day(clip: Clip) {
  return new Date(clip.modified * 1000).toLocaleDateString(undefined, { weekday: 'short', day: 'numeric', month: 'short', year: 'numeric' })
}

export default function Library() {
  const clips = useStore((s) => s.clips)
  const settings = useStore((s) => s.settings)
  const [query, setQuery] = useState('')
  const [starred, setStarred] = useState(false)
  const [picked, setPicked] = useState<Set<string> | null>(null)
  const [sure, setSure] = useState(false)

  const groups = useMemo(() => {
    const games = new Map<string, Map<string, Clip[]>>()
    for (const clip of clips ?? []) {
      if (starred && !clip.meta.starred) continue
      if (!`${clip.game} ${clip.name}`.toLowerCase().includes(query.toLowerCase())) continue
      const days = games.get(clip.game) ?? new Map<string, Clip[]>()
      games.set(clip.game, days.set(day(clip), [...(days.get(day(clip)) ?? []), clip]))
    }
    return [...games]
  }, [clips, query, starred])

  const flip = (path: string) => {
    const next = new Set(picked)
    if (!next.delete(path)) next.add(path)
    setPicked(next)
    setSure(false)
  }
  // One at a time, so one locked file does not stop the rest.
  const each = async (work: (path: string) => Promise<unknown>) => {
    const { toast, refreshClips } = useStore.getState()
    for (const path of picked ?? []) await work(path).catch(toast)
    setPicked(null)
    setSure(false)
    await refreshClips()
  }

  return (
    <div className="flex h-full min-h-0 flex-col gap-3">
      <PageHead title="Your" accent="Clips" text={clips?.length ? `${clips.length} saved · ${size(clips.reduce((n, c) => n + c.bytes, 0))}` : 'Everything you save lands here.'}>
        <input className="field !w-52" placeholder="Search clips and games" value={query} onChange={(e) => setQuery(e.target.value)} />
        <button className={`btn ${starred ? 'btn-primary' : ''}`} onClick={() => setStarred(!starred)}><Star className="size-3.5" /> Starred</button>
        <button className={`btn ${picked ? 'btn-primary' : ''}`} onClick={() => { setPicked(picked ? null : new Set()); setSure(false) }}><ListChecks className="size-4" /> Select</button>
        <button className="btn" onClick={() => api.reveal(null)}><FolderOpen className="size-4" /> Open folder</button>
      </PageHead>
      {picked && (
        <div className="glass pop flex shrink-0 items-center gap-2 rounded-xl px-3 py-2">
          <span className="flex-1">{picked.size} selected</span>
          <button className="btn btn-primary" disabled={picked.size < 2 || picked.size > 30} title="Join 2 to 30 clips into one video" onClick={() => {
            // In the order they happened.
            useStore.getState().set({ montage: (clips ?? []).filter((c) => picked.has(c.path)).reverse() })
            setPicked(null)
          }}><Film className="size-3.5" /> Make montage</button>
          <button className="btn" disabled={!picked.size} onClick={() => each((p) => api.setStarred(p, true))}><Star className="size-3.5" /> Star</button>
          <button className={`btn ${sure ? '!text-rose-400' : ''}`} disabled={!picked.size} onClick={() => (sure ? each(api.deleteClip) : setSure(true))}><Trash2 className="size-3.5" /> {sure ? `Move ${picked.size} to Recycle Bin?` : 'Delete'}</button>
          <button className="btn" onClick={() => setPicked(null)}>Cancel</button>
        </div>
      )}
      <div className="min-h-0 flex-1 overflow-y-auto pr-1">
        {clips === null && (
          <ul className="grid grid-cols-[repeat(auto-fill,minmax(290px,1fr))] gap-3">
            {[0, 1, 2, 3, 4, 5].map((i) => <li key={i} className="shimmer glass aspect-[16/11] rounded-2xl" />)}
          </ul>
        )}
        {clips !== null && !groups.length && (
          <div className="rise flex h-full flex-col items-center justify-center gap-2 text-center">
            <div className="float text-4xl">🎬</div>
            <div className="text-base font-semibold">{clips.length ? 'Nothing matches' : 'No clips yet'}</div>
            {!clips.length && <div className="max-w-sm text-slate-400">Start a fullscreen game, then press <b>{settings?.hotkeys.short}</b> to save what just happened.</div>}
          </div>
        )}
        {groups.map(([game, days]) => (
          <section key={game} className="mb-5">
            <h2 className="mb-1 flex items-center gap-2 text-base font-semibold">{game} <span className="tag">{[...days.values()].flat().length}</span></h2>
            {[...days].map(([date, list]) => (
              <div key={date} className="mb-3">
                <h3 className="mb-1.5 text-[12px] text-slate-500">{date}</h3>
                <ul className="grid grid-cols-[repeat(auto-fill,minmax(290px,1fr))] gap-3">
                  {list.map((c, i) => <Card key={c.path} clip={c} order={i} selected={picked?.has(c.path) ?? false} onSelect={picked ? () => flip(c.path) : null} />)}
                </ul>
              </div>
            ))}
          </section>
        ))}
      </div>
    </div>
  )
}
