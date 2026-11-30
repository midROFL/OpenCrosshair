use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use crate::app::green;
use crate::crosshair::{Crosshair, Preset};
use crate::{overlay, title};

pub const WM_TRAY: u32 = WM_APP + 1;

const size: usize = 32;

pub enum Action {
    OpenEditor,
    ToggleCrosshair,
    Quit,
}

pub fn add(hwnd: HWND) -> bool {
    let mut icon = NOTIFYICONDATAW {
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: create_icon(),
        ..icon_data(hwnd)
    };
    for (target, unit) in icon.szTip.iter_mut().zip(title.encode_utf16()) {
        *target = unit;
    }
    unsafe {
        let added = Shell_NotifyIconW(NIM_ADD, &icon).as_bool();
        // The shell keeps its own copy.
        let _ = DestroyIcon(icon.hIcon);
        added
    }
}

pub fn remove(hwnd: HWND) {
    let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd)) };
}

pub fn show_menu(hwnd: HWND, visible: bool) -> Option<Action> {
    let label = if visible {
        w!("Hide crosshair")
    } else {
        w!("Show crosshair")
    };
    let choice = unsafe {
        let menu = CreatePopupMenu().ok()?;
        let _ = AppendMenuW(menu, MF_STRING, 1, w!("Open editor"));
        let _ = AppendMenuW(menu, MF_STRING, 2, label);
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, 3, w!("Quit"));

        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        // Without this the menu stays open when you click somewhere else.
        let _ = SetForegroundWindow(hwnd);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let choice = TrackPopupMenu(menu, flags, cursor.x, cursor.y, None, hwnd, None);
        let _ = DestroyMenu(menu);
        choice.0
    };

    match choice {
        1 => Some(Action::OpenEditor),
        2 => Some(Action::ToggleCrosshair),
        3 => Some(Action::Quit),
        _ => None,
    }
}

fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    }
}

fn create_icon() -> HICON {
    let crosshair = Crosshair::from_preset(Preset::Cross, size, green);
    let mut pixels = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            pixels.extend(overlay::bgra(crosshair.get(x, y)));
        }
    }
    let mask = [0u8; size * size / 8];
    let side = size as i32;
    unsafe { CreateIcon(None, side, side, 1, 32, mask.as_ptr(), pixels.as_ptr()) }
        .unwrap_or_default()
}
