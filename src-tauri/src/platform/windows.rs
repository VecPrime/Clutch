use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

use clipcore::audio::{Cursor, CHANNELS};
use clipcore::clock::now_us;
use clipcore::ffargs::Source;
use clipcore::policy::Window;
use clipcore::session::Shared;
use wasapi::{AudioClient, DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};
use windows::core::{PCWSTR, PWSTR};
use windows::Wdk::Graphics::Direct3D::{D3DKMTSetProcessSchedulingPriorityClass, D3DKMT_SCHEDULINGPRIORITYCLASS_BELOW_NORMAL};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Threading::{
    AvSetMmThreadCharacteristicsW, GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, SetPriorityClass,
    BELOW_NORMAL_PRIORITY_CLASS, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EnumWindows, GetClientRect, GetForegroundWindow, GetMessageW, GetWindowDisplayAffinity, GetWindowRect,
    GetWindowLongW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsZoomed, GWL_STYLE, WS_CAPTION, IsWindowVisible, TranslateMessage, EVENT_SYSTEM_FOREGROUND,
    EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, MSG, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
};

use super::AudioPlan;

// ---- Foreground window -------------------------------------------------------------------

static CHANGED: OnceLock<Mutex<Box<dyn Fn() + Send>>> = OnceLock::new();

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, _: u32, _: HWND, object: i32, _: i32, _: u32, _: u32) {
    // Object 0 is the window itself, not a control inside it.
    if object == 0 {
        if let Some(changed) = CHANGED.get() {
            (changed.lock().unwrap())();
        }
    }
}

/// Calls back the moment another window comes forward or is minimised. No polling.
pub fn watch_foreground(changed: impl Fn() + Send + 'static) {
    let _ = CHANGED.set(Mutex::new(Box::new(changed)));
    std::thread::spawn(|| unsafe {
        let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
        let _a = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_event), 0, 0, flags);
        let _b = SetWinEventHook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND, None, Some(on_event), 0, 0, flags);
        // Out-of-context hooks are delivered through this thread's message loop.
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}

fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 1024];
        let mut len = buffer.len() as u32;
        let got = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut len);
        let _ = CloseHandle(process);
        got.ok()?;
        Some(String::from_utf16_lossy(&buffer[..len as usize]))
    }
}

fn describe(hwnd: HWND) -> Option<Window> {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        // Anti-cheat may refuse even this limited query; such a game has no name, so skip it.
        let exe = process_path(pid)?.rsplit('\\').next()?.to_string();
        let mut title = [0u16; 256];
        let n = GetWindowTextW(hwnd, &mut title).max(0) as usize;
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &mut rect).ok()?;
        // Capture covers the inside of the window, so size the video from that.
        let mut client = RECT::default();
        if GetClientRect(hwnd, &mut client).is_err() || client.right <= 0 {
            client = rect;
        }
        let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut monitor);
        let m = monitor.rcMonitor;
        let mut affinity = 0;
        let protected = GetWindowDisplayAffinity(hwnd, &mut affinity).is_ok() && affinity != 0;
        Some(Window {
            handle: hwnd.0 as u64,
            pid,
            exe,
            title: String::from_utf16_lossy(&title[..n]),
            width: (client.right - client.left).max(0) as u32,
            height: (client.bottom - client.top).max(0) as u32,
            // A maximised window with a title bar also covers the screen when the taskbar hides itself.
            fullscreen: rect.left <= m.left && rect.top <= m.top && rect.right >= m.right && rect.bottom >= m.bottom
                && !(IsZoomed(hwnd).as_bool() && GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0),
            minimized: IsIconic(hwnd).as_bool(),
            protected,
        })
    }
}

pub fn foreground_window() -> Option<Window> {
    let hwnd = unsafe { GetForegroundWindow() };
    (!hwnd.is_invalid()).then(|| describe(hwnd)).flatten()
}

pub fn desktop_source() -> Source {
    unsafe {
        let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(monitor, &mut info);
        let r = info.rcMonitor;
        Source::Monitor { handle: monitor.0 as u64, width: (r.right - r.left) as u32, height: (r.bottom - r.top) as u32 }
    }
}

pub fn window_source(w: &Window) -> Source {
    Source::Window { handle: w.handle, width: w.width, height: w.height }
}

// ---- System ------------------------------------------------------------------------------

pub fn on_battery() -> bool {
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status).is_ok() && status.ACLineStatus == 0 }
}

pub fn cpu_time_ms(pid: u32) -> Option<u64> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut created, mut exited, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        let got = GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user);
        let _ = CloseHandle(process);
        got.ok()?;
        let ms = |t: FILETIME| (((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64) / 10_000;
        Some(ms(kernel) + ms(user))
    }
}

/// Puts the encoder behind the game for both processor and graphics card time.
pub fn yield_to_game(pid: u32) {
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return };
        let _ = SetPriorityClass(process, BELOW_NORMAL_PRIORITY_CLASS);
        let _ = D3DKMTSetProcessSchedulingPriorityClass(process, D3DKMT_SCHEDULINGPRIORITYCLASS_BELOW_NORMAL);
        let _ = CloseHandle(process);
    }
}

/// (process id, parent id, executable name) for everything running.
fn processes() -> Vec<(u32, u32, String)> {
    let mut list = Vec::new();
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return list };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            let n = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            list.push((entry.th32ProcessID, entry.th32ParentProcessID, String::from_utf16_lossy(&entry.szExeFile[..n])));
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _: windows::core::Result<()> = CloseHandle(snapshot);
    }
    list
}

/// The top process of each running copy of an app; capturing its tree covers the helpers.
pub fn running(exe: &str) -> bool {
    processes().iter().any(|p| p.2.eq_ignore_ascii_case(exe))
}

pub fn roots(exe: &str) -> Vec<u32> {
    let all = processes();
    let names: HashMap<u32, &str> = all.iter().map(|p| (p.0, p.2.as_str())).collect();
    all.iter()
        .filter(|p| p.2.eq_ignore_ascii_case(exe) && !names.get(&p.1).is_some_and(|n| n.eq_ignore_ascii_case(exe)))
        .map(|p| p.0)
        .collect()
}

unsafe extern "system" fn collect(hwnd: HWND, list: LPARAM) -> windows::core::BOOL {
    if IsWindowVisible(hwnd).as_bool() {
        let list = &mut *(list.0 as *mut Vec<String>);
        if let Some(w) = describe(hwnd) {
            if !w.title.is_empty() && !list.contains(&w.exe) {
                list.push(w.exe);
            }
        }
    }
    true.into()
}

/// Apps with a window open, to choose from in the settings.
pub fn running_apps() -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut list as *mut _ as isize));
    }
    list.retain(|e| !e.eq_ignore_ascii_case("clutch.exe"));
    list.sort_by_key(|s| s.to_lowercase());
    list
}

pub fn play_sound(wav: &'static [u8]) {
    unsafe {
        let _ = PlaySoundW(PCWSTR(wav.as_ptr().cast()), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
}

// ---- Audio -------------------------------------------------------------------------------

pub fn microphones() -> Vec<String> {
    std::thread::spawn(|| {
        let _ = wasapi::initialize_mta();
        let names = || -> Result<Vec<String>, wasapi::WasapiError> {
            let devices = DeviceEnumerator::new()?.get_device_collection(&Direction::Capture)?;
            (0..devices.get_nbr_devices()?).map(|i| devices.get_device_at_index(i)?.get_friendlyname()).collect()
        };
        names().unwrap_or_default()
    })
    .join()
    .unwrap_or_default()
}

/// Listens to the microphone until `stop`, reporting the loudest sample about 40 times a second.
pub fn mic_meter(device: String, stop: Arc<AtomicBool>, level: impl Fn(Result<f32, String>) + Send + 'static) {
    std::thread::spawn(move || {
        let _ = wasapi::initialize_mta();
        let listen = || -> Result<(), Error> {
            let client = open(&Input::Microphone(device))?;
            let event = client.set_get_eventhandle()?;
            let capture = client.get_audiocaptureclient()?;
            client.start_stream()?;
            let (mut peak, mut bytes, mut sent) = (0u16, VecDeque::new(), now_us());
            while !stop.load(Ordering::Relaxed) {
                let _ = event.wait_for_event(25);
                while capture.get_next_packet_size()?.unwrap_or(0) > 0 {
                    bytes.clear();
                    let info = capture.read_from_device_to_deque(&mut bytes)?;
                    if !info.flags.silent {
                        for b in bytes.make_contiguous().chunks_exact(2) {
                            peak = peak.max(i16::from_le_bytes([b[0], b[1]]).unsigned_abs());
                        }
                    }
                }
                if now_us() - sent >= 25_000 {
                    level(Ok(f32::from(peak) / 32768.0));
                    (peak, sent) = (0, now_us());
                }
            }
            client.stop_stream()?;
            Ok(())
        };
        if let Err(e) = listen() {
            level(Err(format!("The microphone could not be opened: {e}")));
        }
    });
}

#[derive(Clone)]
enum Input {
    Process { pid: u32, include: bool },
    Speakers,
    Microphone(String),
}

type Error = Box<dyn std::error::Error>;

fn open(input: &Input) -> Result<AudioClient, Error> {
    let format = WaveFormat::new(16, 16, &SampleType::Int, 48_000, CHANNELS, None);
    let mode = StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: 2_000_000 };
    let mut client = match input {
        Input::Process { pid, include } => AudioClient::new_application_loopback_client(*pid, *include)?,
        Input::Speakers => DeviceEnumerator::new()?.get_default_device(&Direction::Render)?.get_iaudioclient()?,
        Input::Microphone(name) => {
            let enumerator = DeviceEnumerator::new()?;
            let chosen = enumerator.get_device_collection(&Direction::Capture).and_then(|c| c.get_device_with_name(name));
            match chosen {
                Ok(device) => device,
                Err(_) => enumerator.get_default_device(&Direction::Capture)?,
            }
            .get_iaudioclient()?
        }
    };
    client.initialize_client(&format, &Direction::Capture, &mode)?;
    Ok(client)
}

fn key_down(code: i32) -> bool {
    unsafe { GetAsyncKeyState(code) as u16 & 0x8000 != 0 }
}

/// Virtual key code for a push-to-talk key name.
fn key_code(name: &str) -> Option<i32> {
    let name = name.to_ascii_uppercase();
    match name.as_str() {
        "MOUSE4" => Some(0x05),
        "MOUSE5" => Some(0x06),
        "CAPSLOCK" => Some(0x14),
        "SHIFT" => Some(0x10),
        "CONTROL" | "CTRL" => Some(0x11),
        "ALT" => Some(0x12),
        _ if name.len() == 1 => name.bytes().next().filter(u8::is_ascii_alphanumeric).map(i32::from),
        _ => name.strip_prefix('F').and_then(|n| n.parse::<i32>().ok()).filter(|n| (1..=24).contains(n)).map(|n| 0x6F + n),
    }
}

fn record(input: Input, track: usize, talk_key: Option<i32>, shared: &Shared, stop: &AtomicBool) -> Result<(), Error> {
    let client = open(&input)?;
    let event = client.set_get_eventhandle()?;
    let capture = client.get_audiocaptureclient()?;
    client.start_stream()?;
    let mut cursor = Cursor::default();
    let mut bytes = VecDeque::new();
    let mut released_at = 0;
    while !stop.load(Ordering::Relaxed) {
        // A quiet source sends nothing at all, so a timeout here is normal.
        let _ = event.wait_for_event(100);
        while capture.get_next_packet_size()?.unwrap_or(0) > 0 {
            bytes.clear();
            let info = capture.read_from_device_to_deque(&mut bytes)?;
            let mut samples: Vec<i16> = bytes.make_contiguous().chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
            let frames = samples.len() / CHANNELS;
            // WASAPI stamps packets with the performance counter, in 100 ns units.
            let stamp = if info.flags.timestamp_error || info.timestamp == 0 {
                now_us() - frames as i64 * 1_000_000 / 48_000
            } else {
                (info.timestamp / 10) as i64
            };
            if info.flags.silent {
                samples.fill(0);
            }
            if let Some(key) = talk_key {
                if key_down(key) {
                    released_at = now_us();
                } else if now_us() - released_at > 200_000 {
                    samples.fill(0);
                }
            }
            let at = cursor.place(stamp, frames);
            shared.audio.lock().unwrap().mix(track, at, &samples);
        }
    }
    client.stop_stream()?;
    Ok(())
}

pub struct AudioCapture {
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
}

impl Drop for AudioCapture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

/// One thread per source, each mixing into its track.
pub fn start_audio(plan: AudioPlan, shared: Arc<Shared>) -> AudioCapture {
    let mut sources: Vec<(Input, usize, Option<i32>)> = Vec::new();
    if plan.game {
        let input = match plan.game_pid {
            Some(pid) => Input::Process { pid, include: true },
            // On the desktop: everything, or everything except one app.
            None => match plan.leave_out.as_deref().and_then(|exe| roots(exe).first().copied()) {
                Some(pid) => Input::Process { pid, include: false },
                None => Input::Speakers,
            },
        };
        sources.push((input, 0, None));
    }
    for &pid in &plan.voice_pids {
        // Skip the game itself, so it is never doubled.
        if Some(pid) != plan.game_pid {
            sources.push((Input::Process { pid, include: true }, 1, None));
        }
    }
    if plan.mic {
        sources.push((Input::Microphone(plan.mic_device.clone()), 2, key_code(&plan.push_to_talk)));
    }

    let stop = Arc::new(AtomicBool::new(false));
    let threads = sources
        .into_iter()
        .map(|(input, track, talk)| {
            let (shared, stop) = (shared.clone(), stop.clone());
            std::thread::spawn(move || {
                let _ = wasapi::initialize_mta();
                let mut task = 0;
                // Multimedia scheduling keeps capture regular while the game loads the processor.
                unsafe {
                    let _: windows::core::Result<HANDLE> = AvSetMmThreadCharacteristicsW(windows::core::w!("Capture"), &mut task);
                }
                // A device unplugged mid-game is retried rather than lost for the session.
                while !stop.load(Ordering::Relaxed) {
                    if let Err(e) = record(input.clone(), track, talk, &shared, &stop) {
                        eprintln!("audio track {track}: {e}");
                        std::thread::sleep(Duration::from_secs(2));
                    }
                }
            })
        })
        .collect();
    AudioCapture { stop, threads }
}
