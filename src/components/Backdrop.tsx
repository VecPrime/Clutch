import { useEffect } from 'react'
import { useWallpaper } from '../lib/appearance'
import { useStore } from '../lib/store'

/** Everything behind the panels. Nothing above it blurs live, which would cost graphics time. */
export default function Backdrop() {
  const dim = useStore((s) => s.look.dim)
  const blur = useStore((s) => s.look.blur)
  const { url, still, load } = useWallpaper()

  useEffect(() => void load().catch(() => {}), [load])

  return (
    <div className="ambient pointer-events-none absolute inset-0 -z-10 overflow-hidden" aria-hidden>
      {url && (
        <>
          {/* A moving picture is swapped for a still one while you are in your game. */}
          {[url, still].map((src, i) => src && (
            <img key={i} src={src} alt="" className={`picture ${still ? (i ? 'when-idle' : 'when-busy') : 'fade-in'}`} style={{ filter: blur ? `blur(${blur}px)` : undefined }} />
          ))}
          <div className="absolute inset-0" style={{ background: 'var(--bg)', opacity: dim / 100 }} />
        </>
      )}
    </div>
  )
}
