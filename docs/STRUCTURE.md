# Project layout

```
clutch/
├─ src/                    React, TypeScript, Tailwind
│  ├─ views/               Library, Trimmer, Profiles, Settings, Appearance
│  ├─ components/          Sidebar, timeline, first-run check, montage, recap, controls
│  └─ lib/                 API, store, appearance
├─ src-tauri/
│  ├─ src/
│  │  ├─ daemon.rs         background controller
│  │  ├─ commands.rs       what the window can ask for
│  │  ├─ hotkeys.rs
│  │  ├─ games.rs          kills and wins from games' live data
│  │  ├─ bench.rs          FPS with recording off and on
│  │  ├─ lib.rs            tray and window teardown
│  │  └─ platform/         Windows calls (other.rs stands in elsewhere)
│  ├─ clipcore/            engine with no UI dependency
│  │  ├─ src/              ffargs, session, mkv, ring, audio, wav, export,
│  │  │                    library, policy, settings, clock, proc,
│  │  │                    names, bench, events
│  │  └─ tests/            end-to-end test with a real FFmpeg
│  └─ binaries/            FFmpeg sidecars and PresentMon (downloaded)
├─ scripts/                fetch sidecars, write latest.json
└─ .github/workflows/      build, test, sign and publish
```
