#![cfg_attr(not(test), windows_subsystem = "windows")]

mod capture;
mod config;
mod dpi;
mod g2;
mod glass;
mod hotkey_guard;
mod icons;
mod ocr;
mod overlay;
mod overlay_draw;
mod pin;
mod scroll_stitch;
mod settings;
mod theme;

use std::{
    cell::RefCell,
    rc::Rc,
    sync::atomic::{AtomicU32, Ordering},
};
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::*,
        System::{Com::*, LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{
            HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
            Input::KeyboardAndMouse::{
                RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_NOREPEAT,
            },
            Shell::{
                Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
                NOTIFYICONDATAW,
            },
            WindowsAndMessaging::*,
        },
    },
};

const TRAY_HOST_CLASS: PCWSTR = w!("MochiShot_TrayHost");
const MUTEX_NAME: PCWSTR = w!("Local\\MochiShot_SingleInstance_Mutex");

const WM_TRAYICON: u32 = WM_APP + 10;
const WM_MOCHI_ACTIVATE_EXIST: u32 = WM_APP + 11;

const TRAY_RETRY_TIMER: usize = 1;
const APP_ICON_RESOURCE_ID: usize = 1;

const HOTKEY_ID_CAPTURE: i32 = 1001;
const HOTKEY_ID_QUICKFULL: i32 = 1002;

const IDM_TRAY_CAPTURE: u32 = 3001;
const IDM_TRAY_QUICKFULL: u32 = 3002;
const IDM_TRAY_SETTINGS: u32 = 3003;
const IDM_TRAY_AUTOSTART: u32 = 3004;
const IDM_TRAY_CLOSEPINS: u32 = 3005;
const IDM_TRAY_EXIT: u32 = 3006;

static TASKBAR_RESTART_MSG: AtomicU32 = AtomicU32::new(0);

struct Com(bool, std::marker::PhantomData<*mut ()>);
impl Com {
    fn new() -> windows::core::Result<Self> {
        unsafe {
            let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            if hr != RPC_E_CHANGED_MODE {
                hr.ok()?;
            }
            Ok(Self(hr.is_ok(), Default::default()))
        }
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() }
        }
    }
}

struct AppRuntime {
    host_hwnd: HWND,
    nid: NOTIFYICONDATAW,
    tray_added: bool,
    config: config::AppConfig,
    overlay: RefCell<overlay::CaptureOverlay>,
    settings: settings::SettingsWindow,
}

thread_local! {
    static APP: RefCell<Option<Rc<RefCell<AppRuntime>>>> = const { RefCell::new(None) };
}

fn fill_wide_tip(dst: &mut [u16; 128], text: &str) {
    dst.fill(0);
    for (i, ch) in text.encode_utf16().take(127).enumerate() {
        dst[i] = ch;
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

impl AppRuntime {
    fn rebind_hotkeys(&mut self, cap: config::HotkeyBinding, full: config::HotkeyBinding) -> bool {
        if self.host_hwnd.is_invalid() {
            return false;
        }
        unsafe {
            let _ = UnregisterHotKey(self.host_hwnd, HOTKEY_ID_CAPTURE);
            let _ = UnregisterHotKey(self.host_hwnd, HOTKEY_ID_QUICKFULL);
            let ok1 = if cap.vk != 0 {
                RegisterHotKey(
                    self.host_hwnd,
                    HOTKEY_ID_CAPTURE,
                    HOT_KEY_MODIFIERS(cap.modifiers) | MOD_NOREPEAT,
                    cap.vk,
                )
                .is_ok()
            } else {
                true
            };
            let ok2 = if full.vk != 0 && full != cap {
                RegisterHotKey(
                    self.host_hwnd,
                    HOTKEY_ID_QUICKFULL,
                    HOT_KEY_MODIFIERS(full.modifiers) | MOD_NOREPEAT,
                    full.vk,
                )
                .is_ok()
            } else {
                true
            };
            self.config.capture_hotkey = cap;
            self.config.pin_clipboard_hotkey = full;
            self.settings.notify_hotkey_status(ok1, ok2);
            self.update_tray_tooltip();
            ok1 && ok2
        }
    }

    fn add_tray_icon(&mut self) {
        unsafe {
            self.tray_added = Shell_NotifyIconW(NIM_ADD, &self.nid).as_bool()
                || Shell_NotifyIconW(NIM_MODIFY, &self.nid).as_bool();
            if self.tray_added {
                let _ = KillTimer(self.host_hwnd, TRAY_RETRY_TIMER);
            } else {
                // Explorer may still be starting at logon.
                SetTimer(self.host_hwnd, TRAY_RETRY_TIMER, 2000, None);
            }
        }
    }

    fn update_tray_tooltip(&mut self) {
        let tip = format!(
            "MochiShot 截图 ({})",
            config::format_hotkey(self.config.capture_hotkey)
        );
        fill_wide_tip(&mut self.nid.szTip, &tip);
        if self.tray_added {
            unsafe {
                let _ = Shell_NotifyIconW(NIM_MODIFY, &self.nid);
            }
        }
    }

    fn show_tray_menu(&mut self) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            let cap_label = to_wide(&format!(
                "区域截图 ({})",
                config::format_hotkey(self.config.capture_hotkey)
            ));
            let full_label = to_wide(&format!(
                "全屏快截 ({})",
                config::format_hotkey(self.config.pin_clipboard_hotkey)
            ));
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                IDM_TRAY_CAPTURE as usize,
                PCWSTR(cap_label.as_ptr()),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                IDM_TRAY_QUICKFULL as usize,
                PCWSTR(full_label.as_ptr()),
            );
            if pin::active_pin_count() > 0 {
                let _ = AppendMenuW(
                    menu,
                    MF_STRING,
                    IDM_TRAY_CLOSEPINS as usize,
                    w!("关闭全部桌面贴图"),
                );
            }
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let enabled = config::load_config().auto_start_on_boot;
            self.settings.update_autostart(enabled);
            let auto_flag = if enabled {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING | MF_UNCHECKED
            };
            let _ = AppendMenuW(
                menu,
                auto_flag,
                IDM_TRAY_AUTOSTART as usize,
                w!("开机自动启动"),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                IDM_TRAY_SETTINGS as usize,
                w!("打开 Mochi 设置中心..."),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                IDM_TRAY_EXIT as usize,
                w!("退出 MochiShot"),
            );

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.host_hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
                pt.x,
                pt.y,
                0,
                self.host_hwnd,
                None,
            )
            .0 as u32;
            let _ = PostMessageW(self.host_hwnd, WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);

            match cmd {
                IDM_TRAY_CAPTURE => {
                    let _ = self.overlay.borrow_mut().start_capture_session();
                }
                IDM_TRAY_QUICKFULL => {
                    let _ = self.overlay.borrow().start_instant_fullscreen_copy();
                }
                IDM_TRAY_CLOSEPINS => {
                    pin::close_all_pin_windows();
                }
                IDM_TRAY_AUTOSTART => {
                    let mut cfg = config::load_config();
                    let next = !enabled;
                    if let Err(err) = config::set_autostart(next) {
                        let message = to_wide(&format!("开机自启更改失败：{err}"));
                        MessageBoxW(
                            self.host_hwnd,
                            PCWSTR(message.as_ptr()),
                            w!("MochiShot"),
                            MB_ICONERROR,
                        );
                    } else {
                        cfg.auto_start_on_boot = next;
                        self.settings.update_autostart(next);
                        let _ = config::save_config(&cfg);
                    }
                }
                IDM_TRAY_SETTINGS => {
                    self.settings.show_or_activate();
                }
                IDM_TRAY_EXIT => {
                    // Release the menu's mutable borrow before WM_DESTROY cleans up the tray.
                    let _ = PostMessageW(self.host_hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                _ => {}
            }
        }
    }
}

unsafe extern "system" fn tray_host_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let restart_msg = TASKBAR_RESTART_MSG.load(Ordering::Relaxed);
    if (restart_msg != 0 && msg == restart_msg) || (msg == WM_TIMER && wparam.0 == TRAY_RETRY_TIMER)
    {
        APP.with(|cell| {
            if let Some(rc) = cell.borrow().as_ref() {
                if let Ok(mut app) = rc.try_borrow_mut() {
                    app.add_tray_icon();
                }
            }
        });
        return LRESULT(0);
    }

    match msg {
        WM_HOTKEY => {
            let id = wparam.0 as i32;
            if !matches!(id, HOTKEY_ID_CAPTURE | HOTKEY_ID_QUICKFULL) {
                return LRESULT(0);
            }
            APP.with(|cell| {
                if let Some(rc) = cell.borrow().as_ref() {
                    if let Ok(app) = rc.try_borrow() {
                        if hotkey_guard::blocked(&app.settings.current_config()) {
                            return;
                        }
                        if id == HOTKEY_ID_CAPTURE {
                            let _ = app.overlay.borrow_mut().start_capture_session();
                        } else if id == HOTKEY_ID_QUICKFULL {
                            let _ = app.overlay.borrow().start_instant_fullscreen_copy();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_TRAYICON => {
            let ev = (lparam.0 & 0xFFFF) as u32;
            if ev == WM_RBUTTONUP || ev == WM_CONTEXTMENU {
                APP.with(|cell| {
                    if let Some(rc) = cell.borrow().as_ref() {
                        let rc = rc.clone();
                        if let Ok(mut app) = rc.try_borrow_mut() {
                            app.show_tray_menu();
                        };
                    }
                });
            } else if matches!(ev, WM_LBUTTONUP | WM_LBUTTONDBLCLK) {
                let _ = PostMessageW(hwnd, WM_MOCHI_ACTIVATE_EXIST, WPARAM(0), LPARAM(0));
            }
            LRESULT(0)
        }
        WM_MOCHI_ACTIVATE_EXIST => {
            APP.with(|cell| {
                if let Some(rc) = cell.borrow().as_ref() {
                    if let Ok(app) = rc.try_borrow() {
                        app.settings.show_or_activate();
                    }
                }
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = UnregisterHotKey(hwnd, HOTKEY_ID_CAPTURE);
            let _ = UnregisterHotKey(hwnd, HOTKEY_ID_QUICKFULL);
            APP.with(|cell| {
                if let Some(rc) = cell.borrow().as_ref() {
                    if let Ok(mut app) = rc.try_borrow_mut() {
                        if app.tray_added {
                            let _ = Shell_NotifyIconW(NIM_DELETE, &app.nid);
                            app.tray_added = false;
                        }
                    }
                }
            });
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn run_self_test() -> i32 {
    // The release executable must carry the application icon under the shared resource ID.
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else {
            return 30;
        };
        let icon = LoadImageW(
            module,
            PCWSTR(APP_ICON_RESOURCE_ID as *const u16),
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_DEFAULTCOLOR,
        );
        let Ok(icon) = icon else {
            return 30;
        };
        let _ = DestroyIcon(HICON(icon.0));
    }
    // 1. Spring physics convergence
    let mut sp = theme::MochiSpring::new(0.0);
    sp.target = 1.0;
    for _ in 0..180 {
        sp.step(1.0 / 60.0);
    }
    if (sp.value - 1.0).abs() > 1e-2 {
        return 10;
    }

    // 2. G2 SDF check
    if !(g2::supercircle_sdf(0.0, 0.0, 100.0, 50.0, 3.0) < -40.0
        && g2::supercircle_sdf(100.0, 0.0, 100.0, 50.0, 3.0).abs() < 1e-3
        && g2::supercircle_sdf(120.0, 60.0, 100.0, 50.0, 3.0) > 15.0)
    {
        return 11;
    }

    // 3. Hotkey formatting
    let hk = config::HotkeyBinding {
        modifiers: 2 | 4,
        vk: b'S' as u32,
    };
    if config::format_hotkey(hk) != "Ctrl + Shift + S" {
        return 12;
    }

    // 4. Mosaic / Blur & Scroll Stitcher
    let mut frame = vec![0u8; 40 * 60 * 4];
    for y in 0..60usize {
        for x in 0..40usize {
            let p = (y * 40 + x) * 4;
            frame[p] = (x * 6) as u8;
            frame[p + 1] = (y * 4) as u8;
            frame[p + 2] = ((x + y) * 3) as u8;
            frame[p + 3] = 255;
        }
    }
    let mut img_m = capture::CapturedImage::new(40, 60, frame.clone());
    img_m.mosaic(8);
    let mut img_b = capture::CapturedImage::new(40, 60, frame.clone());
    img_b.blur(4);
    if !img_m.valid() || !img_b.valid() || img_m.bgra == frame || img_b.bgra == frame {
        return 13;
    }
    let mut stitcher = scroll_stitch::ScrollStitcher::default();
    stitcher.push(capture::CapturedImage::new(
        40,
        30,
        frame[..40 * 30 * 4].to_vec(),
    ));
    stitcher.push(capture::CapturedImage::new(
        40,
        30,
        frame[40 * 15 * 4..40 * 45 * 4].to_vec(),
    ));
    if stitcher.image.as_ref().map(|i| i.height).unwrap_or(0) != 45 {
        return 14;
    }

    // 5. Offline OCR engine init check
    let _ = ocr::initialize();

    if !capture::self_test_capture_pipeline() {
        return 15;
    }

    // 6. D3D11 + D2D + HLSL Liquid Glass & Settings Preview PNG + Overlay Export Pipeline
    let Ok(mut engine) = glass::LiquidGlassEngine::new() else {
        return 20;
    };
    let tmp = std::env::temp_dir().join("mochishot_rust_selftest.png");
    if settings::SettingsWindow::render_preview_png(&tmp, false).is_err() {
        return 21;
    }
    let fsz = std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
    let _ = std::fs::remove_file(&tmp);
    if fsz < 4096 {
        return 22;
    }

    let mut ov = overlay::CaptureOverlay::default();
    if !ov.self_test_render_pipeline() {
        return 23;
    }

    // 7. GPU suspend & idle memory trim
    engine.suspend_gpu();
    config::trim_process_memory();
    0
}

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let _com = Com::new();

    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--self-test") {
        std::process::exit(run_self_test());
    }

    let silent_boot = args.iter().any(|a| a.eq_ignore_ascii_case("--silent"));
    let immediate_capture = args.iter().any(|a| a == "--capture");

    unsafe {
        // Keep the handle alive for the message loop. We only need the named object's existence.
        let Ok(hmutex) = CreateMutexW(None, false, MUTEX_NAME) else {
            return;
        };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(hmutex);
            if !silent_boot {
                // Concurrent launches can reach the mutex before the host has been created.
                for _ in 0..40 {
                    if let Ok(existing) = FindWindowW(TRAY_HOST_CLASS, PCWSTR::null()) {
                        let mut pid = 0;
                        GetWindowThreadProcessId(existing, Some(&mut pid));
                        let _ = AllowSetForegroundWindow(pid);
                        let _ =
                            PostMessageW(existing, WM_MOCHI_ACTIVATE_EXIST, WPARAM(0), LPARAM(0));
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
            }
            return;
        }

        let hinstance: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        TASKBAR_RESTART_MSG.store(
            RegisterWindowMessageW(w!("TaskbarCreated")),
            Ordering::Relaxed,
        );

        let icon = LoadImageW(
            hinstance,
            PCWSTR(APP_ICON_RESOURCE_ID as *const u16),
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_DEFAULTCOLOR,
        )
        .map(|h| HICON(h.0))
        .unwrap_or_default();
        if icon.is_invalid() {
            let _ = CloseHandle(hmutex);
            return;
        }

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(tray_host_wnd_proc),
            hInstance: hinstance,
            hIcon: icon,
            hIconSm: icon,
            lpszClassName: TRAY_HOST_CLASS,
            ..Default::default()
        };
        if RegisterClassExW(&wc) == 0 {
            let _ = DestroyIcon(icon);
            let _ = CloseHandle(hmutex);
            return;
        }

        let Ok(host_hwnd) = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            TRAY_HOST_CLASS,
            w!("MochiShot Tray Host"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            hinstance,
            None,
        ) else {
            let _ = CloseHandle(hmutex);
            return;
        };

        let cfg = config::load_config();
        let cbs = settings::SettingsCallbacks {
            on_rebind_hotkeys: Some(Box::new(|cap, full| {
                APP.with(|cell| {
                    if let Some(rc) = cell.borrow().as_ref() {
                        if let Ok(mut app) = rc.try_borrow_mut() {
                            return app.rebind_hotkeys(cap, full);
                        }
                    }
                    false
                })
            })),
            on_trigger_capture: Some(Box::new(|| {
                APP.with(|cell| {
                    if let Some(rc) = cell.borrow().as_ref() {
                        if let Ok(app) = rc.try_borrow() {
                            let _ = app.overlay.borrow_mut().start_capture_session();
                        }
                    }
                });
            })),
        };
        let settings_win = settings::SettingsWindow::new(cbs, cfg.clone());

        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: host_hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAYICON,
            hIcon: icon,
            ..Default::default()
        };

        let runtime = Rc::new(RefCell::new(AppRuntime {
            host_hwnd,
            nid,
            tray_added: false,
            config: cfg.clone(),
            overlay: RefCell::new(overlay::CaptureOverlay::default()),
            settings: settings_win,
        }));

        APP.with(|cell| {
            *cell.borrow_mut() = Some(runtime.clone());
        });

        runtime
            .borrow_mut()
            .rebind_hotkeys(cfg.capture_hotkey, cfg.pin_clipboard_hotkey);

        runtime.borrow_mut().add_tray_icon();

        if immediate_capture {
            let _ = runtime
                .borrow()
                .overlay
                .borrow_mut()
                .start_capture_session();
        } else if !silent_boot {
            runtime.borrow().settings.show_or_activate();
        } else {
            config::trim_process_memory();
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        pin::close_all_pin_windows();
        APP.with(|cell| {
            *cell.borrow_mut() = None;
        });
        let _ = CloseHandle(hmutex);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::{
        core::Result,
        Win32::Graphics::{
            Direct2D::{Common::*, *},
            Imaging::*,
        },
    };
    #[test]
    fn spring() {
        let mut s = theme::MochiSpring::new(0.0);
        s.target = 1.0;
        for _ in 0..180 {
            s.step(1.0 / 60.0);
        }
        assert!((s.value - 1.0).abs() < 1e-2);
    }
    #[test]
    fn hotkey() {
        let h = config::HotkeyBinding {
            modifiers: 6,
            vk: 83,
        };
        assert_eq!(config::format_hotkey(h), "Ctrl + Shift + S");
        let p = std::env::temp_dir().join("mochishot_cfg.ini");
        let c = config::AppConfig {
            capture_hotkey: h,
            ..Default::default()
        };
        config::save_at(&p, &c).unwrap();
        assert_eq!(config::load_at(&p).capture_hotkey, h);
        let _ = std::fs::remove_file(p);
    }
    #[test]
    fn filters() {
        let mut a = vec![255u8; 1024];
        a[..16].fill(0);
        a[3] = 255;
        let mut m = capture::CapturedImage::new(16, 16, a.clone());
        m.mosaic(4);
        let mut b = capture::CapturedImage::new(16, 16, a.clone());
        b.blur(2);
        assert!(m.valid() && b.valid() && m.bgra != a && b.bgra != a);
    }
    #[test]
    fn stitch() {
        let (w, h) = (32u32, 32u32);
        let mut t = vec![0u8; (w * 48 * 4) as usize];
        for y in 0..48usize {
            for x in 0..w as usize {
                let p = (y * w as usize + x) * 4;
                t[p] = (x * 7) as u8;
                t[p + 1] = (y * 5) as u8;
                t[p + 2] = ((x + y) * 3) as u8;
                t[p + 3] = 255;
            }
        }
        let mut s = scroll_stitch::ScrollStitcher::default();
        s.push(capture::CapturedImage::new(
            w,
            h,
            t[..(w * h * 4) as usize].to_vec(),
        ));
        s.push(capture::CapturedImage::new(
            w,
            h,
            t[(w * 16 * 4) as usize..].to_vec(),
        ));
        assert_eq!(s.image.as_ref().unwrap().height, 48);
    }
    #[test]
    fn ocr_init() {
        let _c = Com::new().unwrap();
        let _ = ocr::initialize();
    }
    #[test]
    fn sdf() {
        assert!(g2::supercircle_sdf(0.0, 0.0, 100.0, 50.0, 3.0) < -40.0);
        assert!(g2::supercircle_sdf(100.0, 0.0, 100.0, 50.0, 3.0).abs() < 1e-3);
        assert!(g2::supercircle_sdf(120.0, 60.0, 100.0, 50.0, 3.0) > 15.0);
    }
    #[test]
    fn wic_pixels() -> Result<()> {
        let _c = Com::new()?;
        let (w, h) = (64u32, 64u32);
        let f: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let wic: IWICImagingFactory =
            unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? };
        let bmp = unsafe {
            wic.CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?
        };
        let rt = unsafe {
            f.CreateWicBitmapRenderTarget(&bmp, &D2D1_RENDER_TARGET_PROPERTIES::default())?
        };
        unsafe {
            rt.BeginDraw();
            rt.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            }));
            g2::fill_g2_round_rect(
                &rt,
                g2::Rect {
                    left: 4.0,
                    top: 4.0,
                    right: 60.0,
                    bottom: 60.0,
                },
                16.0,
                D2D1_COLOR_F {
                    r: 0.1,
                    g: 0.6,
                    b: 0.5,
                    a: 1.0,
                },
            )?;
            rt.EndDraw(None, None)?;
        }
        let mut p = [0u8; 4];
        unsafe {
            bmp.CopyPixels(
                &WICRect {
                    X: 32,
                    Y: 32,
                    Width: 1,
                    Height: 1,
                },
                4,
                &mut p,
            )?;
        }
        assert!(p[1] > 100);
        Ok(())
    }
    #[test]
    fn glass_shaders_and_frames() -> Result<()> {
        let _c = Com::new()?;
        let mut e = glass::LiquidGlassEngine::new()?;
        let h = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("MochiGlassTest"),
                WS_POPUP,
                0,
                0,
                128,
                64,
                None,
                None,
                None,
                None,
            )?
        };
        e.ensure_window_swap_chain(h.0 as isize)?;
        e.begin_frame()?;
        e.capture_backdrop()?;
        e.draw_glass_surface(glass::GlassMode::LiquidGlass)?;
        e.end_frame()?;
        e.suspend_gpu();
        unsafe {
            let _ = DestroyWindow(h);
        }
        Ok(())
    }
}
