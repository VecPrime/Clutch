import { useEffect, useState } from 'react'
import { api } from '../lib/api'
import { useStore } from '../lib/store'
import type { Benchmark, Frames } from '../lib/types'
import { Card } from './controls'

/** What recording costs your game, measured on your own PC. */
export default function BenchmarkCard() {
  const toast = useStore((s) => s.toast)
  const [last, setLast] = useState<Benchmark | null>(null)
  const [running, setRunning] = useState(false)
  useEffect(() => {
    void api.lastBenchmark().then(setLast).catch(() => {})
    const stop = api.on<Benchmark>('benchmark', (result) => { setLast(result); setRunning(false) })
    return () => void stop.then((s) => s()).catch(() => {})
  }, [])
  const row = (name: string, f: Frames) => (
    <tr className="border-t border-white/10"><td className="py-1.5">{name}</td><td className="text-right">{f.fps.toFixed(0)}</td><td className="text-right">{f.low.toFixed(0)}</td></tr>
  )
  return (
    <Card title="Benchmark">
      <p className="text-[12px] text-slate-500">Takes about 80 seconds. Press start, allow the Windows permission prompt, go back to your game and keep playing the same kind of scene.</p>
      <button className="btn btn-primary mt-2" disabled={running} onClick={() => { setRunning(true); api.startBenchmark().catch((e) => { setRunning(false); toast(e) }) }}>{running ? 'Running…' : 'Start benchmark'}</button>
      {last && (last.error ? <p className="mt-2 text-[12px] text-amber-300">{last.error}</p> : (
        <div className="pop mt-3">
          <table className="w-full">
            <thead className="text-[11px] text-slate-500"><tr><th className="text-left font-normal">{last.game}</th><th className="text-right font-normal">Average FPS</th><th className="text-right font-normal">1% low</th></tr></thead>
            <tbody>{row('Recording off', last.off)}{row('Recording on', last.on)}</tbody>
          </table>
          <p className="mt-2 text-[12px] text-slate-500">Clutch and its encoder used {last.cpuPercent.toFixed(1)}% of the processor and {last.ramMb} MB of memory. One run varies, so run it again before trusting a small difference.</p>
        </div>
      ))}
    </Card>
  )
}
