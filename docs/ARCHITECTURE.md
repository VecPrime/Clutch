# Architecture and data flow

```mermaid
flowchart LR
  subgraph GPU
    G[Game window] --> W[Windows Graphics Capture<br/>BGRA texture]
    W --> C[scale_d3d11<br/>NV12]
    C --> E[NVENC / AMF / QSV]
  end
  subgraph ffmpeg["ffmpeg sidecar, below-normal priority"]
    E --> M[Matroska clusters<br/>to stdout]
  end
  subgraph daemon["Clutch daemon (Rust)"]
    F[Foreground window hook] --> P[Policy: record or pause] --> S[Session control]
    M --> R[(Replay ring<br/>RAM or disk)]
    A[WASAPI: game, voice, mic] --> T[(3-track timeline)]
    Q[QPC clock] --- M
    Q --- A
    R -- hotkey --> D[pending/: video parts + WAV + job]
    T --> D
    D --> X[Mux: video copied, audio to AAC]
  end
  S -. starts and stops .-> ffmpeg
  X --> L[GameName/date_time.mp4]
  L --> UI[WebView2 window, only when open]
```

## Decisions that matter

| Area | What happens |
|---|---|
| Capture and encode | FFmpeg's `gfxcapture` source and hardware encoders, driven by Rust. Frames stay in video memory except with the CPU encoder. |
| NV12 | Capture delivers BGRA; the GPU converts it. If that fails, the encoder is given BGRA and converts itself. |
| Priority | The encoder process runs below normal, with a lowered GPU scheduling priority. MMCSS is used for the audio threads. |
| Clock | Video and audio are both placed on the Windows performance counter. |
| Crash safety | The stream is cut into short self-contained clusters. A save is written to `pending/` first and finished on next start if interrupted. |
| Encoder failure or GPU reset | The session is restarted with back-off; after repeated failures the next encoder is tried. Parts are joined at save time. |
| Idle | The encoder stops 4 s after the game loses focus. The buffer is freed after 10 minutes. |
| Tray | The window is destroyed, not hidden, and rebuilt when opened. |
| Audio privacy | Only the game and the chosen voice apps are captured, so music and browsers are left out. Desktop mode can leave out one app. |
