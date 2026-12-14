const PAGE_WIDTH: f32 = 476.;
const PAGE_HEIGHT: f32 = 980.;

fn window_bounds(area: RECT, dpi: f32, suggested: Option<RECT>) -> RECT {
    let width = ((PAGE_WIDTH * dpi).round() as i32).min(area.right - area.left);
    let height = ((PAGE_HEIGHT * dpi).round() as i32)
        .min((area.bottom - area.top - (32. * dpi).round() as i32).max(1));
    let left = suggested
        .map_or((area.left + area.right - width) / 2, |r| r.left)
        .clamp(area.left, (area.right - width).max(area.left));
    let top = suggested
        .map_or((area.top + area.bottom - height) / 2, |r| r.top)
        .clamp(area.top, area.bottom - height);
    RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

// On very narrow portrait displays, keep the entire card and title bar reachable.
// Rendering and pointer conversion must use the same fitted scale.
unsafe fn page_scale(h: HWND) -> f32 {
    let dpi = GetDpiForWindow(h) as f32 / 96.;
    let mut client = RECT::default();
    if GetClientRect(h, &mut client).is_ok() && client.right > 0 {
        dpi.min(client.right as f32 / PAGE_WIDTH)
    } else {
        dpi
    }
}

pub struct SettingsCallbacks {
    pub on_rebind_hotkeys:
        Option<Box<dyn Fn(crate::config::HotkeyBinding, crate::config::HotkeyBinding) -> bool>>,
    pub on_trigger_capture: Option<Box<dyn Fn()>>,
}
impl SettingsWindow {
    pub fn render_preview_png(path: &std::path::Path, dark: bool) -> windows::core::Result<()> {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::{
            Graphics::{Direct2D::*, Imaging::*},
            System::Com::*,
        };
        unsafe {
            let _com = crate::Com::new()?;
            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let bmp = wic.CreateBitmap(
                714,
                1212,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapCacheOnLoad,
            )?;
            let f: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dc =
                f.CreateWicBitmapRenderTarget(&bmp, &D2D1_RENDER_TARGET_PROPERTIES::default())?;
            dc.SetDpi(144., 144.);
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            dc.BeginDraw();
            Page::new(AppConfig::default(), Some(dark)).draw_settings_content(&dc, &write)?;
            dc.EndDraw(None, None)?;
            let stream = wic.CreateStream()?;
            let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
            stream.InitializeFromFilename(windows::core::PCWSTR(wide.as_ptr()), 0x40000000)?;
            let enc = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
            enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let (mut frame, mut opts) = (None, None);
            enc.CreateNewFrame(&mut frame, &mut opts)?;
            let frame = frame.unwrap();
            frame.Initialize(None)?;
            frame.SetSize(714, 1212)?;
            let mut format = GUID_WICPixelFormat32bppPBGRA;
            frame.SetPixelFormat(&mut format)?;
            frame.WriteSource(&bmp, std::ptr::null())?;
            frame.Commit()?;
            enc.Commit()?;
            Ok(())
        }
    }
}

use crate::{config::*, g2::*, glass::LiquidGlassEngine, icons::*, theme::*};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Instant,
};
use windows::{
    core::{w, Result},
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Gdi::*,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};
use SeedAccent::*;
const SEEDS: [SeedAccent; 5] = [MochiTeal, MochiJade, OceanBlue, IrisViolet, CoralWarm];
fn scheme(c: &AppConfig, dark: Option<bool>) -> LerpScheme {
    build_scheme(
        SEEDS[c.seed_accent.clamp(0, 4) as usize],
        dark.unwrap_or_else(|| match c.theme_mode {
            1 => false,
            2 => true,
            _ => is_windows_dark_theme_active(),
        }),
    )
}
fn color(Color(r, g, b, a): Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}
fn rect(left: f32, top: f32, right: f32, bottom: f32) -> Rect {
    Rect {
        left,
        top,
        right,
        bottom,
    }
}
fn centered(x: f32, y: f32, w: f32, h: f32) -> Rect {
    rect(x - w / 2., y - h / 2., x + w / 2., y + h / 2.)
}
fn bounds(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.left,
        right: r.right,
        top: r.top,
        bottom: r.bottom,
    }
}
#[derive(Copy, Clone, PartialEq, Debug)]
enum Hit {
    None,
    Camera,
    Min,
    Close,
    Key(usize),
    Reset,
    Control(usize),
    Seed(usize),
    GameToggle,
    AddBlacklist,
    RemoveBlacklist(usize),
}
struct Page {
    c: AppConfig,
    from: LerpScheme,
    to: LerpScheme,
    t: f32,
    pos: [MochiSpring; 7],
    tail: [MochiSpring; 7],
    press: [MochiSpring; 7],
    zones: Vec<(Hit, Rect)>,
    hover: Hit,
    down: Hit,
    drag: Option<(usize, f32, f32)>,
    record: Option<usize>,
    ok: [bool; 2],
    notice: String,
    timeout: f32,
    scroll: f32,
    max: f32,
    speed: f32,
    bounce: MochiSpring,
    last: Instant,
}
fn values(c: &AppConfig) -> [f32; 7] {
    [
        c.auto_start_on_boot as i32,
        c.auto_copy_on_capture as i32,
        c.window_auto_snap as i32,
        c.show_magnifier as i32,
        c.default_save_format,
        c.glass_mode,
        c.theme_mode,
    ]
    .map(|v| v as f32)
}
fn segment(i: usize) -> (f32, f32, usize) {
    if i == 4 {
        (298., 70.5, 2)
    } else {
        (220., 73., 3)
    }
}
impl Page {
    fn new(c: AppConfig, dark: Option<bool>) -> Self {
        let to = scheme(&c, dark);
        let pos = values(&c).map(MochiSpring::new);
        Self {
            c,
            from: to,
            to,
            t: 1.,
            pos,
            tail: pos,
            press: [MochiSpring::new(0.); 7],
            zones: vec![],
            hover: Hit::None,
            down: Hit::None,
            drag: None,
            record: None,
            ok: [true; 2],
            notice: String::new(),
            timeout: 0.,
            scroll: 0.,
            max: 0.,
            speed: 0.,
            bounce: MochiSpring::new(0.),
            last: Instant::now(),
        }
    }
    fn hit(&self, x: f32, y: f32) -> Hit {
        self.zones
            .iter()
            .rev()
            .find(|(k, r)| {
                (y >= 52. || matches!(k, Hit::Camera | Hit::Min | Hit::Close))
                    && x >= r.left
                    && x <= r.right
                    && y >= r.top
                    && y <= r.bottom
            })
            .map_or(Hit::None, |v| v.0)
    }
    unsafe fn draw_settings_content(
        &mut self,
        d: &ID2D1RenderTarget,
        write: &IDWriteFactory,
    ) -> Result<()> {
        let s = lerp_scheme(self.from, self.to, self.t);
        let h = d.GetSize().height;
        self.max = (PAGE_HEIGHT - h).max(0.);
        self.scroll = self.scroll.min(self.max);
        let offset = self.bounce.value - self.scroll;
        self.zones.clear();
        d.Clear(Some(&color(s.background)));
        let brush = d.CreateSolidColorBrush(&color(s.primary), None)?;
        let fill = |r: Rect, radius, c| fill_g2_round_rect(d, r, radius, color(c));
        let text = |label: &str, r: Rect, size, center: bool, bold: bool, c| -> Result<()> {
            let f = write.CreateTextFormat(
                w!("Microsoft YaHei UI"),
                None,
                if bold {
                    DWRITE_FONT_WEIGHT_SEMI_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_NORMAL
                },
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("zh-CN"),
            )?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            if center {
                f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?
            }
            brush.SetColor(&color(c));
            d.DrawText(
                &label.encode_utf16().collect::<Vec<_>>(),
                &f,
                &bounds(r),
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
            Ok(())
        };
        for (name, y, height) in [
            ("快捷键", 82., 168.),
            ("通用与捕获", 294., 276.),
            ("外观与主题", 614., 120.),
        ] {
            let y = y + offset;
            text(
                name,
                rect(26., y - 26., 460., y - 6.),
                14.,
                false,
                false,
                s.on_surface_variant,
            )?;
            fill(rect(16., y, 460., y + height), 26., s.container)?;
        }
        for y in [142., 202., 350., 406., 462., 518., 666.] {
            brush.SetColor(&color(s.divider));
            d.DrawLine(
                D2D_POINT_2F {
                    x: 32.,
                    y: y + offset,
                },
                D2D_POINT_2F {
                    x: 444.,
                    y: y + offset,
                },
                &brush,
                1.,
                None,
            );
        }
        // Game safety card follows the existing card grid and shares its logical DPI space.
        let card_y = 800. + offset;
        text("防误触", rect(26., card_y - 26., 460., card_y - 6.), 14., false, false, s.on_surface_variant)?;
        fill(rect(16., card_y, 460., card_y + 160.), 26., s.container)?;
        let toggle = centered(238., card_y + 34., 420., 48.);
        self.zones.push((Hit::GameToggle, toggle));
        text("游戏全屏防误触", rect(38., card_y + 12., 330., card_y + 56.), 15., false, true, s.on_surface)?;
        let track = centered(412., card_y + 34., 64., 28.);
        fill(track, 14., if self.c.ignore_fullscreen_game { s.primary } else { s.switch_unchecked_track })?;
        stroke_g2_round_rect(d, track, 14., 1., color(s.outline))?;
        fill(centered(if self.c.ignore_fullscreen_game { 425. } else { 399. }, card_y + 34., 24., 24.), 12., Color::rgb(0xffffff))?;
        text("快捷键黑名单", rect(38., card_y + 62., 280., card_y + 100.), 14., false, true, s.on_surface)?;
        let add = centered(398., card_y + 81., 104., 32.);
        self.zones.push((Hit::AddBlacklist, add));
        fill(add, 16., s.primary_container)?;
        text("添加程序", add, 13., true, true, s.on_primary_container)?;
        let mut x = 38.;
        let mut y = card_y + 119.;
        if self.c.blacklist.is_empty() {
            text("暂无黑名单程序，焦点命中后将跳过快捷键", rect(38., y - 12., 440., y + 12.), 12., false, false, s.on_surface_variant)?;
        } else {
            for (i, entry) in self.c.blacklist.iter().enumerate() {
                let label = format!("{} ×", entry);
                let w = ((label.chars().count() as f32 * 7.2) + 24.).min(382.);
                if x + w > 444. { x = 38.; y += 30.; }
                let chip = rect(x, y - 13., x + w, y + 13.);
                self.zones.push((Hit::RemoveBlacklist(i), chip));
                fill(chip, 13., s.primary_container)?;
                text(&label, chip, 12., true, false, s.on_primary_container)?;
                x += w + 8.;
            }
        }
        let rows = [
            (
                "区域截图与批注",
                "点击此行自定义截图热键",
                112.,
                60.,
                Hit::Key(0),
            ),
            (
                "全屏快速截图",
                "直接截取全屏并写入剪贴板",
                172.,
                60.,
                Hit::Key(1),
            ),
            ("", "", 226., 48., Hit::Reset),
            (
                "开机自动启动",
                "登录 Windows 时静默驻留系统托盘",
                322.,
                56.,
                Hit::Control(0),
            ),
            (
                "自动复制到剪贴板",
                "保存图像或贴图时同步写入剪贴板",
                378.,
                56.,
                Hit::Control(1),
            ),
            (
                "智能窗口吸附",
                "框选前自动贴合光标下的窗口边界",
                434.,
                56.,
                Hit::Control(2),
            ),
            (
                "放大镜与像素取色",
                "框选时显示网格，按 C 复制色值",
                490.,
                56.,
                Hit::Control(3),
            ),
            ("默认保存格式", "", 544., 52., Hit::Control(4)),
            ("深浅色", "", 640., 52., Hit::Control(6)),
            ("主题色", "", 700., 68., Hit::None),
        ];
        for (title, mut sub, y, rh, k) in rows {
            let y = y + offset;
            let row = centered(238., y, 444., rh);
            let mut limit = 360.;
            if !matches!(k, Hit::None | Hit::Control(4..)) {
                self.zones.push((k, row));
                if k == self.hover || k == self.down {
                    fill(centered(238., y, 432., rh - 4.), 16., s.row_highlight)?
                }
            }
            match k {
                Hit::Reset => {
                    text(
                        if self.timeout > 0. {
                            &self.notice
                        } else {
                            "恢复默认快捷键"
                        },
                        centered(238., y, 412., rh),
                        15.,
                        false,
                        false,
                        s.primary,
                    )?;
                    continue;
                }
                Hit::Key(i) => {
                    let rec = self.record == Some(i);
                    let label = if rec {
                        sub = "请按组合键 (如 Ctrl+Shift+A)，按 Esc 取消";
                        "按下新按键...".into()
                    } else {
                        if !self.ok[i] {
                            sub = "该快捷键已被其他程序占用，请点击更换"
                        }
                        format_hotkey([self.c.capture_hotkey, self.c.pin_clipboard_hotkey][i])
                    };
                    let width = (label.chars().count() as f32 * 8.8 + 28.).max(114.);
                    limit = 436. - width;
                    let r = centered(444. - width / 2., y, width, 34.);
                    fill(r, 17., if rec { s.primary } else { s.primary_container })?;
                    if rec {
                        stroke_g2_round_rect(
                            d,
                            centered(444. - width / 2., y, width + 5., 39.),
                            19.5,
                            1.5,
                            color(s.primary),
                        )?
                    }
                    text(
                        &label,
                        r,
                        13.,
                        true,
                        true,
                        if rec {
                            s.on_primary
                        } else if !self.ok[i] {
                            s.error
                        } else {
                            s.on_primary_container
                        },
                    )?;
                }
                Hit::Control(i) => {
                    let p = self.pos[i];
                    let a = self.press[i].value;
                    if i < 4 {
                        let track = centered(412., y, 64., 28.);
                        let t = p.value.clamp(0., 1.);
                        let Color(r, g, b, _) = s.switch_unchecked_track;
                        let Color(u, v, w, _) = s.switch_checked_track;
                        fill(
                            track,
                            14.,
                            Color(r + (u - r) * t, g + (v - g) * t, b + (w - b) * t, 1.),
                        )?;
                        stroke_g2_round_rect(d, track, 14., 1., color(s.outline))?;
                        let j = jelly_stretch(p.velocity.abs());
                        let thumb = centered(
                            401. + 22. * p.value,
                            y,
                            38. * (1. + j + 0.14 * a),
                            24. * jelly_cross_scale(j) * (1. + 0.14 * a),
                        );
                        draw_thumb_contact_shadow(d, thumb)?;
                        fill(thumb, (thumb.bottom - thumb.top) / 2., Color::rgb(0xffffff))?;
                    } else {
                        let (x, w, n) = segment(i);
                        let track = rect(x, y - 17., 444., y + 17.);
                        self.zones.push((k, track));
                        fill(track, 17., s.segmented_track)?;
                        let q = self.tail[i].value;
                        let diff = (p.value - q).abs();
                        let height = 29. * (1. + 0.06 * a) / (1. + 0.16 * diff);
                        let thumb = centered(
                            x + 2.5 + w * (1. + q + p.value) / 2.,
                            y,
                            w * (1. + diff) * (1. + 0.07 * a),
                            height,
                        );
                        draw_thumb_contact_shadow(d, thumb)?;
                        fill(thumb, height / 2., s.surface_elevated)?;
                        let labels = [
                            ["PNG", "JPEG", ""],
                            ["液态玻璃", "毛玻璃", "纯色"],
                            ["跟随系统", "浅色", "深色"],
                        ][i - 4];
                        for (j, label) in labels.iter().take(n).enumerate() {
                            let active = p.value.round() == j as f32;
                            text(
                                label,
                                centered(x + 2.5 + w * (j as f32 + 0.5), y, w, 34.),
                                13.,
                                true,
                                active,
                                if active {
                                    s.on_surface
                                } else {
                                    s.on_surface_variant
                                },
                            )?
                        }
                    }
                }
                Hit::None => {
                    for (i, seed) in SEEDS.iter().enumerate() {
                        let x = 226. + 50. * i as f32;
                        let selected = self.c.seed_accent == i as i32;
                        let r = if selected { 15.5 } else { 18. };
                        self.zones.push((Hit::Seed(i), centered(x, y, 44., 44.)));
                        let mut circle = D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x, y },
                            radiusX: r,
                            radiusY: r,
                        };
                        for (clip, c) in [
                            rect(x - r, y - r, x + r, y + 0.5),
                            rect(x - r, y, x + 0.5, y + r),
                            rect(x, y, x + r, y + r),
                        ]
                        .into_iter()
                        .zip(build_scheme(*seed, s.is_dark).pie)
                        {
                            brush.SetColor(&color(c));
                            d.PushAxisAlignedClip(&bounds(clip), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                            d.FillEllipse(&circle, &brush);
                            d.PopAxisAlignedClip();
                        }
                        if selected || self.hover == Hit::Seed(i) {
                            circle.radiusX = 20.;
                            circle.radiusY = 20.;
                            brush.SetColor(&color(s.primary));
                            d.DrawEllipse(&circle, &brush, 2., None)
                        }
                    }
                }
                _ => {}
            }
            if sub.is_empty() {
                text(
                    title,
                    rect(32., row.top, 203., row.bottom),
                    16.,
                    false,
                    false,
                    s.on_surface,
                )?
            } else {
                text(
                    title,
                    rect(32., row.top + 10., limit, row.top + 31.),
                    16.,
                    false,
                    false,
                    s.on_surface,
                )?;
                text(
                    sub,
                    rect(32., row.top + 31., limit, row.top + 50.),
                    13.,
                    false,
                    false,
                    s.on_surface_variant,
                )?
            }
        }
        if self.max > 0. {
            let view = (h - 68.).max(1.);
            let height = view * view / 740.;
            fill(
                rect(
                    469.,
                    60. + (view - height) * self.scroll / self.max,
                    473.,
                    60. + (view - height) * self.scroll / self.max + height,
                ),
                2.,
                s.outline,
            )?
        }
        brush.SetColor(&color(s.background));
        d.FillRectangle(&bounds(rect(0., 0., PAGE_WIDTH, 52.)), &brush);
        text(
            "设置",
            rect(80., 0., 396., 52.),
            17.,
            true,
            true,
            s.on_surface,
        )?;
        for (k, x, r) in [
            (Hit::Camera, 33., 17.),
            (Hit::Min, 404., 16.),
            (Hit::Close, 444., 16.),
        ] {
            self.zones.push((k, centered(x, 26., 2. * r, 2. * r)));
            let hot = k == self.hover;
            brush.SetColor(&color(if hot && k == Hit::Close {
                s.error
            } else if hot {
                s.primary_container
            } else {
                s.container
            }));
            d.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x, y: 26. },
                    radiusX: r,
                    radiusY: r,
                },
                &brush,
            );
            brush.SetColor(&color(if k == Hit::Camera {
                s.primary
            } else if hot && k == Hit::Close {
                Color::rgb(0xffffff)
            } else {
                s.on_surface
            }));
            if k == Hit::Min {
                d.DrawLine(
                    D2D_POINT_2F { x: x - 5.5, y: 26. },
                    D2D_POINT_2F { x: x + 5.5, y: 26. },
                    &brush,
                    1.6,
                    None,
                )
            } else {
                draw_mochi_icon(
                    d,
                    if k == Hit::Camera {
                        MochiIcon::CameraCrop
                    } else {
                        MochiIcon::CloseCross
                    },
                    x,
                    26.,
                    if k == Hit::Camera { 16.5 } else { 12.5 },
                    &brush,
                    1.6,
                )
            }
        }
        Ok(())
    }
}
impl Page {
    fn transition(&mut self) {
        self.from = lerp_scheme(self.from, self.to, self.t);
        self.to = scheme(&self.c, None);
        self.t = 0.;
    }
    fn tick(&mut self) -> bool {
        let dt = self.last.elapsed().as_secs_f32().min(0.05);
        self.last = Instant::now();
        let mut dirty = self.t < 1.;
        self.t = (self.t + dt / 0.42).min(1.);
        if self.timeout > 0. {
            self.timeout -= dt;
            dirty |= self.timeout <= 0.;
        }
        for i in 0..7 {
            self.tail[i].target = self.pos[i].value
        }
        for v in self
            .pos
            .iter_mut()
            .chain(&mut self.press)
            .chain(&mut self.tail)
            .chain([&mut self.bounce])
        {
            if v.value != v.target || v.velocity != 0. {
                dirty = true;
                v.step(dt);
                if (v.value - v.target).abs() < 0.0005 && v.velocity.abs() < 0.005 {
                    *v = MochiSpring::new(v.target)
                }
            }
        }
        if self.speed.abs() > 1. {
            dirty = true;
            let y = self.scroll + self.speed * dt;
            self.scroll = y.clamp(0., self.max);
            if self.scroll != y {
                self.bounce.value = rubber_band(self.scroll - y, 300., 44.);
                self.speed *= 0.6
            } else {
                self.speed *= 0.0018f32.powf(dt)
            }
        } else {
            self.speed = 0.
        }
        dirty
    }
    fn move_to(&mut self, x: f32) {
        if let Some((i, start, base)) = self.drag {
            let raw = if i < 4 {
                base + (x - start) / 22.
            } else {
                let (l, w, _) = segment(i);
                (x - l - 2.5) / w - 0.5
            };
            let bound = raw.clamp(0., if i < 5 { 1. } else { 2. });
            self.pos[i] = MochiSpring::new(bound + rubber_band(raw - bound, 1., 0.22));
        }
    }
    fn set_autostart_state(&mut self, enabled: bool) {
        self.c.auto_start_on_boot = enabled;
        self.pos[0] = MochiSpring::new(enabled as i32 as f32);
        self.tail[0] = self.pos[0];
    }
    fn finish(&mut self, hit: Hit, x: f32) -> Hit {
        let down = std::mem::replace(&mut self.down, Hit::None);
        let drag = self.drag.take();
        if let Hit::Control(i) = down {
            self.press[i].target = 0.;
            if hit == down || drag.is_some() {
                let v = if i < 4 && drag.map_or(true, |(_, start, _)| (start - x).abs() < 3.) {
                    1 - values(&self.c)[i] as i32
                } else {
                    self.pos[i]
                        .value
                        .round()
                        .clamp(0., if i < 5 { 1. } else { 2. }) as i32
                };
                let on = v != 0;
                match i {
                    0 => {
                        if let Err(err) = set_autostart(on) {
                            self.set_autostart_state(self.c.auto_start_on_boot);
                            self.timeout = 4.;
                            self.notice = format!("开机自启更改失败：{err}");
                            return Hit::None;
                        }
                        self.c.auto_start_on_boot = on;
                    }
                    1 => self.c.auto_copy_on_capture = on,
                    2 => self.c.window_auto_snap = on,
                    3 => self.c.show_magnifier = on,
                    4 => self.c.default_save_format = v,
                    5 => self.c.glass_mode = v,
                    _ => {
                        self.c.theme_mode = v;
                        self.transition()
                    }
                }
                let _ = save_config(&self.c);
            }
            self.pos[i].target = values(&self.c)[i];
            return Hit::None;
        }
        if hit != down {
            return Hit::None;
        }
        match hit {
            Hit::Key(i) => self.record = Some(i),
            Hit::Seed(i) => {
                self.c.seed_accent = i as i32;
                self.transition();
                let _ = save_config(&self.c);
            }
            Hit::GameToggle => { self.c.ignore_fullscreen_game = !self.c.ignore_fullscreen_game; let _ = save_config(&self.c); }
            Hit::RemoveBlacklist(i) => { if i < self.c.blacklist.len() { self.c.blacklist.remove(i); let _ = save_config(&self.c); } }
            _ => {}
        }
        hit
    }
}
struct State {
    page: RefCell<Page>,
    hwnd: Cell<HWND>,
    engine: RefCell<Option<LiquidGlassEngine>>,
    callbacks: SettingsCallbacks,
}
pub struct SettingsWindow {
    state: Rc<State>,
}
impl SettingsWindow {
    pub fn new(callbacks: SettingsCallbacks, config: AppConfig) -> Self {
        Self {
            state: Rc::new(State {
                page: RefCell::new(Page::new(config, None)),
                hwnd: Cell::default(),
                engine: RefCell::new(None),
                callbacks,
            }),
        }
    }
    pub fn current_config(&self) -> AppConfig {
        self.state.page.borrow().c.clone()
    }
    pub fn is_open(&self) -> bool {
        !self.state.hwnd.get().is_invalid()
    }
    pub fn notify_hotkey_status(&self, a: bool, b: bool) {
        self.state.page.borrow_mut().ok = [a, b];
        if self.is_open() {
            unsafe {
                let _ = InvalidateRect(self.state.hwnd.get(), None, false);
            }
        }
    }
    pub fn update_autostart(&self, enabled: bool) {
        if self.is_open() {
            self.state.page.borrow_mut().set_autostart_state(enabled);
            unsafe {
                let _ = InvalidateRect(self.state.hwnd.get(), None, false);
            }
        }
    }
    pub fn show_or_activate(&self) {
        unsafe {
            if self.is_open() {
                self.update_autostart(load_config().auto_start_on_boot);
                let h = self.state.hwnd.get();
                let _ = ShowWindow(h, SW_RESTORE);
                let _ = SetForegroundWindow(h);
                return;
            }
            let ok = self.state.page.borrow().ok;
            let mut page = Page::new(load_config(), None);
            page.ok = ok;
            self.state.page.replace(page);
            let name = w!("MochiShot_SettingsWindow_Rust");
            let instance = HINSTANCE(GetModuleHandleW(None).unwrap_or_default().0);
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(wnd_proc),
                hInstance: instance,
                lpszClassName: name,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            });
            let mut cursor = POINT::default();
            let _ = GetCursorPos(&mut cursor);
            let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
            let area = crate::dpi::work_area(monitor).unwrap_or_else(|| RECT {
                right: GetSystemMetrics(SM_CXSCREEN),
                bottom: GetSystemMetrics(SM_CYSCREEN),
                ..Default::default()
            });
            let r = window_bounds(area, crate::dpi::scale(monitor), None);
            if let Ok(h) = CreateWindowExW(
                WS_EX_APPWINDOW,
                name,
                w!("MochiShot 设置"),
                WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                None,
                None,
                instance,
                None,
            ) {
                SetWindowLongPtrW(h, GWLP_USERDATA, Rc::into_raw(self.state.clone()) as isize);
                self.state.hwnd.set(h);
                SetTimer(h, 2, 8, None);
                let _ = ShowWindow(h, SW_SHOW);
                // The first ShowWindow can inherit SW_HIDE from the login launcher.
                if !IsWindowVisible(h).as_bool() {
                    let _ = ShowWindow(h, SW_RESTORE);
                }
                let _ = SetForegroundWindow(h);
            }
        }
    }
}
impl Drop for SettingsWindow {
    fn drop(&mut self) {
        if self.is_open() {
            unsafe {
                let _ = DestroyWindow(self.state.hwnd.get());
            }
        }
    }
}
impl State {
    fn bind(&self, index: Option<usize>, binding: HotkeyBinding) {
        let mut pair = {
            let p = self.page.borrow();
            [p.c.capture_hotkey, p.c.pin_clipboard_hotkey]
        };
        if let Some(i) = index {
            pair[i] = binding
        } else {
            let c = AppConfig::default();
            pair = [c.capture_hotkey, c.pin_clipboard_hotkey]
        }
        let ok = pair[0] != pair[1]
            && self
                .callbacks
                .on_rebind_hotkeys
                .as_ref()
                .map_or(true, |cb| cb(pair[0], pair[1]));
        let mut p = self.page.borrow_mut();
        p.record = None;
        p.timeout = 2.5;
        if ok {
            p.c.capture_hotkey = pair[0];
            p.c.pin_clipboard_hotkey = pair[1];
            p.ok = [true; 2];
            let _ = save_config(&p.c);
        }
        p.notice = if !ok {
            "快捷键被其他软件占用".into()
        } else if index.is_none() {
            "已恢复默认快捷键 (Alt+A)".into()
        } else {
            format!("已更新快捷键：{}", format_hotkey(binding))
        };
    }
    unsafe fn render(&self, h: HWND) -> Result<()> {
        let mut slot = self.engine.borrow_mut();
        if slot.is_none() {
            *slot = Some(LiquidGlassEngine::new()?);
        }
        let engine = slot.as_mut().unwrap();
        engine.ensure_window_swap_chain(h.0 as isize)?;
        let write = engine.write.clone();
        let dc = engine.begin_frame()?;
        let dpi = page_scale(h) * 96.;
        dc.SetDpi(dpi, dpi);
        let draw = self.page.borrow_mut().draw_settings_content(dc, &write);
        dc.SetDpi(96., 96.);
        engine.end_frame()?;
        draw
    }
}
unsafe extern "system" fn wnd_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let ptr = GetWindowLongPtrW(h, GWLP_USERDATA) as *const State;
    if ptr.is_null() {
        return DefWindowProcW(h, msg, wp, lp);
    }
    // Keep state alive through nested messages, including DestroyWindow.
    Rc::increment_strong_count(ptr);
    let state = Rc::from_raw(ptr);
    let page = &state.page;
    let dpi = page_scale(h);
    let mut pt = POINT {
        x: lp.0 as i16 as i32,
        y: (lp.0 >> 16) as i16 as i32,
    };
    if msg == WM_NCHITTEST {
        let _ = ScreenToClient(h, &mut pt);
    }
    let (x, y) = (pt.x as f32 / dpi, pt.y as f32 / dpi);
    match msg {
        WM_NCDESTROY => {
            SetWindowLongPtrW(h, GWLP_USERDATA, 0);
            state.hwnd.set(HWND::default());
            drop(Rc::from_raw(ptr));
            let result = DefWindowProcW(h, msg, wp, lp);
            // The overlay owns its own device. Release this window's resources directly.
            if let Some(mut engine) = state.engine.take() {
                engine.suspend_gpu();
            }
            trim_process_memory();
            return result;
        }
        WM_CLOSE => {
            let _ = DestroyWindow(h);
            return LRESULT(0);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_NCCALCSIZE => return LRESULT(0),
        WM_NCHITTEST => {
            return LRESULT(if y < 52. && page.borrow().hit(x, y) == Hit::None {
                HTCAPTION
            } else {
                HTCLIENT
            } as isize)
        }
        WM_DPICHANGED => {
            let suggested = *(lp.0 as *const RECT);
            let monitor = MonitorFromRect(&suggested, MONITOR_DEFAULTTONEAREST);
            let scale = (wp.0 as u16) as f32 / 96.;
            let r = crate::dpi::work_area(monitor).map_or(suggested, |area| {
                window_bounds(area, scale, Some(suggested))
            });
            let _ = SetWindowPos(
                h,
                None,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        WM_SIZE => {}
        WM_SETTINGCHANGE | WM_THEMECHANGED => page.borrow_mut().transition(),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(h, &mut ps);
            if !IsIconic(h).as_bool() {
                let _ = state.render(h);
            }
            let _ = EndPaint(h, &ps);
            return LRESULT(0);
        }
        WM_TIMER if wp.0 == 3 => {
            let _ = KillTimer(h, 3);
            let _ = DestroyWindow(h);
            if let Some(cb) = &state.callbacks.on_trigger_capture {
                cb()
            }
            return LRESULT(0);
        }
        WM_TIMER if wp.0 == 2 => {
            if !page.borrow_mut().tick() {
                return LRESULT(0);
            }
        }
        WM_MOUSEWHEEL => page.borrow_mut().speed -= (wp.0 >> 16) as i16 as f32 * 3.,
        WM_MOUSEMOVE => {
            let hit = page.borrow().hit(x, y);
            SetCursor(
                LoadCursorW(
                    None,
                    if hit == Hit::None {
                        IDC_ARROW
                    } else {
                        IDC_HAND
                    },
                )
                .unwrap_or_default(),
            );
            let mut p = page.borrow_mut();
            if p.hover == hit && p.drag.is_none() {
                return LRESULT(0);
            }
            p.hover = hit;
            p.move_to(x);
        }
        WM_LBUTTONDOWN => {
            SetCapture(h);
            let mut p = page.borrow_mut();
            p.record = None;
            p.down = p.hit(x, y);
            if let Hit::Control(i) = p.down {
                p.press[i].target = 1.;
                if i >= 4 || x >= 380. {
                    p.drag = Some((i, x, p.pos[i].value));
                    p.move_to(x);
                }
            }
        }
        WM_CAPTURECHANGED => {
            let mut p = page.borrow_mut();
            p.drag = None;
            p.finish(Hit::None, x);
        }
        WM_LBUTTONUP => {
            let action = {
                let mut p = page.borrow_mut();
                let hit = p.hit(x, y);
                p.move_to(x);
                p.finish(hit, x)
            };
            let _ = ReleaseCapture();
            match action {
                Hit::Camera => {
                    let _ = ShowWindow(h, SW_HIDE);
                    SetTimer(h, 3, 120, None);
                }
                Hit::Min => {
                    let _ = ShowWindow(h, SW_MINIMIZE);
                }
                Hit::Close => {
                    let _ = DestroyWindow(h);
                    return LRESULT(0);
                }
                Hit::Reset => state.bind(None, AppConfig::default().capture_hotkey),
                Hit::AddBlacklist => {
                    use windows::Win32::UI::Controls::Dialogs::*;
                    use windows::core::{PCWSTR, PWSTR};
                    let mut file = [0u16; 32768];
                    let filter: Vec<u16> = "Executable files (*.exe)\0*.exe\0All files (*.*)\0*.*\0\0".encode_utf16().collect();
                    let mut ofn = OPENFILENAMEW { lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32, hwndOwner: h, lpstrFilter: PCWSTR(filter.as_ptr()), lpstrFile: PWSTR(file.as_mut_ptr()), nMaxFile: file.len() as u32, Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST, ..Default::default() };
                    if GetOpenFileNameW(&mut ofn).as_bool() {
                        let path = String::from_utf16_lossy(&file[..file.iter().position(|c| *c == 0).unwrap_or(file.len())]);
                        let mut p = page.borrow_mut();
                        if let Some(name) = normalize_blacklist_name(&path) { if !p.c.blacklist.iter().any(|n| n.eq_ignore_ascii_case(&name)) { p.c.blacklist.push(name); let _ = save_config(&p.c); } }
                    }
                }
                _ => {}
            }
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = wp.0 as u32;
            let rec = page.borrow().record;
            if vk == 27 {
                if rec.is_some() {
                    page.borrow_mut().record = None
                } else {
                    let _ = DestroyWindow(h);
                    return LRESULT(0);
                }
            } else if let Some(i) = rec {
                if matches!(vk,16..=18|91|92|160..=165) {
                    return LRESULT(0);
                }
                let mut modifiers = 0;
                for (key, flag) in [(18, 1), (17, 2), (16, 4), (91, 8), (92, 8)] {
                    if GetKeyState(key) < 0 {
                        modifiers |= flag
                    }
                }
                if modifiers == 0 && !matches!(vk, 44 | 112..=135) {
                    let mut p = page.borrow_mut();
                    p.timeout = 2.5;
                    p.notice = "普通按键请搭配 Ctrl / Alt / Shift".into();
                } else {
                    state.bind(Some(i), HotkeyBinding { modifiers, vk })
                }
            } else {
                return DefWindowProcW(h, msg, wp, lp);
            }
        }
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    let _ = InvalidateRect(h, None, false);
    LRESULT(0)
}
#[test]
fn settings_bounds_follow_monitor_dpi_and_work_area() {
    let area = RECT {
        left: -2560,
        top: 40,
        right: 0,
        bottom: 2040,
    };
    for dpi in [1., 1.25, 1.5, 1.75, 2.] {
        let r = window_bounds(area, dpi, None);
        assert_eq!((r.right - r.left) as f32, 476. * dpi);
        assert_eq!((r.bottom - r.top) as f32, (PAGE_HEIGHT * dpi).min(1936.));
        let narrow = RECT { left: -720, ..area };
        let fitted = window_bounds(narrow, dpi, None);
        assert!(fitted.left >= narrow.left && fitted.right <= narrow.right);
        let short = RECT {
            bottom: 780,
            ..area
        };
        let clamped = window_bounds(short, dpi, Some(RECT::default()));
        assert!(clamped.right <= short.right && clamped.left >= short.left);
        assert!(clamped.top >= short.top && clamped.bottom <= short.bottom);
        assert_eq!(
            window_bounds(area, dpi, Some(clamped)).bottom - clamped.top,
            r.bottom - r.top
        );
    }
}

#[test]
fn settings_window_lifecycle() -> Result<()> {
    let _com = crate::Com::new()?;
    let window = SettingsWindow::new(
        SettingsCallbacks {
            on_rebind_hotkeys: None,
            on_trigger_capture: None,
        },
        AppConfig::default(),
    );
    assert!(window.state.engine.borrow().is_none());
    window.show_or_activate();
    assert!(window.is_open());
    let hwnd = window.state.hwnd.get();
    unsafe {
        window.state.render(hwnd)?;
        SendMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
    }
    assert!(!window.is_open());
    assert!(window.state.engine.borrow().is_none());
    window.show_or_activate();
    assert!(window.is_open());
    unsafe {
        let hwnd = window.state.hwnd.get();
        window.state.render(hwnd)?;
        let dpi = page_scale(hwnd);
        let point = LPARAM((444. * dpi) as isize | (((26. * dpi) as isize) << 16));
        SendMessageW(hwnd, WM_LBUTTONDOWN, WPARAM(1), point);
        SendMessageW(hwnd, WM_LBUTTONUP, WPARAM(0), point);
    }
    assert!(!window.is_open());
    assert!(window.state.engine.borrow().is_none());
    Ok(())
}

#[test]
fn settings_preview_png() -> Result<()> {
    for dark in [false, true] {
        let path = std::env::temp_dir().join(format!(
            "MochiShot-settings-{}-{dark}.png",
            std::process::id()
        ));
        SettingsWindow::render_preview_png(&path, dark)?;
        let data = std::fs::read(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert!(data.len() > 4096);
        assert!(data.starts_with(b"\x89PNG\r\n\x1a\n"));
    }
    Ok(())
}
