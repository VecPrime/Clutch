import { useEffect } from 'react'
import { flushSync } from 'react-dom'
import { create } from 'zustand'
import { useStore } from './store'

/** Cross-fades between the two themes. Only opacity moves, so it stays smooth. */
export function switchTheme(theme: 'dark' | 'light') {
  const root = document.documentElement
  const { look, setLook } = useStore.getState()
  if (theme === look.theme) return
  // Colour transitions on single elements would still be half way when the new picture is taken.
  root.dataset.switching = ''
  const apply = () => flushSync(() => setLook({ theme }))
  const done = () => delete root.dataset.switching
  if (!document.startViewTransition || root.dataset.motion === 'off') {
    apply()
    requestAnimationFrame(done)
    return
  }
  void document.startViewTransition(apply).finished.finally(done)
}

/** The first frame of an animated picture, shown while the window is not in use. */
function firstFrame(url: string): Promise<string | null> {
  return new Promise((resolve) => {
    const image = new Image()
    image.onload = () => {
      const scale = Math.min(1, 1920 / Math.max(image.width, image.height))
      const canvas = document.createElement('canvas')
      canvas.width = Math.round(image.width * scale)
      canvas.height = Math.round(image.height * scale)
      canvas.getContext('2d')!.drawImage(image, 0, 0, canvas.width, canvas.height)
      resolve(canvas.toDataURL('image/jpeg', 0.85))
    }
    image.onerror = () => resolve(null)
    image.src = url
  })
}

// The wallpaper lives in IndexedDB: GIFs are far too big for localStorage.
function db(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const open = indexedDB.open('clutch', 1)
    open.onupgradeneeded = () => open.result.createObjectStore('files')
    open.onsuccess = () => resolve(open.result)
    open.onerror = () => reject(open.error)
  })
}

async function store<T>(mode: IDBTransactionMode, run: (s: IDBObjectStore) => IDBRequest<T>): Promise<T> {
  const base = await db()
  return new Promise((resolve, reject) => {
    const tx = base.transaction('files', mode)
    const request = run(tx.objectStore('files'))
    tx.oncomplete = () => resolve(request.result)
    tx.onerror = () => reject(tx.error)
  })
}

interface Wallpaper {
  url: string | null
  /** A still copy of a picture that moves. */
  still: string | null
  set: (file: Blob | null) => Promise<string | null>
  load: () => Promise<void>
}

export const useWallpaper = create<Wallpaper>((set, get) => {
  const show = async (file: Blob | null) => {
    const old = get().url
    const url = file ? URL.createObjectURL(file) : null
    const still = url && /gif|webp/.test(file!.type) ? await firstFrame(url) : null
    set({ url, still })
    // Panels get more body over a picture, so their text stays readable.
    document.documentElement.dataset.wall = url ? 'on' : 'off'
    if (old) URL.revokeObjectURL(old)
    return url
  }
  return {
    url: null,
    still: null,
    set: async (file) => {
      if (file) await store('readwrite', (s) => s.put(file, 'wallpaper'))
      else await store('readwrite', (s) => s.delete('wallpaper'))
      return show(file)
    },
    load: async () => {
      const file = await store<Blob | undefined>('readonly', (s) => s.get('wallpaper'))
      if (file) await show(file)
    },
  }
})

/** A ripple from the pointer on every button press. */
export function useRipple() {
  useEffect(() => {
    const down = (e: PointerEvent) => {
      const button = (e.target as Element).closest?.<HTMLButtonElement>('.btn')
      if (!button || button.disabled) return
      const box = button.getBoundingClientRect()
      const size = Math.max(box.width, box.height) * 2
      const dot = document.createElement('span')
      dot.className = 'ripple'
      dot.style.cssText = `width:${size}px;height:${size}px;left:${e.clientX - box.left - size / 2}px;top:${e.clientY - box.top - size / 2}px`
      button.appendChild(dot)
      setTimeout(() => dot.remove(), 600)
    }
    window.addEventListener('pointerdown', down)
    return () => window.removeEventListener('pointerdown', down)
  }, [])
}
