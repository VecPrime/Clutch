import { useCallback, useEffect, useRef, useState } from 'react'
import { Bookmark, Copy, Film, Image, Pause, Play, Scissors, Send, Smartphone, Volume2, VolumeX } from 'lucide-react'
import { api } from '../lib/api'
import { useStore } from '../lib/store'
import type { Area, ExportJob, Layout, Opened } from '../lib/types'
import { Segmented, Toggle } from '../components/controls'
import FacecamBox from '../components/FacecamBox'
import Timeline from '../components/Timeline'
import { title } from './Library'

const stamp = (s: number) => `${Math.floor(s / 60)}:${(s % 60).toFixed(2).padStart(5, '0')}`

/** Draws the 9:16 result from the playing video, the same way the export will build it. */
function VerticalPreview({ video, layout, facecam, safe }: { video: HTMLVideoElement | null; layout: Layout; facecam: Area; safe: boolean }) {
  const canvas = useRef<HTMLCanvasElement>(null)
  useEffect(() => {
    if (!video) return
    let handle = 0
    const W = 270, H = 480
    const draw = () => {
      const g = canvas.current?.getContext('2d')
      const vw = video.videoWidth, vh = video.videoHeight
      if (!g || !vw) return
      // Fills a box, cropping whatever does not fit.
      const cover = (sx: number, sy: number, sw: number, sh: number, x: number, y: number, w: number, h: number) => {
        const scale = Math.max(w / sw, h / sh)
        const cw = w / scale, ch = h / scale
        g.drawImage(video, sx + (sw - cw) / 2, sy + (sh - ch) / 2, cw, ch, x, y, w, h)
      }
      if (layout === 'crop') cover(0, 0, vw, vh, 0, 0, W, H)
      if (layout === 'blur') {
        g.filter = 'blur(12px) brightness(0.85)'
        cover(0, 0, vw, vh, -20, -20, W + 40, H + 40)
        g.filter = 'none'
        const h = (W * vh) / vw
        g.drawImage(video, 0, (H - h) / 2, W, h)
      }
      if (layout === 'split') {
        cover(facecam.x * vw, facecam.y * vh, facecam.w * vw, facecam.h * vh, 0, 0, W, H / 3)
        cover(0, 0, vw, vh, 0, H / 3, W, (H * 2) / 3)
      }
    }
    const loop = () => {
      draw()
      handle = video.requestVideoFrameCallback(loop)
    }
    draw()
    handle = video.requestVideoFrameCallback(loop)
    video.addEventListener('seeked', draw)
    video.addEventListener('loadeddata', draw)
    return () => {
      video.cancelVideoFrameCallback(handle)
      video.removeEventListener('seeked', draw)
      video.removeEventListener('loadeddata', draw)
    }
  }, [video, layout, facecam])
  return (
    <div className="pop relative mx-auto aspect-[9/16] w-32 overflow-hidden rounded-xl border border-white/15 bg-[#000]">
      <canvas ref={canvas} width={270} height={480} className="h-full w-full" />
      {/* Roughly where Shorts, Reels and TikTok put their own buttons and captions. */}
      <div aria-hidden className={`pointer-events-none absolute inset-0 transition-opacity duration-300 ${safe ? 'opacity-100' : 'opacity-0'}`}>
        <div className="absolute inset-x-0 top-0 h-[12%] bg-rose-500/35" />
        <div className="absolute inset-x-0 bottom-0 h-[20%] bg-rose-500/35" />
        <div className="absolute bottom-[20%] right-0 top-[40%] w-[14%] bg-rose-500/35" />
        <div className="absolute bottom-[20%] left-[5%] right-[14%] top-[12%] border border-dashed border-[#fff]/80" />
      </div>
    </div>
  )
}

export default function Trimmer() {
  const clip = useStore((s) => s.open)
  const toast = useStore((s) => s.toast)
  const set = useStore((s) => s.set)
  const [opened, setOpened] = useState<Opened | null>(null)
  const [video, setVideo] = useState<HTMLVideoElement | null>(null)
  const audios = useRef<(HTMLAudioElement | null)[]>([])
  const [time, setTime] = useState(0)
  const [range, setRange] = useState<[number, number]>([0, 0])
  const [playing, setPlaying] = useState(false)
  const [unplayable, setUnplayable] = useState(false)
  const [volumes, setVolumes] = useState<number[]>([])
  const [muted, setMuted] = useState<boolean[]>([])
  const [mode, setMode] = useState<'trim' | 'discord' | 'vertical'>('trim')
  const [limit, setLimit] = useState(10)
  const [layout, setLayout] = useState<Layout>('blur')
  const [facecam, setFacecam] = useState<Area>({ x: 0.72, y: 0.02, w: 0.26, h: 0.26 })
  const [safe, setSafe] = useState(true)
  const [busy, setBusy] = useState(false)
  const [exported, setExported] = useState<string | null>(null)
  const copy = (path: string) => api.copyClip(path).then(() => toast('Copied. Press Ctrl+V to paste it.')).catch(toast)

  useEffect(() => {
    setOpened(null)
    setUnplayable(false)
    setTime(0)
    setExported(null)
    if (!clip) return
    let stale = false
    api.openClip(clip.path).then((o) => {
      if (stale) return
      setOpened(o)
      setRange([0, o.info.duration])
      setVolumes(o.info.tracks.map(() => 1))
      setMuted(o.info.tracks.map(() => false))
    }).catch(toast)
    return () => {
      stale = true
    }
  }, [clip?.path, toast])

  const duration = opened?.info.duration ?? 0
  const heard = volumes.map((v, i) => (muted[i] ? 0 : v))

  /** Keeps each track's own player in step with the silent video. */
  const sync = useCallback((force: boolean) => {
    if (!video) return
    audios.current.forEach((a) => {
      if (!a) return
      if (force || Math.abs(a.currentTime - video.currentTime) > 0.05) a.currentTime = video.currentTime
      a.playbackRate = video.playbackRate
      if (video.paused) a.pause()
      else void a.play().catch(() => {})
    })
  }, [video])
  useEffect(() => audios.current.forEach((a, i) => a && (a.volume = heard[i] ?? 1)))

  const seek = useCallback((t: number) => {
    if (!video) return
    video.currentTime = Math.min(duration, Math.max(0, t))
    setTime(video.currentTime)
  }, [video, duration])
  const toggle = useCallback(() => {
    if (!video) return
    if (video.paused) {
      if (video.currentTime >= range[1] - 0.05 || video.currentTime < range[0]) video.currentTime = range[0]
      void video.play().catch(() => {})
    } else video.pause()
  }, [video, range])

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if ((e.target as Element).closest('input:not([type=range]), select, textarea') || e.ctrlKey || e.altKey) return
      if (e.code === 'Space') toggle()
      else if (e.key === 'i') setRange(([, b]) => [Math.min(time, b - 0.2), b])
      else if (e.key === 'o') setRange(([a]) => [a, Math.max(time, a + 0.2)])
      else if (e.key === 'ArrowLeft') seek(time - (e.shiftKey ? 1 : 1 / 60))
      else if (e.key === 'ArrowRight') seek(time + (e.shiftKey ? 1 : 1 / 60))
      else return
      e.preventDefault()
    }
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  }, [toggle, seek, time])

  const run = async (kind: ExportJob['kind']) => {
    if (!clip) return
    video?.pause()
    setBusy(true)
    try {
      const out = await api.exportClip({ path: clip.path, kind, start: kind === 'thumbnail' ? time : range[0], end: kind === 'thumbnail' ? duration : range[1], volumes: heard, limitMb: limit, layout, facecam })
      toast(`Saved ${out.split(/[\\/]/).pop()}`)
      setExported(out)
      if (kind === 'discord' && useStore.getState().settings?.copyDiscord) await copy(out)
    } catch (e) {
      toast(e)
    }
    setBusy(false)
  }

  if (!clip)
    return (
      <div className="rise flex h-full flex-col items-center justify-center gap-3">
        <Film className="float size-10 text-slate-500" />
        <div className="text-slate-400">Pick a clip from the Library to trim it.</div>
        <button className="btn btn-primary" onClick={() => set({ tab: 'library' })}>Open the Library</button>
      </div>
    )

  // The marker nearest the playhead, with the lead-up to it and a moment after.
  const around = () => {
    const m = [...clip.meta.markers].sort((a, b) => Math.abs(a - time) - Math.abs(b - time))[0]
    const next: [number, number] = [Math.max(0, m - 15), Math.min(duration, m + 5)]
    setRange(next)
    seek(next[0])
  }
  return (
    <div className="flex h-full min-h-0 gap-3">
      <div className="flex min-w-0 flex-1 flex-col gap-2">
        <div className="glass relative min-h-0 flex-1 overflow-hidden rounded-2xl">
          <video key={clip.path} ref={setVideo} src={api.fileUrl(clip.path)} muted preload="auto" className="absolute inset-0 h-full w-full object-contain" onClick={toggle}
            onPlay={() => { setPlaying(true); sync(true) }} onPause={() => { setPlaying(false); sync(true) }} onSeeked={() => sync(true)} onError={() => setUnplayable(true)}
            onTimeUpdate={(e) => {
              const t = e.currentTarget.currentTime
              setTime(t)
              if (!e.currentTarget.paused && t >= range[1]) e.currentTarget.pause()
              else sync(false)
            }} />
          {unplayable && <div className="absolute inset-0 flex items-center justify-center p-6 text-center text-slate-300">Windows cannot preview this codec. Exporting still works.</div>}
          {!opened && <div className="shimmer absolute inset-0" />}
          {mode === 'vertical' && layout === 'split' && opened && !unplayable && <FacecamBox aspect={opened.info.width / opened.info.height} value={facecam} onChange={setFacecam} />}
          {opened?.audio.map((path, i) => <audio key={path} ref={(a) => { audios.current[i] = a }} src={api.fileUrl(path)} preload="auto" />)}
        </div>

        <div className="glass space-y-3 rounded-2xl px-3 py-3">
          <Timeline path={clip.path} duration={duration} time={time} range={range} markers={clip.meta.markers} onSeek={seek} onRange={setRange} />
          <div className="flex flex-wrap items-center gap-2">
            <button className="btn" onClick={toggle} aria-label={playing ? 'Pause' : 'Play'}>{playing ? <Pause className="size-4" /> : <Play className="size-4" />}</button>
            <span className="font-mono">{stamp(time)} / {stamp(duration)}</span>
            <span className="flex-1" />
            {clip.meta.markers.length > 0 && <button className="btn" onClick={around} title="15 seconds before the marker to 5 after"><Bookmark className="size-4" /> Around marker</button>}
            <button className="btn" title="I" onClick={() => setRange([Math.min(time, range[1] - 0.2), range[1]])}>Set In {stamp(range[0])}</button>
            <button className="btn" title="O" onClick={() => setRange([range[0], Math.max(time, range[0] + 0.2)])}>Set Out {stamp(range[1])}</button>
            <button className="btn" disabled={!opened || busy} onClick={() => run('thumbnail')} title="The paused frame at 1280×720, under 2 MB"><Image className="size-4" /> Thumbnail</button>
          </div>
        </div>
      </div>

      <aside className="no-shrink flex w-72 shrink-0 flex-col gap-3 overflow-y-auto">
        <div className="truncate text-base font-semibold" title={clip.name}>{clip.game} <span className="text-sky-300">{title(clip.name)}</span></div>
        <div className="glass rounded-2xl p-3">
          <h2 className="mb-2 font-semibold">Audio tracks</h2>
          {!opened?.info.tracks.length && <div className="text-slate-500">{opened ? 'This clip has no audio.' : 'Loading…'}</div>}
          {opened?.info.tracks.map((name, i) => (
            <div key={i} className="flex items-center gap-2 py-1">
              <button className="btn !border-0 !px-1.5" aria-label={`Mute ${name}`} onClick={() => setMuted(muted.map((m, n) => (n === i ? !m : m)))}>
                {muted[i] ? <VolumeX className="size-4 text-rose-400" /> : <Volume2 className="size-4" />}
              </button>
              <span className="w-20 truncate">{name}</span>
              <input type="range" className="min-w-0 flex-1" min={0} max={1} step={0.01} value={volumes[i] ?? 1} disabled={muted[i]} aria-label={`${name} volume`}
                onChange={(e) => setVolumes(volumes.map((v, n) => (n === i ? Number(e.target.value) : v)))} />
            </div>
          ))}
        </div>

        <div className="glass rounded-2xl p-3">
          <h2 className="mb-2 font-semibold">Export {stamp(Math.max(0, range[1] - range[0]))}</h2>
          <Segmented value={mode} onChange={setMode} options={[{ value: 'trim', label: 'Lossless' }, { value: 'discord', label: 'Discord' }, { value: 'vertical', label: '9:16' }]} />
          <div key={mode} className="view mt-3 space-y-3">
            {mode === 'trim' && <p className="text-[12px] text-slate-500">No re-encoding, so it takes a moment and loses nothing. The start snaps back to the nearest keyframe. Tracks stay separate.</p>}
            {mode === 'discord' && <>
              <Segmented value={limit} onChange={setLimit} options={[10, 25, 50].map((v) => ({ value: v, label: `${v} MB` }))} />
              <p className="text-[12px] text-slate-500">Two-pass encode to fit under the limit, with the audible tracks mixed into one.</p>
            </>}
            {mode === 'vertical' && <>
              <Segmented value={layout} onChange={setLayout} options={[{ value: 'blur', label: 'Blur' }, { value: 'crop', label: 'Crop' }, { value: 'split', label: 'Facecam' }]} />
              <VerticalPreview video={video} layout={layout} facecam={facecam} safe={safe} />
              <Toggle label="Safe-zone guide" on={safe} onChange={setSafe} />
              {layout === 'split' && <p className="text-[12px] text-slate-500">Drag the box on the video onto your camera.</p>}
            </>}
            <button className="btn btn-primary w-full" disabled={!opened || busy} onClick={() => run(mode)}>
              {busy ? 'Working…' : mode === 'trim' ? <><Scissors className="size-4" /> Export trim</> : mode === 'discord' ? <><Send className="size-4" /> Export for Discord</> : <><Smartphone className="size-4" /> Export vertical</>}
            </button>
            {exported && !busy && <button className="btn pop w-full" onClick={() => copy(exported)}><Copy className="size-4" /> Copy last export</button>}
            {busy && <div className="h-1 overflow-hidden rounded-full bg-white/10"><div className="loading-bar h-full w-1/3 rounded-full bg-sky-400" /></div>}
          </div>
        </div>
      </aside>
    </div>
  )
}
