use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use eframe::egui;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, VK_F8,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, Result, w};

use crate::Settings;
use crate::tray::{self, WM_TRAY};

pub const keys: &str = "Ctrl+Shift+F8";

const WM_REFRESH: u32 = WM_APP;

struct Flags {
    visible: AtomicBool,
    quitting: AtomicBool,
}

pub struct Overlay {
    hwnd: isize,
    editor: isize,
    flags: Arc<Flags>,
    tx: Sender<Settings>,
    pub hotkey_ok: bool,
    pub tray_ok: bool,
}

impl Overlay {
    // Gets its own thread so the crosshair and hotkey keep working while the editor is hidden.
    pub fn start(settings: Settings, ctx: egui::Context, editor: isize) -> Result<Self> {
        let flags = Arc::new(Flags {
            visible: AtomicBool::new(true),
            quitting: AtomicBool::new(false),
        });
        let (tx, rx) = channel();
        let (ready_tx, ready_rx) = channel();

        let shared = flags.clone();
        thread::spawn(move || {
            let hwnd = match create_window() {
                Ok(hwnd) => hwnd,
                Err(error) => {
                    let _ = ready_tx.send(Err(error));
                    return;
                }
            };
            let modifiers = MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT;
            let hotkey = unsafe { RegisterHotKey(Some(hwnd), 1, modifiers, VK_F8.0.into()) };
            let tray_ok = tray::add(hwnd);
            let _ = ready_tx.send(Ok((hwnd.0 as isize, hotkey.is_ok(), tray_ok)));
            run(hwnd, to_hwnd(editor), settings, rx, &shared, &ctx);
        });

        let (hwnd, hotkey_ok, tray_ok) = ready_rx.recv().expect("overlay thread panicked")?;
        Ok(Self {
            hwnd,
            editor,
            flags,
            tx,
            hotkey_ok,
            tray_ok,
        })
    }

    pub fn update(&self, settings: Settings) {
        let _ = self.tx.send(settings);
        self.refresh();
    }

    pub fn visible(&self) -> bool {
        self.flags.visible.load(Ordering::Relaxed)
    }

    pub fn set_visible(&self, visible: bool) {
        self.flags.visible.store(visible, Ordering::Relaxed);
        self.refresh();
    }

    pub fn hide_editor(&self) {
        let _ = unsafe { ShowWindowAsync(to_hwnd(self.editor), SW_HIDE) };
    }

    pub fn quitting(&self) -> bool {
        self.flags.quitting.load(Ordering::Relaxed)
    }

    fn refresh(&self) {
        post(to_hwnd(self.hwnd), WM_REFRESH);
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        tray::remove(to_hwnd(self.hwnd));
    }
}

fn to_hwnd(handle: isize) -> HWND {
    HWND(handle as *mut c_void)
}

fn post(hwnd: HWND, message: u32) {
    let _ = unsafe { PostMessageW(Some(hwnd), message, WPARAM(0), LPARAM(0)) };
}

#[derive(Clone, PartialEq)]
pub struct Monitor {
    pub name: String,
    pub primary: bool,
    rect: RECT,
}

impl Monitor {
    pub fn label(&self) -> String {
        let name = self.name.trim_start_matches(r"\\.\");
        let width = self.rect.right - self.rect.left;
        let height = self.rect.bottom - self.rect.top;
        format!("{name} ({width}x{height})")
    }
}

pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn collect(
        handle: HMONITOR,
        _: HDC,
        _: *mut RECT,
        list: LPARAM,
    ) -> BOOL {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        unsafe {
            if GetMonitorInfoW(handle, &mut info as *mut _ as *mut MONITORINFO).as_bool() {
                let end = info.szDevice.iter().position(|&c| c == 0);
                let name = &info.szDevice[..end.unwrap_or(info.szDevice.len())];
                (*(list.0 as *mut Vec<Monitor>)).push(Monitor {
                    name: String::from_utf16_lossy(name),
                    primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                    rect: info.monitorInfo.rcMonitor,
                });
            }
        }
        true.into()
    }

    let mut found: Vec<Monitor> = Vec::new();
    unsafe {
        let list = LPARAM(&mut found as *mut _ as isize);
        let _ = EnumDisplayMonitors(None, None, Some(collect), list);
    }
    found
}

// Uses the primary monitor if the chosen one got unplugged.
pub fn find_monitor<'a>(monitors: &'a [Monitor], name: Option<&str>) -> Option<&'a Monitor> {
    monitors
        .iter()
        .find(|monitor| Some(monitor.name.as_str()) == name)
        .or_else(|| monitors.iter().find(|monitor| monitor.primary))
}

fn target_monitor(settings: &Settings) -> Option<Monitor> {
    find_monitor(&monitors(), settings.monitor.as_deref()).cloned()
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        // Tray events are sent straight here, so queue them for the message loop.
        if message == WM_TRAY {
            let _ = PostMessageW(Some(hwnd), WM_TRAY, wparam, lparam);
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, message, wparam, lparam)
    }
}

fn create_window() -> Result<HWND> {
    unsafe {
        let class = w!("OpenCrosshairOverlay");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            lpszClassName: class,
            ..Default::default()
        });
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class,
            w!("OpenCrosshair overlay"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )
    }
}

fn run(
    hwnd: HWND,
    editor: HWND,
    mut settings: Settings,
    rx: Receiver<Settings>,
    flags: &Flags,
    ctx: &egui::Context,
) {
    let visible = &flags.visible;
    let taskbar = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    let mut monitor = target_monitor(&settings);
    draw(hwnd, &settings, monitor.as_ref());
    show(hwnd, visible);

    unsafe { SetTimer(Some(hwnd), 1, 1000, None) };

    let mut message = MSG::default();
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        match message.message {
            WM_REFRESH => {
                if let Some(latest) = rx.try_iter().last() {
                    settings = latest;
                    monitor = target_monitor(&settings);
                    draw(hwnd, &settings, monitor.as_ref());
                }
                show(hwnd, visible);
            }
            WM_HOTKEY => toggle(hwnd, visible, ctx),
            WM_TRAY => {
                let action = match message.lParam.0 as u32 {
                    WM_LBUTTONUP => Some(tray::Action::OpenEditor),
                    WM_RBUTTONUP => tray::show_menu(hwnd, visible.load(Ordering::Relaxed)),
                    _ => continue,
                };
                match action {
                    Some(tray::Action::OpenEditor) => open_editor(editor),
                    Some(tray::Action::ToggleCrosshair) => toggle(hwnd, visible, ctx),
                    Some(tray::Action::Quit) => {
                        flags.quitting.store(true, Ordering::Relaxed);
                        // A hidden window doesn't get to process its close event.
                        open_editor(editor);
                        post(editor, WM_CLOSE);
                    }
                    None => {}
                }
                // The open menu swallows messages, so catch up on any we missed.
                post(hwnd, WM_REFRESH);
            }
            WM_TIMER => {
                let current = target_monitor(&settings);
                if current != monitor {
                    monitor = current;
                    draw(hwnd, &settings, monitor.as_ref());
                }
                // Other always-on-top windows can cover us, so climb back up.
                show(hwnd, visible);
            }
            // Explorer restarted and forgot our icon.
            id if id == taskbar => {
                tray::add(hwnd);
            }
            _ => unsafe {
                DispatchMessageW(&message);
            },
        }
    }
}

fn toggle(hwnd: HWND, visible: &AtomicBool, ctx: &egui::Context) {
    visible.fetch_xor(true, Ordering::Relaxed);
    show(hwnd, visible);
    ctx.request_repaint();
}

fn open_editor(editor: HWND) {
    unsafe {
        let command = if IsIconic(editor).as_bool() {
            SW_RESTORE
        } else {
            SW_SHOW
        };
        let _ = ShowWindow(editor, command);
        let _ = SetForegroundWindow(editor);
    }
}

fn show(hwnd: HWND, visible: &AtomicBool) {
    let visibility = if visible.load(Ordering::Relaxed) {
        SWP_SHOWWINDOW
    } else {
        SWP_HIDEWINDOW
    };
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | visibility;
    let _ = unsafe { SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags) };
}

fn draw(hwnd: HWND, settings: &Settings, monitor: Option<&Monitor>) {
    let Some(monitor) = monitor else { return };
    let scale = settings.scale as usize;
    let side = settings.crosshair.size() * scale;
    let side_px = side as i32;
    let position = POINT {
        x: (monitor.rect.left + monitor.rect.right - side_px) / 2 + settings.offset_x,
        y: (monitor.rect.top + monitor.rect.bottom - side_px) / 2 + settings.offset_y,
    };

    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: side_px,
            biHeight: -side_px, // negative means top row first
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
        ..Default::default()
    };

    unsafe {
        let dc = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        if let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            let pixels = std::slice::from_raw_parts_mut(bits as *mut [u8; 4], side * side);
            for (index, pixel) in pixels.iter_mut().enumerate() {
                let (x, y) = (index % side, index / side);
                *pixel = bgra(settings.crosshair.get(x / scale, y / scale));
            }

            let previous = SelectObject(dc, bitmap.into());
            let _ = UpdateLayeredWindow(
                hwnd,
                None,
                Some(&position),
                Some(&SIZE {
                    cx: side_px,
                    cy: side_px,
                }),
                Some(dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            SelectObject(dc, previous);
            let _ = DeleteObject(bitmap.into());
        }
        let _ = DeleteDC(dc);
    }
}

pub fn bgra([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    let multiply = |channel: u8| (channel as u16 * a as u16 / 255) as u8;
    [multiply(b), multiply(g), multiply(r), a]
}
