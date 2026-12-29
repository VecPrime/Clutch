import { useRef, type ReactNode } from 'react'
import { Image, Layers, Moon, Palette, RotateCcw, Sparkles, Sun, Trash2 } from 'lucide-react'
import { coloursFromImage } from '../lib/accent'
import { switchTheme, useWallpaper } from '../lib/appearance'
import { ACCENTS, BACKGROUNDS, defaultLook } from '../lib/look'
import { useStore } from '../lib/store'
import { Card, Segmented, Toggle } from '../components/controls'

function Slider({ label, value, min, max, unit, onChange }: { label: string; value: number; min: number; max: number; unit: string; onChange: (n: number) => void }) {
  return (
    <label className="grid grid-cols-[9rem_1fr_3.5rem] items-center gap-3">
      <span>{label}</span>
      <input type="range" min={min} max={max} value={value} onChange={(e) => onChange(Number(e.target.value))} />
      <span className="text-right tabular-nums text-slate-400">{value}{unit}</span>
    </label>
  )
}

function Colour({ label, value, onChange, children }: { label: string; value: string; onChange: (c: string) => void; children?: ReactNode }) {
  return (
    <div className="flex flex-wrap items-center gap-2">
      <span className="w-36">{label}</span>
      {children}
      <input type="color" className="swatch" aria-label={`Custom ${label.toLowerCase()}`} title="Pick any colour" value={value} onChange={(e) => onChange(e.target.value)} />
    </div>
  )
}

export default function Appearance() {
  const look = useStore((s) => s.look)
  const setLook = useStore((s) => s.setLook)
  const toast = useStore((s) => s.toast)
  const { url, set } = useWallpaper()
  const file = useRef<HTMLInputElement>(null)
  const background = look.background[look.theme]
  const paint = (c: string) => setLook({ background: { ...look.background, [look.theme]: c } })

  // A new picture also picks buttons that suit it; the colours can be changed afterwards.
  const choose = async (f: File) => {
    try {
      const chosen = await set(f)
      if (chosen) setLook(await coloursFromImage(chosen))
    } catch (e) {
      toast(e)
    }
  }
  const reset = async () => {
    const { theme, ...look } = defaultLook()
    setLook(look)
    switchTheme(theme)
    await set(null).catch(toast)
  }

  return (
    <div className="h-full overflow-y-auto pr-1">
      <div className="stagger mx-auto flex w-full max-w-3xl flex-col gap-3 pb-1">
        <Card title="Theme and colours" icon={<Palette className="size-4" />}
          aside={<Segmented quiet value={look.theme} onChange={switchTheme} options={[
            { value: 'dark', label: <span className="flex items-center gap-1.5"><Moon className="size-3.5" />Dark</span> },
            { value: 'light', label: <span className="flex items-center gap-1.5"><Sun className="size-3.5" />Light</span> },
          ]} />}>
          <div className="flex flex-col gap-4">
            <div className="grid grid-cols-3 gap-2">
              {ACCENTS.map(([name, accent, accent2]) => {
                const on = look.accent === accent && look.accent2 === accent2
                return (
                  <button key={name} type="button" aria-pressed={on} onClick={() => setLook({ accent, accent2 })} className={`btn !justify-start ${on ? 'btn-on' : ''}`}>
                    <span className="size-5 rounded-full" style={{ background: `linear-gradient(135deg, ${accent}, ${accent2})` }} />{name}
                  </button>
                )
              })}
            </div>
            <Colour label="Main colour" value={look.accent} onChange={(accent) => setLook({ accent })} />
            <Colour label="Second colour" value={look.accent2} onChange={(accent2) => setLook({ accent2 })} />
            <Colour label="Background" value={background} onChange={paint}>
              {BACKGROUNDS[look.theme].map((c) => (
                <button key={c} type="button" aria-label={`Background ${c}`} aria-pressed={background === c} onClick={() => paint(c)}
                  className={`size-7 cursor-pointer rounded-full border transition-transform duration-300 hover:scale-110 ${background === c ? 'scale-110 border-sky-400 ring-2 ring-sky-400' : 'border-slate-400/50'}`} style={{ background: c }} />
              ))}
            </Colour>
          </div>
        </Card>

        <Card title="Background picture" icon={<Image className="size-4" />}>
          <div className="flex flex-col gap-3">
            <div className="flex items-center gap-2">
              <input ref={file} type="file" accept="image/png,image/jpeg,image/gif,image/webp,image/bmp" hidden data-testid="picture" onChange={(e) => { const f = e.target.files?.[0]; if (f) void choose(f); e.target.value = '' }} />
              {url && <img src={url} alt="" className="h-12 w-20 rounded-lg object-cover" />}
              <button type="button" className="btn" onClick={() => file.current?.click()}><Image className="size-4" />{url ? 'Change picture' : 'Choose a picture or GIF'}</button>
              {url && <button type="button" className="btn" onClick={() => set(null).catch(toast)}><Trash2 className="size-4" />Remove</button>}
            </div>
            {url && <>
              <Slider label="Shade over picture" value={look.dim} min={0} max={90} unit="%" onChange={(dim) => setLook({ dim })} />
              <Slider label="Picture blur" value={look.blur} min={0} max={30} unit="px" onChange={(blur) => setLook({ blur })} />
            </>}
          </div>
        </Card>

        <Card title="Panels and text" icon={<Layers className="size-4" />}>
          <div className="flex flex-col gap-3">
            <Slider label="Panel strength" value={look.panel} min={40} max={250} unit="%" onChange={(panel) => setLook({ panel })} />
            <Slider label="Rounded corners" value={look.corners} min={4} max={28} unit="px" onChange={(corners) => setLook({ corners })} />
            <div className="grid grid-cols-[9rem_1fr] items-center gap-3">
              <span>Text size</span>
              <div className="justify-self-start"><Segmented quiet value={look.size} onChange={(size) => setLook({ size })} options={[{ value: 90, label: 'Small' }, { value: 100, label: 'Normal' }, { value: 110, label: 'Large' }]} /></div>
            </div>
          </div>
        </Card>

        <Card title="Motion" icon={<Sparkles className="size-4" />}>
          <div className="flex flex-col gap-1">
            <Toggle label="Animations" hint="Fades, entrances, ripples and the theme change" on={look.animations} onChange={(animations) => setLook({ animations })} />
            <Toggle label="Colour glows" hint="Soft light in your two colours behind the panels" on={look.glow} onChange={(glow) => setLook({ glow })} />
            {look.glow && <Toggle label="Moving background" hint="The glows drift slowly, and rest while you are in a game" on={look.drift} onChange={(drift) => setLook({ drift })} />}
          </div>
        </Card>

        <button type="button" className="btn self-center" onClick={() => void reset()}><RotateCcw className="size-4" />Reset appearance</button>
      </div>
    </div>
  )
}
