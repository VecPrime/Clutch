import { useEffect, useRef, useState } from 'react'
import { Check, Mic, Video } from 'lucide-react'
import { api } from '../lib/api'
import { useStore } from '../lib/store'

/** Shown once: is the microphone heard, and does a clip come out? */
export default function SetupCheck() {
  const settings = useStore((s) => s.settings)
  const update = useStore((s) => s.update)
  const open = settings !== null && !settings.setupDone
  const bar = useRef<HTMLDivElement>(null)
  const [micError, setMicError] = useState('')
  const [test, setTest] = useState<'idle' | 'running' | 'done' | string>('idle')
  const [note, setNote] = useState('')

  useEffect(() => {
    if (!open || !settings?.recordMic) return
    // The bar is drawn every frame and written straight to the page: it jumps up at once and falls back gently.
    let target = 0
    let shown = 0
    let last = performance.now()
    let frame = 0
    const draw = (now: number) => {
      const step = Math.min(100, now - last)
      last = now
      shown += (target - shown) * (1 - Math.exp(-step / (target > shown ? 25 : 140)))
      if (bar.current) {
        bar.current.style.transform = `scaleX(${shown})`
        bar.current.parentElement!.setAttribute('aria-valuenow', String(Math.round(shown * 100)))
      }
      frame = requestAnimationFrame(draw)
    }
    frame = requestAnimationFrame(draw)
    const listening = [
      api.on<number>('mic', (peak) => { target = Math.min(1, Math.sqrt(peak)); setMicError('') }),
      api.on<string>('mic-error', setMicError),
    ]
    void Promise.all(listening).then(() => api.micMeter(settings.micDevice)).catch((e) => setMicError(String(e)))
    return () => {
      cancelAnimationFrame(frame)
      listening.forEach((l) => void l.then((stop) => stop()).catch(() => {}))
      void api.micMeter(null).catch(() => {})
    }
  }, [open, settings?.recordMic, settings?.micDevice])

  if (!open) return null
  const close = () => void update({ setupDone: true })
  const run = async () => {
    setTest('running')
    setNote('')
    try {
      setNote((await api.testClip()) ?? '')
      setTest('done')
    } catch (e) {
      setTest(String(e))
    }
  }
  return (
    <div className="fade-in fixed inset-0 z-50 flex items-center justify-center bg-[#000]/70 p-6" role="dialog" aria-modal="true" aria-label="Quick check">
      <div className="glass solid pop w-full max-w-md space-y-4 rounded-2xl p-5">
        <div>
          <h2 className="text-lg font-bold">Quick <span className="text-sky-300">check</span></h2>
          <p className="text-slate-400">Make sure picture and sound work before your next match.</p>
        </div>
        <div className="space-y-1.5">
          <div className="flex items-center gap-2 font-semibold"><Mic className="size-4 text-sky-400" /> Microphone</div>
          {settings.recordMic ? <>
            <div className="h-2.5 overflow-hidden rounded-full bg-white/10" role="meter" aria-label="Microphone level" aria-valuemin={0} aria-valuemax={100}>
              <div ref={bar} className="h-full w-full origin-left bg-sky-400" style={{ transform: 'scaleX(0)' }} />
            </div>
            <p className="text-[12px] text-slate-500">{micError || 'Say something. The bar should move.'}</p>
          </> : <p className="text-[12px] text-slate-500">The microphone is not being recorded.</p>}
          <button className="btn" onClick={() => update({ recordMic: !settings.recordMic })}>{settings.recordMic ? 'Don’t record my mic' : 'Record my mic'}</button>
        </div>
        <div className="space-y-1.5">
          <div className="flex items-center gap-2 font-semibold"><Video className="size-4 text-sky-400" /> Test clip</div>
          <p className="text-[12px] text-slate-500">Records your screen for a few seconds, then saves it and opens the file to check it.</p>
          <button className="btn" disabled={test === 'running'} onClick={run}>{test === 'running' ? 'Recording and checking…' : test === 'done' ? <><Check className="size-4 text-sky-400" /> Saved. Record another</> : 'Record a test clip'}</button>
          {note && <p className="text-[12px] text-amber-300">{note}</p>}
          {!['idle', 'running', 'done'].includes(test) && <p className="text-[12px] text-rose-400">{test}</p>}
        </div>
        <div className="flex justify-end gap-2">
          <button className="btn" onClick={close}>Skip</button>
          <button className="btn btn-primary" onClick={close}>Done</button>
        </div>
      </div>
    </div>
  )
}
