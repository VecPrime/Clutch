export type Encoder = 'auto' | 'nvenc' | 'amf' | 'qsv' | 'x264'
export type Codec = 'h264' | 'hevc' | 'av1'
export type RateMode = 'cqp' | 'vbr' | 'cbr'
export type Layout = 'blur' | 'crop' | 'split'

export type Preset = 'performance' | 'balanced' | 'quality'
export interface Video { preset: Preset; height: number; fps: number; rateMode: RateMode; mbps: number; cq: number; keyframeSecs: number; codec: Codec }
export interface Profile { exe: string; name: string; video: Video }
export interface Hotkeys { short: string; long: string; record: string; marker: string }

export interface Settings {
  video: Video
  profiles: Profile[]
  encoder: Encoder
  bufferMode: 'ram' | 'disk'
  bufferSecs: number
  shortSecs: number
  longSecs: number
  hotkeys: Hotkeys
  recordGameAudio: boolean
  recordVoice: boolean
  voiceApps: string[]
  recordMic: boolean
  micDevice: string
  noiseSuppression: boolean
  pushToTalk: string
  excludedApps: string[]
  games: string[]
  recordDesktop: boolean
  pauseOnBattery: boolean
  pauseWhileEditing: boolean
  pauseProtected: boolean
  folder: string
  autoDelete: boolean
  capGb: number
  chime: boolean
  popup: boolean
  copyDiscord: boolean
  autoCs2: boolean
  autoDota: boolean
  autoLeague: boolean
  autoSave: boolean
  pad: 'off' | 'viewY' | 'viewRb' | 'sticks'
  recap: boolean
  setupDone: boolean
}

export interface Status {
  recording: boolean
  manual: boolean
  pausedByUser: boolean
  detail: string
  game: string
  encoder: string
  bufferedSecs: number
}

export type Caps = Partial<Record<Encoder, Codec[]>>
export interface Boot { settings: Settings; status: Status; caps: Caps | null; version: string; autostart: boolean; hotkeyProblems: string[] }
export interface Clip { path: string; name: string; game: string; bytes: number; modified: number; ours: boolean; meta: { starred: boolean; markers: number[]; duration: number; auto?: boolean } }
export interface Recap { game: string; paths: string[] }
export interface Cut { path: string; start: number; end: number }
export interface Opened { info: { duration: number; width: number; height: number; video: string; tracks: string[] }; audio: string[] }
export interface Area { x: number; y: number; w: number; h: number }
export interface ExportJob { path: string; kind: 'trim' | 'discord' | 'vertical' | 'thumbnail'; start: number; end: number; volumes: number[]; limitMb: number; layout: Layout; facecam: Area }
export interface Frames { fps: number; low: number; count: number }
export interface Benchmark { game: string; off: Frames; on: Frames; cpuPercent: number; ramMb: number; error: string }
