/** Picks two button colours that suit a chosen picture. */

interface Tone { hue: number; chroma: number }
export interface Palette { main: Tone; second: Tone }

/** sRGB (0-255) to OKLab, the space in which hue and vividness behave as they look. */
function oklab(r: number, g: number, b: number): [number, number, number] {
  const lin = (v: number) => ((v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)
  const [x, y, z] = [lin(r), lin(g), lin(b)]
  const l = Math.cbrt(0.4122214708 * x + 0.5363325363 * y + 0.0514459929 * z)
  const m = Math.cbrt(0.2119034982 * x + 0.6806995451 * y + 0.1073969566 * z)
  const s = Math.cbrt(0.0883024619 * x + 0.2817188376 * y + 0.6299787005 * z)
  return [
    0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
    1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
    0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
  ]
}

const GREY: Palette = { main: { hue: 250, chroma: 0.015 }, second: { hue: 250, chroma: 0.015 } }
const BINS = 24

/** The two most prominent colours in a list of RGBA pixels, or greys if there is no real colour. */
export function paletteOf(pixels: ArrayLike<number>): Palette {
  const bins = Array.from({ length: BINS }, () => ({ weight: 0, a: 0, b: 0, count: 0 }))
  let total = 0
  let colourful = 0
  for (let i = 0; i + 3 < pixels.length; i += 4) {
    if (pixels[i + 3] < 128) continue
    total++
    const [light, a, b] = oklab(pixels[i], pixels[i + 1], pixels[i + 2])
    const chroma = Math.hypot(a, b)
    // Near black and near white carry no useful hue.
    if (chroma < 0.035 || light < 0.15 || light > 0.97) continue
    colourful++
    const hue = (Math.atan2(b, a) * 180) / Math.PI
    const bin = bins[Math.floor(((hue + 360) % 360) / (360 / BINS)) % BINS]
    bin.weight += chroma
    bin.a += a
    bin.b += b
    bin.count++
  }
  if (!total || colourful / total < 0.04) return GREY
  const tone = (n: number): Tone => {
    const { a, b, count } = bins[n]
    return { hue: ((Math.atan2(b, a) * 180) / Math.PI + 360) % 360, chroma: Math.min(0.17, Math.max(0.08, (Math.hypot(a, b) / count) * 1.1)) }
  }
  const order = bins.map((_, n) => n).sort((x, y) => bins[y].weight - bins[x].weight)
  const main = tone(order[0])
  const apart = order.find((n) => {
    const gap = Math.abs(n - order[0])
    return Math.min(gap, BINS - gap) >= 3 && bins[n].weight > bins[order[0]].weight * 0.15
  })
  return { main, second: apart === undefined ? { ...main, hue: (main.hue + 40) % 360 } : tone(apart) }
}

/** The same hue at a button-friendly lightness, as "#rrggbb". */
function hex({ hue, chroma }: Tone, light: number) {
  const canvas = document.createElement('canvas')
  canvas.width = canvas.height = 1
  const context = canvas.getContext('2d', { willReadFrequently: true })!
  context.fillStyle = `oklch(${light} ${chroma} ${hue})`
  context.fillRect(0, 0, 1, 1)
  const [r, g, b] = context.getImageData(0, 0, 1, 1).data
  return `#${[r, g, b].map((v) => v.toString(16).padStart(2, '0')).join('')}`
}

export function coloursFromImage(url: string): Promise<{ accent: string; accent2: string }> {
  return new Promise((resolve, reject) => {
    const image = new Image()
    image.onload = () => {
      const canvas = document.createElement('canvas')
      canvas.width = canvas.height = 64
      const context = canvas.getContext('2d', { willReadFrequently: true })!
      context.drawImage(image, 0, 0, 64, 64)
      const { main, second } = paletteOf(context.getImageData(0, 0, 64, 64).data)
      resolve({ accent: hex(main, 0.78), accent2: hex(second, 0.64) })
    }
    image.onerror = () => reject(new Error('The picture could not be read'))
    image.src = url
  })
}
