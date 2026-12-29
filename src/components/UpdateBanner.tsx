import { useEffect, useState } from 'react'
import { Sparkles } from 'lucide-react'
import { api } from '../lib/api'
import { useStore } from '../lib/store'

const EVERY_4_HOURS = 4 * 60 * 60 * 1000

export default function UpdateBanner() {
  const busy = useStore((s) => s.status?.manual ?? false)
  const toast = useStore((s) => s.toast)
  const [version, setVersion] = useState<string | null>(null)
  const [installing, setInstalling] = useState(false)
  const [dismissed, setDismissed] = useState(false)

  useEffect(() => {
    // A failed check (offline, no release yet) is not worth interrupting anyone for.
    const check = () => api.checkUpdate().then(setVersion).catch(() => {})
    void check()
    const timer = setInterval(check, EVERY_4_HOURS)
    return () => clearInterval(timer)
  }, [])

  if (!version || dismissed) return null
  return (
    <div className="glass pop flex shrink-0 items-center gap-3 rounded-xl px-4 py-2">
      <Sparkles className="size-4 text-sky-400" />
      <span className="flex-1">Clutch {version} is ready to install.{busy && ' It can be installed when the recording stops.'}</span>
      <button className="btn" onClick={() => setDismissed(true)}>Later</button>
      <button className="btn btn-primary" disabled={busy || installing}
        onClick={() => { setInstalling(true); api.installUpdate().catch((e) => { setInstalling(false); toast(e) }) }}>
        {installing ? 'Downloading…' : 'Update now'}
      </button>
    </div>
  )
}
