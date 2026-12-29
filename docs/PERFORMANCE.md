# Build, package and benchmark

## Build

Needs Windows 10 or 11, Node 22, Rust (MSVC) and the Visual Studio C++ build tools.

```powershell
npm ci
npm run sidecars      # downloads FFmpeg 8.1, its DLLs and PresentMon into src-tauri/binaries
npm run tauri dev     # run it
npm run tauri build   # installer: src-tauri/target/release/bundle/nsis/
cd src-tauri; cargo test -p clipcore   # ffmpeg and ffprobe must be on PATH
```

## Release

1. Add the repository secret `TAURI_SIGNING_PRIVATE_KEY`.
2. `npm version patch`, then push the commit and tag (or publish a release with that tag on GitHub).
3. The workflow tests, builds, signs and attaches the installer and `latest.json`.

## Benchmark

Settings → Benchmark measures average FPS and 1% low in the running game, 30 seconds with recording off and 30 on. The checks below cover the rest.

These are targets to measure, not measured results.

| Check | How | Aim |
|---|---|---|
| Idle in tray, no game | Task Manager, Details: `clutch.exe` | 20–40 MB, no `msedgewebview2.exe` child, about 0% CPU |
| Recording | `clutch.exe` + `ffmpeg.exe` | CPU under a few percent; RAM = app + replay buffer |
| Encoder load | Task Manager GPU, "Video Encode", or `nvidia-smi dmon -s u` | well under saturation |
| Frame times | [PresentMon](https://github.com/GameTechDev/PresentMon), same scene, recording off then on, 3 runs of 60 s each | 1% and 0.1% lows within run-to-run noise |
| Copies | Performance Analyzer or GPUView while recording | no per-frame CPU readback with a hardware encoder |
| Save time | Press the hotkey, watch the clips folder | about a second |
| A/V sync | Record a clap or an on-screen flash with sound, step through frames | within 2 frames |
| Recovery | End `ffmpeg.exe`; press Ctrl+Win+Shift+B | recording resumes by itself |

## Packaging checklist

- [ ] `ffmpeg.exe`, `ffprobe.exe`, `presentmon.exe` and DLLs are beside `clutch.exe`
- [ ] `ffmpeg -h filter=gfxcapture` works from the install folder
- [ ] Clips carry three audio tracks in Premiere, Resolve or CapCut
- [ ] Update from the previous version installs and restarts
- [ ] Uninstall removes the Start with Windows entry
