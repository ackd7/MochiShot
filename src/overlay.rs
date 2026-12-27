use crate::{
    capture::{self, CapturedImage as Image},
    glass::LiquidGlassEngine as Engine,
    icons::MochiIcon as I,
    overlay_draw as draw,
    scroll_stitch::ScrollStitcher,
};
use std::cell::RefCell;
use windows::{
    core::{w, Interface, Result},
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::*,
        },
        System::{DataExchange::*, Memory::*},
        UI::{
            Input::{Ime::*, KeyboardAndMouse::*},
            WindowsAndMessaging::*,
        },
    },
};
type P = (i32, i32);
type F = (f32, f32);
type Bounds = (i32, i32, i32, i32);
type R = D2D_RECT_F;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum EditTool {
    #[default]
    Move,
    Pen,
    Highlighter,
    Line,
    Arrow,
    Rect,
    Ellipse,
    StepCounter,
    Text,
    Mosaic,
    Blur,
    Eraser,
}
use EditTool::*;
const TOOLS: [(I, EditTool); 12] = [
    (I::CursorMove, Move),
    (I::Pen, Pen),
    (I::Highlighter, Highlighter),
    (I::Line, Line),
    (I::Arrow, Arrow),
    (I::Rect, Rect),
    (I::Ellipse, EditTool::Ellipse),
    (I::StepNumber, StepCounter),
    (I::TextAa, Text),
    (I::Mosaic, Mosaic),
    (I::Blur, Blur),
    (I::Eraser, Eraser),
];
#[derive(Clone, Debug)]
pub enum AnnotationItem {
    Stroke {
        tool: EditTool,
        points: Vec<F>,
        color: [u8; 4],
        width: f32,
        text: Option<String>,
    },
    Shape {
        tool: EditTool,
        from: F,
        to: F,
        color: [u8; 4],
        width: f32,
    },
}
use AnnotationItem::*;
#[derive(Default, Copy, Clone, PartialEq)]
enum Drag {
    #[default]
    None,
    Select,
    Resize(i32, i32),
    Draw,
    Erase,
    Slider,
}
#[derive(Default)]
struct Session {
    hwnd: HWND,
    origin: P,
    size: P,
    pos: P,
    start: P,
    initial: Bounds,
    r: Bounds,
    windows: Vec<Bounds>,
    selecting: bool,
    rgb: bool,
    drag: Drag,
    tool: EditTool,
    color: [u8; 4],
    value: f32,
    block: u32,
    radius: u32,
    items: Vec<AnnotationItem>,
    undo: Vec<Vec<AnnotationItem>>,
    redo: Vec<Vec<AnnotationItem>>,
    typing: bool,
    high: u16,
    bars: Option<draw::Toolbars>,
    ocr: Option<String>,
    scroll_region: Option<R>,
    scroll: ScrollStitcher,
    frames: usize,
    image: Option<Image>,
    base: Option<ID2D1Bitmap>,
    engine: Option<Engine>,
}
// Stable allocation for GWLP_USERDATA, with reentrant messages guarded during modal dialogs.
#[derive(Default)]
pub struct CaptureOverlay {
    state: Box<RefCell<Session>>,
}
impl Drop for CaptureOverlay {
    fn drop(&mut self) {
        self.close_session()
    }
}
impl CaptureOverlay {
    pub fn start_instant_fullscreen_copy(&self) -> bool {
        let ok = capture::capture_virtual_desktop()
            .and_then(|i| capture::copy_bgra_to_clipboard(&i))
            .is_ok();
        crate::config::trim_process_memory();
        ok
    }
    pub fn is_active(&self) -> bool {
        !self.state.borrow().hwnd.is_invalid()
    }
    pub fn close_session(&mut self) {
        self.state.borrow_mut().close()
    }
    pub fn start_capture_session(&mut self) -> bool {
        if self.is_active() {
            return false;
        }
        let ptr = &*self.state as *const _ as isize;
        let mut s = self.state.borrow_mut();
        if unsafe { s.open(ptr) }.is_err() {
            s.close();
            return false;
        }
        true
    }
    pub fn export(&self) -> Option<Image> {
        self.state.borrow().export()
    }
    pub fn self_test_render_pipeline(&mut self) -> bool {
        if self.is_active() {
            return self.export().is_some_and(|i| i.valid());
        }
        let Ok(e) = Engine::new() else { return false };
        let img = Image::new(32, 32, vec![255; 4096]);
        let mark = Shape {
            tool: Line,
            from: (4., 4.),
            to: (22., 22.),
            width: 3.,
            color: [0, 0, 0, 255],
        };
        matches!(draw::render_cropped_result(&e,&img,(2,2,26,26),&[mark],8,4),Some((v,24,24)) if v.len()==2304 && v.contains(&0))
    }
}
fn rect((a, b, c, d): Bounds) -> R {
    R {
        left: a as _,
        top: b as _,
        right: c as _,
        bottom: d as _,
    }
}
pub(crate) fn inside(r: R, (x, y): P) -> bool {
    let (x, y) = (x as f32, y as f32);
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}
fn handles((a, b, c, d): Bounds, scale: f32) -> impl Iterator<Item = (i32, i32, R)> {
    [-1, 0, 1].into_iter().flat_map(move |i| {
        [-1, 0, 1].into_iter().filter_map(move |j| {
            let x = [a, (a + c) / 2, c][(i + 1) as usize];
            let y = [b, (b + d) / 2, d][(j + 1) as usize];
            let half = 7. * scale;
            (i != 0 || j != 0).then_some((
                i,
                j,
                R {
                    left: x as f32 - half,
                    top: y as f32 - half,
                    right: x as f32 + half,
                    bottom: y as f32 + half,
                },
            ))
        })
    })
}
unsafe fn upload(rt: &ID2D1RenderTarget, img: &Image) -> Result<ID2D1Bitmap> {
    rt.CreateBitmap(
        D2D_SIZE_U {
            width: img.width,
            height: img.height,
        },
        Some(img.bgra.as_ptr().cast()),
        img.width * 4,
        &D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.,
            dpiY: 96.,
        },
    )
}
impl Session {
    unsafe fn open(&mut self, ptr: isize) -> Result<()> {
        let (img, shared_gpu) = capture::capture_virtual_desktop_with_device()?;
        let (x, y) = (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
        );
        let (w, h) = (img.width as i32, img.height as i32);
        self.size = (w, h);
        self.origin = (x, y);
        self.image = Some(img);
        self.color = [255, 62, 72, 255];
        self.value = 0.15;
        self.block = 10;
        self.radius = 5;
        self.selecting = true;
        self.windows = capture::visible_windows()?
            .into_iter()
            .map(|(_, r)| {
                (
                    (r.left - x).max(0),
                    (r.top - y).max(0),
                    (r.right - x).min(w),
                    (r.bottom - y).min(h),
                )
            })
            .collect();
        let mut p = POINT::default();
        GetCursorPos(&mut p)?;
        self.pos = (p.x - x, p.y - y);
        self.snap();
        let name = w!("MochiShot.RustOverlay");
        let instance = HINSTANCE(windows::Win32::System::LibraryLoader::GetModuleHandleW(None)?.0);
        RegisterClassW(&WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wnd_proc),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_CROSS)?,
            lpszClassName: name,
            ..Default::default()
        });
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            name,
            None,
            WS_POPUP,
            x,
            y,
            w,
            h,
            None,
            None,
            instance,
            None,
        )?;
        self.hwnd = hwnd;
        let mut e = Engine::new()?;
        if let Some((device, ctx)) = shared_gpu {
            let _ = e.adopt_d3d11(device, ctx);
        }
        e.ensure_window_swap_chain(hwnd.0 as isize)?;
        self.engine = Some(e);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        self.paint()
    }
    fn close(&mut self) {
        unsafe {
            if !self.hwnd.is_invalid() {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(self.hwnd);
            }
            let engine = self.engine.take();
            *self = Self::default();
            if let Some(mut e) = engine {
                e.suspend_gpu();
            }
            crate::config::trim_process_memory();
        }
    }
    fn snap(&mut self) {
        self.r = self
            .windows
            .iter()
            .copied()
            .find(|&r| inside(rect(r), self.pos))
            .unwrap_or((0, 0, self.size.0, self.size.1))
    }
    fn export(&self) -> Option<Image> {
        if self.frames > 0 {
            return self.scroll.image.clone();
        }
        let (data, w, h) = draw::render_cropped_result(
            self.engine.as_ref()?,
            self.image.as_ref()?,
            self.r,
            &self.items,
            self.block,
            self.radius,
        )?;
        Some(Image::new(w as _, h as _, data))
    }
    fn ui(&self) -> draw::Ui {
        let (x, y) = self.origin;
        let (a, b, c, d) = self.r;
        // Before a drag, the snapped window is only a preview and may span monitors.
        let monitor = unsafe {
            if self.selecting && self.drag != Drag::Select && self.ocr.is_none() && self.frames == 0
            {
                MonitorFromPoint(
                    POINT {
                        x: x + self.pos.0,
                        y: y + self.pos.1,
                    },
                    MONITOR_DEFAULTTONEAREST,
                )
            } else {
                MonitorFromRect(
                    &RECT {
                        left: x + a,
                        top: y + b,
                        right: x + c,
                        bottom: y + d,
                    },
                    MONITOR_DEFAULTTONEAREST,
                )
            }
        };
        let area = crate::dpi::work_area(monitor)
            .map_or(rect((0, 0, self.size.0, self.size.1)), |r| {
                rect((r.left - x, r.top - y, r.right - x, r.bottom - y))
            });
        draw::Ui::new(area, crate::dpi::scale(monitor))
    }

    unsafe fn update_scroll_region(&mut self, ui: draw::Ui) {
        let r = ui.scroll().bounds;
        if self.scroll_region == Some(r) {
            return;
        }
        let region = CreateRectRgn(
            r.left.floor() as i32,
            r.top.floor() as i32,
            r.right.ceil() as i32,
            r.bottom.ceil() as i32,
        );
        if SetWindowRgn(self.hwnd, region, true) != 0 {
            self.scroll_region = Some(r);
        } else {
            let _ = DeleteObject(region);
        }
    }

    unsafe fn paint(&mut self) -> Result<()> {
        let ui = self.ui();
        if self.frames > 0 {
            self.update_scroll_region(ui);
        }
        let preview = if !self.items.is_empty() && self.frames == 0 {
            self.export()
        } else {
            None
        };
        let e = self.engine.as_mut().unwrap();
        let rt: ID2D1RenderTarget = e.begin_frame()?.cast()?;
        rt.SetDpi(96., 96.);
        let result = (|| -> Result<()> {
            let img = self.image.as_ref().unwrap();
            if self.base.is_none() {
                self.base = Some(upload(&rt, img)?)
            }
            let bg = self.base.as_ref().unwrap();
            let (a, b, c, d) = self.r;
            let r = rect(self.r);
            let (w, h) = self.size;
            let bitmap = |bmp: &ID2D1Bitmap, dest: Option<*const R>, src: Option<*const R>| {
                rt.DrawBitmap(
                    bmp,
                    dest,
                    1.,
                    D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                    src,
                )
            };
            bitmap(bg, None, None);
            let brush = rt.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    a: 0.45,
                    ..Default::default()
                },
                None,
            )?;
            rt.FillRectangle(&rect((0, 0, w, h)), &brush);
            if let Some(i) = preview {
                bitmap(&upload(&rt, &i)?, Some(&r), None)
            } else {
                bitmap(bg, Some(&r), Some(&r))
            }
            brush.SetColor(&D2D1_COLOR_F {
                r: 0.15,
                g: 0.65,
                b: 1.,
                a: 1.,
            });
            rt.DrawRectangle(&r, &brush, 2. * ui.scale, None);
            let dw = &e.write;
            if self.frames > 0 {
                draw::draw_scroll_status_bar(
                    ui,
                    &rt,
                    dw,
                    self.frames,
                    self.scroll.image.as_ref().unwrap().height,
                    self.pos,
                )?
            } else if let Some(t) = &self.ocr {
                draw::draw_ocr_overlay(ui, &rt, dw, t, self.pos)?
            } else if self.selecting {
                ui.dimensions(&rt, dw, r, self.origin, None)?;
                draw::draw_magnifier_loupe(ui, &rt, dw, img, self.pos, (c - a, d - b), !self.rgb)?
            } else {
                let bars = ui.toolbars(r);
                ui.dimensions(&rt, dw, r, self.origin, Some(&bars))?;
                for (_, _, box_) in handles(self.r, ui.scale) {
                    rt.FillRectangle(&box_, &brush)
                }
                ui.draw_toolbars(
                    &rt,
                    dw,
                    &bars,
                    TOOLS[self.tool as usize].0,
                    self.color,
                    self.value,
                    bars.hit(self.pos),
                )?;
                self.bars = Some(bars);
            }
            Ok(())
        })();
        let end = e.end_frame();
        result.and(end)
    }
    fn record(&mut self) {
        self.undo.push(self.items.clone());
        self.redo.clear()
    }
    fn resize(&mut self, i: i32, j: i32, dx: i32, dy: i32) {
        let (a, b, c, d) = self.initial;
        let (w, h) = self.size;
        if (i, j) == (0, 0) {
            let x = dx.clamp(-a, w - c);
            let y = dy.clamp(-b, h - d);
            self.r = (a + x, b + y, c + x, d + y)
        } else {
            self.r = (
                if i < 0 { (a + dx).clamp(0, c - 1) } else { a },
                if j < 0 { (b + dy).clamp(0, d - 1) } else { b },
                if i > 0 { (c + dx).clamp(a + 1, w) } else { c },
                if j > 0 { (d + dy).clamp(b + 1, h) } else { d },
            )
        }
    }
    unsafe fn down(&mut self, double_click: bool) {
        let p = self.pos;
        self.start = p;
        self.initial = self.r;
        self.typing = false;
        self.high = 0;
        let ui = self.ui();
        if let Some(t) = &self.ocr {
            let panel = ui.ocr();
            if inside(panel.primary, p) {
                let _ = clipboard(self.hwnd, Some(t));
            }
            if inside(panel.close, p) {
                self.ocr = None
            }
            return;
        }
        if self.frames > 0 {
            if inside(ui.scroll().primary, p) {
                self.action(I::CheckCopy)
            }
            return;
        }
        if self.selecting {
            self.drag = Drag::Select;
            return;
        }
        // Recompute here too: input can arrive before the first WM_PAINT.
        let bars = ui.toolbars(rect(self.r));
        if let Some(hit) = bars.hit(p) {
            match hit {
                draw::Hit::Tool(icon) => self.action(icon),
                draw::Hit::Swatch(c) => self.color = c,
                draw::Hit::Slider => {
                    self.bars = Some(bars);
                    self.drag = Drag::Slider;
                    self.motion();
                }
                draw::Hit::Panel => {}
            }
            return;
        }
        if let Some((i, j, _)) = handles(self.r, ui.scale).find(|v| inside(v.2, p)) {
            self.drag = Drag::Resize(i, j);
            return;
        }
        if !inside(rect(self.r), p) {
            return;
        }
        if double_click {
            self.action(I::CheckCopy);
            return;
        }
        let tool = self.tool;
        if tool == Move {
            self.drag = Drag::Resize(0, 0);
            return;
        }
        self.record();
        if tool == Eraser {
            self.drag = Drag::Erase;
            self.motion();
            return;
        }
        let from = (p.0 as f32, p.1 as f32);
        let color = self.color;
        let width = match tool {
            Text => 14. + self.value * 54.,
            Highlighter => 8. + self.value * 40.,
            _ => 1. + self.value * 18.,
        };
        self.drag = Drag::Draw;
        if tool == Text || tool == StepCounter {
            self.drag = Drag::None
        }
        if tool == Text {
            self.typing = true;
            let ctx = ImmGetContext(self.hwnd);
            let _ = ImmSetCompositionWindow(
                ctx,
                &COMPOSITIONFORM {
                    dwStyle: CFS_POINT,
                    ptCurrentPos: POINT { x: p.0, y: p.1 },
                    ..Default::default()
                },
            );
            let _ = ImmReleaseContext(self.hwnd, ctx);
        }
        self.items.push(
            if matches!(tool, Pen | Highlighter | Text | StepCounter)
                || matches!(tool, Blur | Mosaic) && GetKeyState(16) < 0
            {
                Stroke {
                    tool,
                    points: vec![from],
                    color,
                    width,
                    text: (tool == Text).then(String::new),
                }
            } else {
                Shape {
                    tool,
                    from,
                    to: from,
                    color,
                    width,
                }
            },
        )
    }
    fn motion(&mut self) {
        let (x, y) = self.pos;
        let (a, b) = self.start;
        let p = (x as f32, y as f32);
        match self.drag {
            Drag::None => {
                if self.selecting {
                    self.snap()
                }
            }
            Drag::Select => {
                if (x - a).abs().max((y - b).abs()) > 2 {
                    self.r = (x.min(a), y.min(b), x.max(a) + 1, y.max(b) + 1)
                }
            }
            Drag::Resize(i, j) => self.resize(i, j, x - a, y - b),
            Drag::Slider => {
                if let Some(bars) = &self.bars {
                    self.value = bars.value_at(p.0);
                    match self.tool {
                        Mosaic => self.block = 2 + (self.value * 52.) as u32,
                        Blur => self.radius = 1 + (self.value * 26.) as u32,
                        _ => (),
                    }
                }
            }
            Drag::Draw => match self.items.last_mut() {
                Some(Stroke { points, .. }) => points.push(p),
                Some(Shape { to, .. }) => *to = p,
                _ => {}
            },
            Drag::Erase => {
                if let Some(k) = self.items.iter().rposition(|item| hit(item, p)) {
                    self.items.remove(k);
                }
            }
        }
    }
    unsafe fn tick(&mut self) {
        let fresh;
        let img = if self.frames == 0 {
            self.image.as_ref().unwrap()
        } else {
            let Ok(i) = capture::capture_virtual_desktop() else {
                return;
            };
            fresh = i;
            &fresh
        };
        let (a, b, c, d) = self.r;
        if c > img.width as i32 || d > img.height as i32 {
            return;
        }
        let stride = img.width as usize * 4;
        let pixels = img
            .bgra
            .chunks_exact(stride)
            .skip(b as usize)
            .take((d - b) as usize)
            .flat_map(|row| row[a as usize * 4..c as usize * 4].iter().copied())
            .collect();
        let old = self.scroll.image.as_ref().map_or(0, |im| im.height);
        if self
            .scroll
            .push(Image::new((c - a) as _, (d - b) as _, pixels))
            .is_some_and(|i| i.height > old)
        {
            self.frames += 1
        }
    }
    unsafe fn action(&mut self, icon: I) {
        self.typing = false;
        match icon {
            I::CloseCross => self.close(),
            I::Undo => {
                if let Some(v) = self.undo.pop() {
                    self.redo.push(std::mem::replace(&mut self.items, v))
                }
            }
            I::Redo => {
                if let Some(v) = self.redo.pop() {
                    self.undo.push(std::mem::replace(&mut self.items, v))
                }
            }
            I::Trash => {
                self.record();
                self.items.clear()
            }
            I::ScrollCapture => {
                if self.frames > 0 {
                    return;
                }
                self.tick();
                if self.frames == 0 {
                    return;
                }
                self.selecting = false;
                let _ = SetWindowDisplayAffinity(self.hwnd, WDA_EXCLUDEFROMCAPTURE);
                self.update_scroll_region(self.ui());
                SetTimer(self.hwnd, 1, 350, None);
            }
            I::CheckCopy | I::SaveDisk | I::Pin | I::OcrText => {
                if self.frames > 0 {
                    self.tick()
                }
                let Some(i) = self.export() else { return };
                let done = match icon {
                    I::CheckCopy => i.copy_clipboard(self.hwnd).is_ok(),
                    I::SaveDisk => matches!(i.save_dialog(self.hwnd), Ok(Some(_))),
                    I::Pin => crate::pin::create_pin_window(
                        &i.bgra,
                        i.width as _,
                        i.height as _,
                        self.origin.0 + self.r.0,
                        self.origin.1 + self.r.1,
                    ),
                    _ => {
                        self.ocr = Some(
                            match crate::ocr::recognize_bgra(i.width, i.height, &i.bgra) {
                                Ok(t) => {
                                    let _ = clipboard(self.hwnd, Some(&t));
                                    t
                                }
                                Err(e) => e,
                            },
                        );
                        false
                    }
                };
                if done {
                    self.close()
                }
            }
            _ => {
                if let Some(&(_, t)) = TOOLS.iter().find(|v| v.0 == icon) {
                    self.tool = t
                }
            }
        }
    }
    unsafe fn key(&mut self, k: usize, repeat: bool) {
        let ctrl = GetKeyState(17) < 0;
        let shift = GetKeyState(16) < 0;
        if k == 27 {
            if self.ocr.take().is_none() {
                self.close()
            }
            return;
        }
        if let Some(t) = &self.ocr {
            if ctrl && k == 67 {
                let _ = clipboard(self.hwnd, Some(t));
            }
            return;
        }
        match k {
            13 => self.action(I::CheckCopy),
            67 if ctrl => self.action(I::CheckCopy),
            83 if ctrl => self.action(I::SaveDisk),
            84 if !self.typing => self.action(I::Pin),
            _ if self.frames > 0 => (),
            90 if ctrl => self.action(I::Undo),
            89 if ctrl => self.action(I::Redo),
            86 if ctrl && self.typing => {
                if let Ok(t) = clipboard(self.hwnd, None) {
                    self.append(&t)
                }
            }
            _ if self.typing => (),
            76 => self.action(I::ScrollCapture),
            79 => self.action(I::OcrText),
            16 if self.selecting && !repeat => self.rgb = !self.rgb,
            67 if self.selecting => {
                let (x, y) = self.pos;
                let img = self.image.as_ref().unwrap();
                let idx = (y * self.size.0 + x) * 4;
                if let Some([b, g, r, _]) = img.bgra.get(idx as usize..idx as usize + 4) {
                    let t = if self.rgb {
                        format!("rgb({r},{g},{b})")
                    } else {
                        format!("#{r:02X}{g:02X}{b:02X}")
                    };
                    if clipboard(self.hwnd, Some(&t)).is_ok() {
                        self.close()
                    }
                }
            }
            37..=40 => {
                let (x, y) = [(-1, 0), (0, -1), (1, 0), (0, 1)][k - 37];
                self.initial = self.r;
                self.resize(shift as _, shift as _, x, y)
            }
            _ => (),
        }
    }
    fn append(&mut self, t: &str) {
        if let Some(Stroke { text: Some(s), .. }) = self.items.last_mut() {
            if t == "\x08" {
                s.pop();
            } else {
                s.push_str(t)
            }
        }
    }
}
fn hit(item: &AnnotationItem, (x, y): F) -> bool {
    let near = |(a, b): F, (c, d): F, r: f32| {
        let (u, v) = (c - a, d - b);
        let t = (((x - a) * u + (y - b) * v) / (u * u + v * v).max(0.001)).clamp(0., 1.);
        (x - a - u * t).hypot(y - b - v * t) <= r
    };
    match item {
        Stroke {
            points,
            width,
            text,
            tool,
            ..
        } => {
            let Some(&(a, b)) = points.first() else {
                return false;
            };
            if let Some(t) = text {
                return x >= a - 4.
                    && x < a + *width * (t.chars().count() + 1) as f32
                    && y >= b - 4.
                    && y < b + width * 1.5;
            }
            let r = if *tool == StepCounter {
                (width * 2.).max(13.)
            } else {
                width / 2. + 5.
            };
            near((a, b), (a, b), r) || points.windows(2).any(|p| near(p[0], p[1], r))
        }
        Shape {
            tool,
            from,
            to,
            width,
            ..
        } => {
            let (a, b) = *from;
            let (c, d) = *to;
            let r = width / 2. + 5.;
            match tool {
                Line | Arrow => near(*from, *to, r),
                Rect => {
                    near(*from, (a, d), r)
                        || near(*from, (c, b), r)
                        || near(*to, (a, d), r)
                        || near(*to, (c, b), r)
                }
                EditTool::Ellipse => {
                    let (u, v) = ((a - c).abs().max(1.), (b - d).abs().max(1.));
                    (((2. * x - a - c) / u).hypot((2. * y - b - d) / v) - 1.).abs() * u.min(v)
                        < 2. * r
                }
                _ => x >= a.min(c) && x <= a.max(c) && y >= b.min(d) && y <= b.max(d),
            }
        }
    }
}
unsafe fn clipboard(hwnd: HWND, t: Option<&str>) -> Result<String> {
    OpenClipboard(hwnd)?;
    let result = (|| -> Result<String> {
        if let Some(t) = t {
            let v: Vec<_> = t.encode_utf16().chain([0]).collect();
            EmptyClipboard()?;
            let mem = GlobalAlloc(GMEM_MOVEABLE, v.len() * 2)?;
            let ptr = GlobalLock(mem);
            if ptr.is_null() {
                let _ = GlobalFree(mem);
                return Err(E_FAIL.into());
            }
            ptr.cast::<u16>()
                .copy_from_nonoverlapping(v.as_ptr(), v.len());
            let _ = GlobalUnlock(mem);
            if let Err(e) = SetClipboardData(13, HANDLE(mem.0)) {
                let _ = GlobalFree(mem);
                return Err(e);
            }
            Ok(String::new())
        } else {
            let mem = HGLOBAL(GetClipboardData(13)?.0);
            let n = GlobalSize(mem) / 2;
            let ptr = GlobalLock(mem);
            if ptr.is_null() {
                return Err(E_FAIL.into());
            }
            let s = std::slice::from_raw_parts(ptr.cast::<u16>(), n);
            let t = String::from_utf16_lossy(&s[..s.iter().position(|&c| c == 0).unwrap_or(n)]);
            let _ = GlobalUnlock(mem);
            Ok(t)
        }
    })();
    let _ = CloseClipboard();
    result
}
unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<Session>;
    let default = || DefWindowProcW(hwnd, msg, w, l);
    if ptr.is_null() {
        return default();
    }
    let Ok(mut s) = (*ptr).try_borrow_mut() else {
        return default();
    };
    let previous = s.pos;
    if matches!(
        msg,
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK
    ) {
        s.pos = (
            (l.0 as i16 as i32).clamp(0, s.size.0 - 1),
            ((l.0 >> 16) as i16 as i32).clamp(0, s.size.1 - 1),
        )
    }
    match msg {
        WM_PAINT => {
            let _ = ValidateRect(hwnd, None);
            let _ = s.paint();
            return LRESULT(0);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_CLOSE => s.close(),
        WM_DESTROY => {
            s.hwnd = HWND::default();
            s.close()
        }
        WM_MOUSEMOVE => {
            if s.drag == Drag::None && !s.selecting {
                let changed = if s.ocr.is_some() || s.frames > 0 {
                    let ui = s.ui();
                    let panel = if s.ocr.is_some() {
                        ui.ocr()
                    } else {
                        ui.scroll()
                    };
                    [panel.primary, panel.close]
                        .into_iter()
                        .any(|r| inside(r, previous) != inside(r, s.pos))
                } else {
                    s.bars
                        .as_ref()
                        .is_some_and(|b| b.hit(previous) != b.hit(s.pos))
                };
                if !changed {
                    return LRESULT(0);
                }
            }
            s.motion()
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            s.down(msg == WM_LBUTTONDBLCLK);
            if s.drag != Drag::None {
                SetCapture(hwnd);
            }
        }
        WM_LBUTTONUP => {
            if s.drag != Drag::None {
                s.motion();
                if s.drag == Drag::Select {
                    s.selecting = false
                }
                s.drag = Drag::None;
                let _ = ReleaseCapture();
            }
        }
        WM_CAPTURECHANGED => s.drag = Drag::None,
        WM_RBUTTONUP => {
            if s.ocr.take().is_none() {
                if !s.selecting && s.items.is_empty() && s.frames == 0 {
                    s.selecting = true;
                    s.bars = None;
                    s.redo.clear();
                    s.snap()
                } else {
                    s.close()
                }
            }
        }
        WM_DPICHANGED | WM_SETTINGCHANGE => {}
        WM_TIMER if s.frames > 0 => s.tick(),
        WM_KEYDOWN => s.key(w.0, l.0 & (1 << 30) != 0),
        WM_CHAR if s.typing => {
            let v = w.0 as u16;
            if (0xd800..=0xdbff).contains(&v) {
                s.high = v
            } else if v >= 32 || v == 8 {
                let hi = std::mem::take(&mut s.high);
                let units = [hi, v];
                s.append(&String::from_utf16_lossy(&units[(hi == 0) as usize..]))
            }
        }
        _ => {
            drop(s);
            return default();
        }
    }
    if !s.hwnd.is_invalid() {
        let _ = InvalidateRect(hwnd, None, false);
    }
    LRESULT(0)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn handle_centers_stay_in_image_pixels() {
        for s in [1., 1.25, 1.5, 1.75, 2., 3.] {
            let handles = handles((100, 100, 500, 300), s).collect::<Vec<_>>();
            assert_eq!(handles.len(), 8);
            for (i, j, r) in handles {
                let (x, y) = (300 + 200 * i, 200 + 100 * j);
                assert_eq!(r.right - r.left, 14. * s);
                assert_eq!(r.bottom - r.top, 14. * s);
                assert_eq!(r.left + r.right, 2. * x as f32);
                assert_eq!(r.top + r.bottom, 2. * y as f32);
                assert!(inside(r, (x, y)));
            }
        }
    }
    #[test]
    fn export_dimensions_nonempty() {
        assert!(CaptureOverlay::default().self_test_render_pipeline())
    }
    #[test]
    fn overlay_wic_pipeline_preserves_srgb_midgray() {
        let engine = Engine::new().unwrap();
        let mut pixels = vec![128; 32 * 32 * 4];
        pixels.iter_mut().skip(3).step_by(4).for_each(|alpha| *alpha = 255);
        let image = Image::new(32, 32, pixels);
        let mark = Shape {
            tool: Line,
            from: (2., 2.),
            to: (4., 4.),
            width: 1.,
            color: [0, 0, 0, 255],
        };
        let (result, width, height) =
            draw::render_cropped_result(&engine, &image, (0, 0, 32, 32), &[mark], 8, 4).unwrap();
        assert_eq!((width, height), (32, 32));
        let offset = (20 * 32 + 20) * 4;
        assert_eq!(result[offset..offset + 4], [128, 128, 128, 255]);
    }
    #[test]
    fn session() {
        unsafe {
            let mut o = CaptureOverlay::default();
            assert!(o.start_capture_session());
            let hwnd = o.state.borrow().hwnd;
            let send = |m, x, y| SendMessageW(hwnd, m, WPARAM(0), LPARAM((x + (y << 16)) as isize));
            send(WM_LBUTTONDOWN, 10, 10);
            send(WM_LBUTTONUP, 109, 89);
            assert_eq!(o.state.borrow().r, (10, 10, 110, 90));
            {
                let mut state = o.state.borrow_mut();
                state.paint().unwrap();
                let ui = state.ui();
                let bars = state.bars.as_ref().unwrap();
                let pen = (
                    (bars.main.left + 69. * ui.scale) as i32,
                    (bars.main.top + 27. * ui.scale) as i32,
                );
                assert_eq!(bars.hit(pen), Some(draw::Hit::Tool(I::Pen)));
                state.pos = pen;
                state.paint().unwrap();
                state.down(false);
                assert_eq!(state.tool, Pen);
                state.ocr = Some("测试 OCR".into());
                state.paint().unwrap();
                let close = ui.ocr().close;
                state.pos = (close.left.ceil() as i32, close.top.ceil() as i32);
                state.down(false);
                assert!(state.ocr.is_none());
            }
            send(WM_LBUTTONDOWN, 40, 40);
            send(WM_LBUTTONUP, 60, 60);
            assert_eq!(o.state.borrow().items.len(), 1);
            assert!(o.self_test_render_pipeline());
            o.state.borrow_mut().action(I::Undo);
            assert!(o.state.borrow().items.is_empty());
            o.state.borrow_mut().action(I::Redo);
            assert_eq!(o.state.borrow().items.len(), 1);
            send(WM_CLOSE, 0, 0);
            assert!(!o.is_active())
        }
    }
}
