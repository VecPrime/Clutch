import { convertFileSrc, invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { open } from '@tauri-apps/plugin-dialog'
import type { Benchmark, Boot, Clip, Cut, ExportJob, Opened, Recap, Settings } from './types'

export const api = {
  boot: () => invoke<Boot>('boot'),
  ready: () => invoke('ready'),
  saveSettings: (settings: Settings) => invoke<string[]>('save_settings', { settings }),
  listenHotkeys: (on: boolean) => invoke('listen_hotkeys', { on }),
  setAutostart: (on: boolean) => invoke('set_autostart', { on }),
  action: (name: 'short' | 'long' | 'record' | 'marker' | 'pause') => invoke('action', { name }),
  microphones: () => invoke<string[]>('microphones'),
  runningApps: () => invoke<string[]>('running_apps'),
  listClips: () => invoke<Clip[]>('list_clips'),
  cardPicture: (path: string) => invoke<string>('card_picture', { path }),
  openClip: (path: string) => invoke<Opened>('open_clip', { path }),
  setStarred: (path: string, starred: boolean) => invoke('set_starred', { path, starred }),
  deleteClip: (path: string) => invoke('delete_clip', { path }),
  reveal: (path: string | null) => invoke('reveal', { path }),
  exportClip: (job: ExportJob) => invoke<string>('export_clip', { job }),
  renameClip: (path: string, name: string) => invoke<string>('rename_clip', { path, name }),
  copyClip: (path: string) => invoke('copy_clip', { path }),
  filmstrip: (path: string) => invoke<string>('filmstrip', { path }),
  micMeter: (device: string | null) => invoke('mic_meter', { device }),
  testClip: () => invoke<string | null>('test_clip'),
  connectGame: (game: 'cs2' | 'dota', on: boolean) => invoke('connect_game', { game, on }),
  takeRecap: () => invoke<Recap | null>('take_recap'),
  montage: (cuts: Cut[], vertical: 'blur' | 'crop' | null) => invoke<string>('montage', { cuts, vertical }),
  startBenchmark: () => invoke('start_benchmark'),
  lastBenchmark: () => invoke<Benchmark | null>('last_benchmark'),
  checkUpdate: () => invoke<string | null>('check_update'),
  installUpdate: () => invoke('install_update'),
  fileUrl: (path: string) => convertFileSrc(path),
  on: <T,>(event: string, run: (payload: T) => void) => listen<T>(event, (e) => run(e.payload)),
  chooseFolder: async () => (await open({ directory: true })) as string | null,
  window: () => (isTauri() ? getCurrentWindow() : null),
}
