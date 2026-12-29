<div align="center">

<img src="src-tauri/icons/128x128.png" width="96" alt="Clutch logo">

# Clutch

**Save the last 30 seconds of your game with one key.**
A lightweight instant-replay clipper for Windows.

[![Latest release](https://img.shields.io/github/v/release/VecPrime/Clutch?style=for-the-badge&color=84cc16&label=download)](https://github.com/VecPrime/Clutch/releases/latest)
[![Build](https://img.shields.io/github/actions/workflow/status/VecPrime/Clutch/build.yml?style=for-the-badge)](https://github.com/VecPrime/Clutch/actions)
![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011-4d7c0f?style=for-the-badge)

<img src="docs/library.png" width="900" alt="The clip library, grouped by game">

</div>

## Highlights

| | |
|---|---|
| ⚡ **Stays on the GPU** | Windows Graphics Capture into NVENC, AMF or Quick Sync. No game hooks. CPU encoding only as a last resort. |
| ⏪ **Instant replay** | The last 15 seconds to 5 minutes, held in memory or on disk. |
| 🔴 **Full recording and markers** | Record a whole match and drop markers on the good parts. |
| 🎧 **Separate audio** | Game, voice chat and microphone on their own tracks. |
| 🎯 **Knows when to work** | Starts with a fullscreen game. Pauses on battery, while an editor renders, or for protected windows. |
| 🪶 **Out of the way** | Closing the window removes it from memory. Recording carries on from the tray. |
| ✂️ **Lossless trim** | A filmstrip timeline, and one click to cut around a marker. |
| 💬 **Discord export** | Fits a clip under 10, 25 or 50 MB. |
| 📱 **9:16 export** | Blurred background, centre crop, or facecam over gameplay. Drag the box onto your camera. |
| 🖼️ **Thumbnails** | Any frame as a 1280×720 picture under 2 MB. |
| 🗂️ **Easy library** | Real game names, rename, copy to clipboard, and star or delete several at once. |
| 🔔 **Clip saved popup** | A small corner notice, so you know it worked. |
| ✅ **First-run check** | A mic level meter and a test clip before your first match. |
| 📊 **Built-in benchmark** | FPS and 1% low in your own game, with recording off and on. |
| 🎮 **Per-game settings** | Resolution, frame rate, bitrate, codec and encoder effort for each game. |
| 🧹 **Your clips are yours** | Nothing is deleted unless you turn it on. Then the oldest clips go to the Recycle Bin, and starred and marked clips stay. |
| 🎨 **Make it yours** | Dark or light, nine colour presets or any colour, your own picture or GIF behind it, panel strength, corners and text size. |
| 🔄 **Auto-update** | New versions are offered inside the app. |

<div align="center"><img src="docs/trimmer.png" width="900" alt="The trimmer with the 9:16 facecam layout"></div>

## Screens

| Settings | Appearance |
|---|---|
| <img src="docs/settings.png" alt="Recorder settings"> | <img src="docs/appearance.png" alt="Colours, background picture and motion"> |

## Install

Download `Clutch_x.y.z_x64-setup.exe` from the [latest release](https://github.com/VecPrime/Clutch/releases/latest) and run it. Everything is included.

The installer is not code-signed, so Windows SmartScreen may warn you: choose **More info → Run anyway**.

## Hotkeys

| Key | Does |
|---|---|
| `Alt+F9` | Save the last 30 seconds |
| `Alt+F10` | Save the last 60 seconds |
| `Alt+F7` | Start or stop a recording |
| `Alt+F8` | Add a marker |

All can be changed in Settings. The NVIDIA overlay uses some of the same keys, so turn its shortcuts off or pick others.

## Good to know

- The microphone is recorded by default. Turn it off, or set push-to-talk, in Settings.
- The replay holds 60 seconds by default, about 235 MB of RAM at 20 Mbps. For longer replays, raise **Keep the last** and the long-replay length in Settings.
- The popup may not show over exclusive fullscreen games.
- The benchmark asks for administrator permission, which frame timing needs on Windows.
- Track 1 holds game sound only, so most players play only that. Premiere, Resolve and CapCut see every track.
- Some games and anti-cheat or protected windows cannot be captured.

## For developers

Frame timing in the benchmark uses [PresentMon](https://github.com/GameTechDev/PresentMon) (MIT, © Intel).

[Architecture](docs/ARCHITECTURE.md) · [Project layout](docs/STRUCTURE.md) · [Build, package and benchmark](docs/PERFORMANCE.md)
