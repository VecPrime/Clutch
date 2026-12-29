//! Saving from a controller. XInput covers Xbox pads, and others through Steam Input.

use std::time::{Duration, Instant};

use clipcore::settings::Pad;
use windows::Win32::UI::Input::XboxController::{
    XInputGetState, XINPUT_GAMEPAD_BACK, XINPUT_GAMEPAD_LEFT_THUMB, XINPUT_GAMEPAD_RIGHT_SHOULDER, XINPUT_GAMEPAD_RIGHT_THUMB,
    XINPUT_GAMEPAD_Y, XINPUT_STATE,
};

pub fn watch_pad(combo: impl Fn() -> Pad + Send + 'static, pressed: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let mut held = [false; 4];
        let mut connected = [false; 4];
        let mut looked: Option<Instant> = None;
        loop {
            let buttons = match combo() {
                Pad::Off => {
                    std::thread::sleep(Duration::from_secs(1));
                    continue;
                }
                Pad::ViewY => XINPUT_GAMEPAD_BACK.0 | XINPUT_GAMEPAD_Y.0,
                Pad::ViewRb => XINPUT_GAMEPAD_BACK.0 | XINPUT_GAMEPAD_RIGHT_SHOULDER.0,
                Pad::Sticks => XINPUT_GAMEPAD_LEFT_THUMB.0 | XINPUT_GAMEPAD_RIGHT_THUMB.0,
            };
            // Asking an empty slot is slow inside XInput, so those are only tried now and then.
            let search = looked.is_none_or(|t| t.elapsed() > Duration::from_secs(3));
            if search {
                looked = Some(Instant::now());
            }
            for slot in 0..4 {
                if !connected[slot] && !search {
                    continue;
                }
                let mut state = XINPUT_STATE::default();
                connected[slot] = unsafe { XInputGetState(slot as u32, &mut state) } == 0;
                let down = connected[slot] && state.Gamepad.wButtons.0 & buttons == buttons;
                if down && !held[slot] {
                    pressed();
                }
                held[slot] = down;
            }
            std::thread::sleep(if connected.contains(&true) { Duration::from_millis(33) } else { Duration::from_millis(1000) });
        }
    });
}
