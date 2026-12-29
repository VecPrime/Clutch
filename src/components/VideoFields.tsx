import { useStore } from '../lib/store'
import type { Video } from '../lib/types'
import { Field, NumberInput, Segmented } from './controls'

export default function VideoFields({ video, onChange }: { video: Video; onChange: (v: Video) => void }) {
  const caps = useStore((s) => s.caps)
  const set = (patch: Partial<Video>) => onChange({ ...video, ...patch })
  const hardwareAv1 = Object.values(caps ?? {}).some((c) => c.includes('av1'))
  return (
    <>
      <Field label="Resolution" hint="Never scaled above the game's own size.">
        <Segmented value={video.height} onChange={(height) => set({ height })} options={[{ value: 720, label: '720p' }, { value: 1080, label: '1080p' }, { value: 1440, label: '1440p' }, { value: 2160, label: '4K' }, { value: 0, label: 'Match' }]} />
      </Field>
      <Field label="Frame rate">
        <Segmented value={video.fps} onChange={(fps) => set({ fps })} options={[30, 60, 120].map((v) => ({ value: v, label: `${v} FPS` }))} />
      </Field>
      <Field label="Encoder effort" hint={{ performance: 'Lightest on the game. A little less sharp.', balanced: 'A good picture without much load.', quality: 'Sharpest, and works the encoder hardest.' }[video.preset]}>
        <Segmented value={video.preset} onChange={(preset) => set({ preset })} options={[{ value: 'performance', label: 'Performance' }, { value: 'balanced', label: 'Balanced' }, { value: 'quality', label: 'Quality' }]} />
      </Field>
      <Field label="Codec" hint={video.codec === 'av1' ? 'Some versions of Premiere Pro cannot import AV1.' : video.codec === 'hevc' ? 'The built-in preview needs the HEVC extension from Windows.' : 'Works everywhere.'}>
        <Segmented value={video.codec} onChange={(codec) => set({ codec })} options={[{ value: 'h264', label: 'H.264' }, { value: 'hevc', label: 'H.265' }, { value: 'av1', label: 'AV1', disabled: !hardwareAv1 && video.codec !== 'av1' }]} />
      </Field>
      {video.codec === 'h264' && Object.values(caps ?? {}).some((c) => c.includes('hevc')) && (
        <div className="py-1.5">
          <button type="button" className="btn" onClick={() => set({ codec: 'hevc', mbps: Math.max(2, Math.round(video.mbps * 0.7)) })}>Make files smaller: H.265 at {Math.max(2, Math.round(video.mbps * 0.7))} Mbps</button>
        </div>
      )}
      <Field label="Bitrate mode">
        <Segmented value={video.rateMode} onChange={(rateMode) => set({ rateMode })} options={[{ value: 'vbr', label: 'Capped VBR' }, { value: 'cbr', label: 'CBR' }, { value: 'cqp', label: 'CQP' }]} />
      </Field>
      {video.rateMode === 'cqp'
        ? <Field label="Quality" hint="Lower is sharper and bigger."><NumberInput value={video.cq} min={14} max={40} onChange={(cq) => set({ cq })} /></Field>
        : <Field label="Bitrate"><NumberInput value={video.mbps} min={2} max={150} suffix="Mbps" onChange={(mbps) => set({ mbps })} /></Field>}
      <Field label="Keyframe every" hint="Trims snap to keyframes.">
        <Segmented value={video.keyframeSecs} onChange={(keyframeSecs) => set({ keyframeSecs })} options={[{ value: 1, label: '1 s' }, { value: 2, label: '2 s' }]} />
      </Field>
    </>
  )
}
