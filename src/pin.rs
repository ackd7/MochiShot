use crate::capture::CapturedImage;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};
use windows::{
    core::{w, Error, Result},
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*},
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};
struct Pin {
    image: CapturedImage,
    scale: Cell<f64>,
    alpha: Cell<u8>,
    drag: Cell<Option<POINT>>,
}
// Windows belong to the calling UI thread. Release map borrows before dispatching nested messages.
thread_local! {static PINS:RefCell<HashMap<*mut std::ffi::c_void,Rc<Pin>>>=RefCell::new(HashMap::new());}
pub fn active_pin_count() -> usize {
    PINS.with_borrow(|p| p.len())
}
pub fn close_all_pin_windows() {
    for h in PINS.with_borrow(|p| p.keys().copied().map(HWND).collect::<Vec<_>>()) {
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
}
pub fn create_pin_window(bgra: &[u8], width: i32, height: i32, x: i32, y: i32) -> bool {
    if width <= 0
        || height <= 0
        || (width as u32)
            .checked_mul(height as u32)
            .and_then(|n| n.checked_mul(4))
            .map(|n| n as usize)
            != Some(bgra.len())
    {
        return false;
    }
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else {
            return false;
        };
        let name = w!("MochiShot_PinWindow");
        let wc = WNDCLASSW {
            style: CS_DBLCLKS | CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(pin_proc),
            hInstance: module.into(),
            hCursor: LoadCursorW(None, IDC_SIZEALL).unwrap_or_default(),
            lpszClassName: name,
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return false;
        }
        let Ok(h) = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            name,
            w!("MochiShot Pin"),
            WS_POPUP,
            x,
            y,
            width,
            height,
            None,
            None,
            wc.hInstance,
            None,
        ) else {
            return false;
        };
        PINS.with_borrow_mut(|p| {
            p.insert(
                h.0,
                Rc::new(Pin {
                    image: CapturedImage::new(width as _, height as _, bgra.to_vec()),
                    scale: Cell::new(1.),
                    alpha: Cell::new(255),
                    drag: Cell::new(None),
                }),
            )
        });
        let corner = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            h,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const corner).cast(),
            size_of_val(&corner) as _,
        );
        if SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA).is_err() {
            let _ = DestroyWindow(h);
            return false;
        }
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        let _ = UpdateWindow(h);
        true
    }
}
unsafe fn copy_text(h: HWND, text: &str) -> Result<()> {
    let data: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let mem = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2)?;
    let result = (|| {
        let ptr = GlobalLock(mem);
        if ptr.is_null() {
            return Err(Error::from_win32());
        }
        ptr.cast::<u16>()
            .copy_from_nonoverlapping(data.as_ptr(), data.len());
        let _ = GlobalUnlock(mem);
        OpenClipboard(h)?;
        let result = EmptyClipboard()
            .and_then(|_| SetClipboardData(13, HANDLE(mem.0)))
            .map(drop);
        let _ = CloseClipboard();
        result
    })();
    if result.is_err() {
        let _ = GlobalFree(mem);
    }
    result
}
const COPY: usize = 1;
const OCR: usize = 2;
const SAVE: usize = 3;
const RESET: usize = 4;
const CLOSE: usize = 5;
unsafe fn menu(h: HWND) -> usize {
    let Ok(m) = CreatePopupMenu() else { return 0 };
    for (id, label) in [
        (COPY, w!("复制图像\tCtrl+C")),
        (OCR, w!("离线 OCR 识别文字")),
        (SAVE, w!("另存为…\tCtrl+S")),
        (RESET, w!("重置缩放与透明度 (100%)")),
        (CLOSE, w!("关闭\tEsc")),
    ] {
        let _ = AppendMenuW(m, MF_STRING, id, label);
    }
    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(h);
    let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, None);
    let _ = DestroyMenu(m);
    cmd.0 as usize
}
impl Pin {
    unsafe fn resize(&self, h: HWND, scale: f64, anchor: Option<POINT>) {
        let mut rc = RECT::default();
        if GetWindowRect(h, &mut rc).is_err() {
            return;
        }
        let size = |n: u32| (n as f64 * scale).round().max(1.) as i32;
        let (width, height) = (size(self.image.width), size(self.image.height));
        let mut x = rc.left;
        let mut y = rc.top;
        if let Some(pt) = anchor {
            let pos = |v: i32, start: i32, end: i32, n: i32| {
                (v as f64 - (v - start) as f64 * n as f64 / (end - start).max(1) as f64).round()
                    as i32
            };
            x = pos(pt.x, x, rc.right, width);
            y = pos(pt.y, y, rc.bottom, height);
        }
        if SetWindowPos(h, HWND_TOPMOST, x, y, width, height, SWP_NOACTIVATE).is_ok() {
            self.scale.set(scale);
            let _ = InvalidateRect(h, None, false);
        }
    }
    unsafe fn opacity(&self, h: HWND, a: u8) {
        if SetLayeredWindowAttributes(h, COLORREF(0), a, LWA_ALPHA).is_ok() {
            self.alpha.set(a)
        }
    }
    unsafe fn paint(&self, h: HWND) {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(h, &mut ps);
        let mut rc = RECT::default();
        let _ = GetClientRect(h, &mut rc);
        let (width, height) = (self.image.width as i32, self.image.height as i32);
        // Paint the owned top-down DIB directly so there is no second bitmap to dispose.
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as _,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        SetStretchBltMode(dc, HALFTONE);
        let _ = SetBrushOrgEx(dc, 0, 0, None);
        StretchDIBits(
            dc,
            0,
            0,
            rc.right,
            rc.bottom,
            0,
            0,
            width,
            height,
            Some(self.image.bgra.as_ptr().cast()),
            &info,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
        let _ = EndPaint(h, &ps);
    }
}
unsafe extern "system" fn pin_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_NCDESTROY {
        let removed = PINS.with_borrow_mut(|p| p.remove(&h.0)).is_some();
        if removed && active_pin_count() == 0 {
            crate::config::trim_process_memory()
        }
        return DefWindowProcW(h, m, w, l);
    }
    let Some(pin) = PINS.with_borrow(|p| p.get(&h.0).cloned()) else {
        return DefWindowProcW(h, m, w, l);
    };
    let mut pt = POINT::default();
    let cmd = match m {
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            pin.paint(h);
            0
        }
        WM_LBUTTONDOWN => {
            let _ = SetFocus(h);
            let mut rc = RECT::default();
            if GetCursorPos(&mut pt).is_ok() && GetWindowRect(h, &mut rc).is_ok() {
                SetCapture(h);
                pin.drag.set(Some(POINT {
                    x: pt.x - rc.left,
                    y: pt.y - rc.top,
                }));
            }
            0
        }
        WM_MOUSEMOVE => {
            if let Some(offset) = pin.drag.get() {
                if GetCursorPos(&mut pt).is_ok() {
                    let _ = SetWindowPos(
                        h,
                        HWND_TOPMOST,
                        pt.x - offset.x,
                        pt.y - offset.y,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            }
            0
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            if pin.drag.take().is_some() && m == WM_LBUTTONUP {
                let _ = ReleaseCapture();
            }
            0
        }
        WM_MOUSEWHEEL => {
            let steps = (w.0 >> 16) as i16 as f64 / 120.;
            if w.0 & 8 != 0 {
                pin.opacity(
                    h,
                    (pin.alpha.get() as f64 + 18. * steps)
                        .round()
                        .clamp(51., 255.) as u8,
                )
            } else {
                pt.x = l.0 as i16 as i32;
                pt.y = (l.0 >> 16) as i16 as i32;
                pin.resize(
                    h,
                    (pin.scale.get() * 1.1f64.powf(steps)).clamp(0.2, 4.),
                    Some(pt),
                )
            }
            0
        }
        WM_RBUTTONUP => menu(h),
        WM_LBUTTONDBLCLK => CLOSE,
        WM_KEYDOWN if w.0 == VK_ESCAPE.0 as usize => CLOSE,
        WM_KEYDOWN if GetKeyState(VK_CONTROL.0 as i32) < 0 => match w.0 {
            67 => COPY,
            83 => SAVE,
            _ => 0,
        },
        _ => return DefWindowProcW(h, m, w, l),
    };
    let img = &pin.image;
    match cmd {
        COPY => {
            let _ = img.copy_clipboard(h);
        }
        SAVE => {
            let _ = img.save_dialog(h);
        }
        OCR => {
            if let Ok(text) = crate::ocr::recognize_bgra(img.width, img.height, &img.bgra) {
                if !text.trim().is_empty() {
                    let _ = copy_text(h, &text);
                }
            }
        }
        RESET => {
            pin.opacity(h, 255);
            pin.resize(h, 1., None);
        }
        CLOSE => {
            drop(pin);
            let _ = DestroyWindow(h);
        }
        _ => {}
    }
    LRESULT(0)
}

#[test]
fn pin_lifecycle() {
    assert!(!create_pin_window(&[], 1, 1, 0, 0));
    for _ in 0..2 {
        assert!(create_pin_window(&[255; 4096], 32, 32, -32000, -32000));
    }
    assert_eq!(active_pin_count(), 2);
    let h = PINS.with_borrow(|p| HWND(*p.keys().next().unwrap()));
    unsafe {
        SendMessageW(h, WM_KEYDOWN, WPARAM(27), LPARAM(0));
    }
    assert_eq!(active_pin_count(), 1);
    close_all_pin_windows();
    assert_eq!(active_pin_count(), 0);
}
