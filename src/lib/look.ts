// How the window looks. Everything is applied in one go, so a theme change cannot arrive in pieces.
export interface Look {
  theme: 'dark' | 'light'
  accent: string
  accent2: string
  background: { dark: string; light: string }
  /** Shade over the picture, 0-90 %. */
  dim: number
  /** Picture blur in pixels. */
  blur: number
  /** Panel strength, 40-250 %. */
  panel: number
  corners: number
  /** Text size, as a zoom percentage. */
  size: number
  animations: boolean
  glow: boolean
  drift: boolean
}

export const defaultLook = (): Look => ({
  theme: 'dark', accent: '#c4f53c', accent2: '#8cc21f', background: { dark: '#0b0b0c', light: '#f3f4ef' },
  dim: 45, blur: 8, panel: 100, corners: 14, size: 100, animations: true, glow: true, drift: true,
})

export const ACCENTS: [string, string, string][] = [
  ['Lime', '#c4f53c', '#8cc21f'], ['Ocean', '#38bdf8', '#8b5cf6'], ['Emerald', '#34d399', '#0ea5e9'],
  ['Sunset', '#fb923c', '#ec4899'], ['Rose', '#fb7185', '#a855f7'], ['Gold', '#fbbf24', '#f97316'],
  ['Violet', '#a78bfa', '#6366f1'], ['Crimson', '#f87171', '#dc2626'], ['Graphite', '#94a3b8', '#64748b'],
]

export const BACKGROUNDS = {
  dark: ['#0b0b0c', '#000000', '#17102b', '#0a1f1c', '#210c14', '#0b1a33', '#1c1917'],
  light: ['#f3f4ef', '#ffffff', '#f1ebfb', '#e6f5ee', '#fcecef', '#e3f1fb', '#f6f1e7'],
}

export function savedLook(): Look {
  const base = defaultLook()
  try {
    const saved = JSON.parse(localStorage.getItem('look') ?? '{}')
    const look: Look = { ...base, ...saved, background: { ...base.background, ...saved.background } }
    // Earlier versions stored "system", "on" or "off", and different default backgrounds.
    look.animations = saved.animations !== 'off' && saved.animations !== false
    if (look.background.dark === '#080b14') look.background.dark = base.background.dark
    if (look.background.light === '#e9eef8') look.background.light = base.background.light
    return look
  } catch {
    return base
  }
}

export function applyLook(look: Look) {
  const root = document.documentElement
  root.dataset.theme = look.theme
  root.dataset.motion = look.animations ? 'on' : 'off'
  root.dataset.glow = look.glow ? 'on' : 'off'
  root.dataset.drift = look.drift ? 'on' : 'off'
  const vars = {
    '--accent': look.accent,
    '--accent2': look.accent2,
    '--bg': look.background[look.theme],
    '--strength': String(look.panel / 100),
    '--corner': `${look.corners}px`,
  }
  for (const [name, value] of Object.entries(vars)) root.style.setProperty(name, value)
}
