import { create } from 'zustand'
import { api } from './api'
import { applyLook, savedLook, type Look } from './look'
import type { Boot, Caps, Clip, Recap, Settings, Status } from './types'

export type Tab = 'library' | 'trimmer' | 'profiles' | 'settings' | 'appearance'

applyLook(savedLook())

interface State {
  look: Look
  setLook: (patch: Partial<Look>) => void
  tab: Tab
  boot: Boot | null
  settings: Settings | null
  status: Status | null
  caps: Caps | null
  clips: Clip[] | null
  open: Clip | null
  /** Clips being put together, and the session being looked back on. */
  montage: Clip[] | null
  recap: Recap | null
  toasts: { id: number; text: string }[]
  set: (patch: Partial<State>) => void
  toast: (text: unknown) => void
  refreshClips: () => Promise<void>
  update: (patch: Partial<Settings>) => Promise<void>
  openClip: (clip: Clip) => void
}

let next = 1
let saving: Promise<unknown> = Promise.resolve()

export const useStore = create<State>((set, get) => ({
  look: savedLook(),
  setLook: (patch) => {
    const look = { ...get().look, ...patch }
    applyLook(look)
    try {
      localStorage.setItem('look', JSON.stringify(look))
    } catch { /* kept for this window only */ }
    set({ look })
  },
  tab: 'library',
  boot: null,
  settings: null,
  status: null,
  caps: null,
  clips: null,
  open: null,
  montage: null,
  recap: null,
  toasts: [],
  set: (patch) => set(patch),
  toast: (text) => {
    const id = next++
    set((s) => ({ toasts: [...s.toasts.slice(-3), { id, text: String(text) }] }))
    setTimeout(() => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })), 4500)
  },
  refreshClips: async () => {
    try {
      set({ clips: await api.listClips() })
    } catch (e) {
      get().toast(e)
      set({ clips: [] })
    }
  },
  // Shown at once, saved in order, and reloaded if the recorder refuses it.
  update: async (patch) => {
    const settings = { ...get().settings!, ...patch }
    set({ settings })
    saving = saving.then(async () => {
      try {
        const failed = await api.saveSettings(settings)
        const boot = get().boot
        if (boot) set({ boot: { ...boot, hotkeyProblems: failed } })
        if (patch.hotkeys && failed.length) get().toast(`Another program already uses ${failed.join(', ')}`)
        if (patch.folder) await get().refreshClips()
      } catch (e) {
        get().toast(e)
        set({ settings: (await api.boot()).settings })
      }
    })
    await saving
  },
  openClip: (clip) => set({ open: clip, tab: 'trimmer' }),
}))
