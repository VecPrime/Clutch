import { useEffect } from 'react'
import { isTauri } from '@tauri-apps/api/core'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { api } from './lib/api'
import { useRipple } from './lib/appearance'
import { useStore } from './lib/store'
import type { Caps, Status } from './lib/types'
import Backdrop from './components/Backdrop'
import Montage from './components/Montage'
import Recap from './components/Recap'
import SetupCheck from './components/SetupCheck'
import Sidebar from './components/Sidebar'
import Splash from './components/Splash'
import StatusBar from './components/StatusBar'
import TitleBar from './components/TitleBar'
import UpdateBanner from './components/UpdateBanner'
import Appearance from './views/Appearance'
import Library from './views/Library'
import Profiles from './views/Profiles'
import Settings from './views/Settings'
import Trimmer from './views/Trimmer'

const VIEWS = { library: Library, trimmer: Trimmer, profiles: Profiles, settings: Settings, appearance: Appearance }

/** Freezes endless animation while the window is not in use, and applies the text size. */
function useWindowLook() {
  const size = useStore((s) => s.look.size)
  useEffect(() => {
    const root = document.documentElement
    const apply = () => void (root.dataset.idle = document.hidden || !document.hasFocus() ? 'on' : 'off')
    apply()
    const events = ['focus', 'blur', 'visibilitychange'] as const
    events.forEach((e) => window.addEventListener(e, apply))
    return () => events.forEach((e) => window.removeEventListener(e, apply))
  }, [])
  useEffect(() => void (isTauri() && getCurrentWebview().setZoom(size / 100).catch(() => {})), [size])
}

export default function App() {
  const tab = useStore((s) => s.tab)
  const booted = useStore((s) => s.settings !== null)
  const toasts = useStore((s) => s.toasts)
  useRipple()
  useWindowLook()

  useEffect(() => {
    const { set, toast, refreshClips } = useStore.getState()
    void api.ready().catch(() => {})
    const listeners = [
      api.on<Status>('status', (status) => set({ status })),
      api.on<Caps>('caps', (caps) => set({ caps })),
      api.on<string>('toast', toast),
      api.on('clips-changed', () => void refreshClips()),
    ]
    const recap = async () => {
      const found = await api.takeRecap()
      if (!found) return
      await refreshClips()
      set({ recap: found })
    }
    listeners.push(api.on('recap', () => void recap().catch(toast)))
    // Listen first, then ask, so nothing that changes in between is missed.
    void Promise.all(listeners)
      .then(api.boot)
      .then((boot) => {
        set({ boot, settings: boot.settings, status: boot.status, caps: boot.caps ?? useStore.getState().caps })
        // A recap may be why this window was opened.
        return refreshClips().then(recap)
      })
      .catch(toast)
    return () => listeners.forEach((l) => void l.then((stop) => stop()).catch(() => {}))
  }, [])

  const View = VIEWS[tab]
  return (
    <div className="relative isolate flex h-full">
      <Backdrop />
      <Sidebar />
      <div className="flex min-w-0 flex-1 flex-col">
        <TitleBar />
        <main className="flex min-h-0 flex-1 flex-col gap-3 px-5 pb-3 pt-3">
          <UpdateBanner />
          {booted && <div key={tab} className="view min-h-0 flex-1"><View /></div>}
          <StatusBar />
        </main>
      </div>
      <Recap />
      <Montage />
      <SetupCheck />
      <div className="pointer-events-none fixed bottom-20 right-4 z-50 flex flex-col items-end gap-2" role="status">
        {toasts.map((t) => <div key={t.id} className="glass solid toast max-w-sm rounded-xl px-4 py-2">{t.text}</div>)}
      </div>
      <Splash />
    </div>
  )
}
