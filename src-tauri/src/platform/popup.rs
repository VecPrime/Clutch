//! A small notice over the game, drawn with plain GDI so no WebView is needed. It never takes focus
//! or clicks, and capture leaves it out. Exclusive fullscreen games may draw over it.

use std::sync::atomic::{AtomicU32, Ordering};

use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect, GetMonitorInfoW, MonitorFromWindow,
    SelectObject, SetBkMode, SetTextColor, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DT_END_ELLIPSIS, DT_LEFT,
    DT_SINGLELINE, DT_VCENTER, FF_DONTCARE, FW_SEMIBOLD, MONITORINFO, MONITOR_DEFAULTTOPRIMARY, OUT_DEFAULT_PRECIS, PAINTSTRUCT, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetForegroundWindow, GetMessageW, GetWindowLongPtrW,
    PostQuitMessage, RegisterClassW, SetLayeredWindowAttributes, SetTimer, SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, GWLP_USERDATA, HWND_TOPMOST, LWA_ALPHA, MSG, SWP_NOACTIVATE, SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE, WM_DESTROY,
    WM_PAINT, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

/// Only the newest notice stays up.
static NEWEST: AtomicU32 = AtomicU32::new(0);

struct Notice {
    text: Vec<u16>,
    number: u32,
    ticks: u32,
    scale: f32,
}

/// Colours are 0x00BBGGRR.
const BACK: COLORREF = COLORREF(0x0012_1010);
const LIME: COLORREF = COLORREF(0x003C_F5C4);
const INK: COLORREF = COLORREF(0x00EE_ECEC);

unsafe extern "system" fn handle(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let notice = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Notice;
    match message {
        WM_PAINT if !notice.is_null() => {
            let notice = &mut *notice;
            let px = |v: f32| (v * notice.scale) as i32;
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            let mut all = RECT::default();
            let _ = GetClientRect(hwnd, &mut all);
            let back = CreateSolidBrush(BACK);
            let lime = CreateSolidBrush(LIME);
            FillRect(dc, &all, back);
            FillRect(dc, &RECT { right: px(5.0), ..all }, lime);
            let font = CreateFontW(-px(16.0), 0, 0, 0, FW_SEMIBOLD.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY, FF_DONTCARE.0 as u32, w!("Segoe UI"));
            let old = SelectObject(dc, font.into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, INK);
            let mut space = RECT { left: px(18.0), right: all.right - px(10.0), ..all };
            let mut text = notice.text.clone();
            DrawTextW(dc, &mut text, &mut space, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            SelectObject(dc, old);
            let _ = DeleteObject(font.into());
            let _ = DeleteObject(back.into());
            let _ = DeleteObject(lime.into());
            let _ = EndPaint(hwnd, &paint);
            LRESULT(0)
        }
        WM_TIMER if !notice.is_null() => {
            let notice = &mut *notice;
            notice.ticks += 1;
            // 2.2 seconds solid, then a short fade.
            if notice.number != NEWEST.load(Ordering::Relaxed) || notice.ticks > 90 {
                let _ = DestroyWindow(hwnd);
            } else if notice.ticks > 73 {
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), ((90 - notice.ticks) * 14) as u8, LWA_ALPHA);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

pub fn popup(text: &str) {
    let number = NEWEST.fetch_add(1, Ordering::Relaxed) + 1;
    let text: Vec<u16> = text.encode_utf16().collect();
    std::thread::spawn(move || unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return };
        let class = WNDCLASSW { lpfnWndProc: Some(handle), hInstance: module.into(), lpszClassName: w!("ClutchNotice"), ..Default::default() };
        // Fails harmlessly once the class exists.
        RegisterClassW(&class);
        // The screen the game is on.
        let front = GetForegroundWindow();
        let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromWindow(front, MONITOR_DEFAULTTOPRIMARY), &mut monitor);
        let style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
        let Ok(hwnd) = CreateWindowExW(style, class.lpszClassName, w!("Clutch"), WS_POPUP, monitor.rcMonitor.left, monitor.rcMonitor.top, 1, 1, None, None, Some(module.into()), None) else { return };
        let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
        let (width, height, gap) = ((300.0 * scale) as i32, (52.0 * scale) as i32, (24.0 * scale) as i32);
        let mut notice = Box::new(Notice { text, number, ticks: 0, scale });
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, &mut *notice as *mut Notice as isize);
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 240, LWA_ALPHA);
        let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), monitor.rcMonitor.right - width - gap, monitor.rcMonitor.top + gap, width, height, SWP_NOACTIVATE);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(Some(hwnd), 1, 30, None);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }
    });
}
