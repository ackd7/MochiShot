//! Image-local pixel coordinates, half-open selections and RGBA annotation colors.
use crate::{
    capture::CapturedImage,
    g2,
    glass::LiquidGlassEngine,
    icons::{draw_mochi_icon, MochiIcon},
    overlay::{AnnotationItem as Item, EditTool::*},
};
use windows::{
    core::{w, Interface, Result},
    Foundation::Numerics::Matrix3x2,
    Win32::Graphics::{
        Direct2D::{Common::*, *},
        DirectWrite::*,
        Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        Imaging::*,
    },
};
type Rt = ID2D1RenderTarget;
type R = D2D_RECT_F;
type P = D2D_POINT_2F;
type Color = [u8; 4];
const WHITE: Color = [255; 4];
const DARK: Color = [25, 32, 48, 255];
const BLUE: Color = [44, 112, 246, 255];
fn rect(x: f32, y: f32, w: f32, h: f32) -> R {
    R {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
fn color(c: Color) -> D2D1_COLOR_F {
    let [r, g, b, a] = c.map(|v| v as f32 / 255.);
    D2D1_COLOR_F { r, g, b, a }
}
fn brush(rt: &Rt, c: Color) -> Result<ID2D1Brush> {
    unsafe { rt.CreateSolidColorBrush(&color(c), None)?.cast() }
}
fn circle(p: P, r: f32) -> D2D1_ELLIPSE {
    D2D1_ELLIPSE {
        point: p,
        radiusX: r,
        radiusY: r,
    }
}
fn format(dw: &IDWriteFactory, size: f32) -> Result<IDWriteTextFormat> {
    unsafe {
        dw.CreateTextFormat(
            w!("Segoe UI"),
            None,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("zh-CN"),
        )
    }
}
fn label(rt: &Rt, dw: &IDWriteFactory, r: R, s: &str, size: f32, c: Color) -> Result<()> {
    unsafe {
        let f = format(dw, size)?;
        f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        rt.DrawText(
            &s.encode_utf16().collect::<Vec<_>>(),
            &f,
            &r,
            &brush(rt, c)?,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
        Ok(())
    }
}
fn tool(i: &Item) -> crate::overlay::EditTool {
    match i {
        Item::Stroke { tool, .. } | Item::Shape { tool, .. } => *tool,
    }
}
#[allow(clippy::too_many_arguments)]
pub fn draw_annotations(
    rt: &Rt,
    d2d_factory: &ID2D1Factory,
    dwrite: &IDWriteFactory,
    round_stroke: &ID2D1StrokeStyle,
    items: &[Item],
    active_draft: Option<&Item>,
    editing_text: Option<usize>,
    caret_tick: bool,
    mosaic_bmp: Option<&ID2D1Bitmap>,
    blur_bmp: Option<&ID2D1Bitmap>,
    filter_origin_x: f32,
    filter_origin_y: f32,
    offset_x: f32,
    offset_y: f32,
) -> Result<()> {
    unsafe {
        let mut step = 0;
        let pos = |(x, y): (f32, f32)| P {
            x: x + offset_x,
            y: y + offset_y,
        };
        for (index, item) in items.iter().chain(active_draft).enumerate() {
            let ends;
            let (pts, c, width, text): (&[_], _, _, _) = match item {
                Item::Stroke {
                    points,
                    color,
                    width,
                    text,
                    ..
                } => (points, *color, *width, text.as_deref().unwrap_or("")),
                Item::Shape {
                    from,
                    to,
                    color,
                    width,
                    ..
                } => {
                    ends = [*from, *to];
                    (&ends, *color, *width, "")
                }
            };
            if pts.is_empty() {
                continue;
            }
            let t = tool(item);
            let a = pos(pts[0]);
            let b = pos(*pts.last().unwrap());
            let width = width.max(1.);
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let r = rect(a.x.min(b.x), a.y.min(b.y), dx.abs(), dy.abs());
            let ink = if matches!(t, Mosaic | Blur) {
                let Some(bitmap) = (if t == Mosaic { mosaic_bmp } else { blur_bmp }) else {
                    continue;
                };
                let bb = rt.CreateBitmapBrush(bitmap, None, None)?;
                bb.SetInterpolationMode(D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR);
                bb.SetTransform(&Matrix3x2::translation(
                    filter_origin_x + offset_x,
                    filter_origin_y + offset_y,
                ));
                bb.cast::<ID2D1Brush>()?
            } else {
                brush(
                    rt,
                    if t == Highlighter {
                        [c[0], c[1], c[2], 255]
                    } else {
                        c
                    },
                )?
            };
            match t {
                Mosaic | Blur if matches!(item, Item::Shape { .. }) => rt.FillRectangle(&r, &ink),
                Pen | Highlighter | Mosaic | Blur => {
                    let path = d2d_factory.CreatePathGeometry()?;
                    let sink = path.Open()?;
                    sink.BeginFigure(a, D2D1_FIGURE_BEGIN_HOLLOW);
                    for pair in pts[1..].windows(2) {
                        let p = pos(pair[0]);
                        let q = pos(pair[1]);
                        sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                            point1: p,
                            point2: P {
                                x: (p.x + q.x) / 2.,
                                y: (p.y + q.y) / 2.,
                            },
                        })
                    }
                    sink.AddLine(b);
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    sink.Close()?;
                    if t == Highlighter {
                        let layer = rt.CreateLayer(None)?;
                        let mut params = D2D1_LAYER_PARAMETERS::default();
                        params.contentBounds = rect(-1e6, -1e6, 2e6, 2e6);
                        params.opacity = 0.38 * c[3] as f32 / 255.;
                        rt.PushLayer(&params, &layer);
                    }
                    if pts.len() == 1 {
                        rt.FillEllipse(&circle(a, width / 2.), &ink)
                    } else {
                        rt.DrawGeometry(&path, &ink, width, round_stroke)
                    }
                    if t == Highlighter {
                        rt.PopLayer()
                    }
                }
                Line => rt.DrawLine(a, b, &ink, width, round_stroke),
                Arrow => {
                    let len = dx.hypot(dy);
                    if len < 0.1 {
                        continue;
                    }
                    let u = width.min(len / 4.);
                    let p = |along: f32, side: f32| P {
                        x: a.x + (dx * along - dy * side) / len,
                        y: a.y + (dy * along + dx * side) / len,
                    };
                    let path = d2d_factory.CreatePathGeometry()?;
                    let s = path.Open()?;
                    s.BeginFigure(a, D2D1_FIGURE_BEGIN_FILLED);
                    for sign in [1., -1.] {
                        let v = u * sign;
                        let neck = p(len - 3. * u, v * 0.7);
                        let wing = p(len - 4. * u, v * 2.);
                        let curve = |ctrl, end| {
                            s.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                                point1: ctrl,
                                point2: end,
                            })
                        };
                        if sign > 0. {
                            curve(p(len * 0.45, v * 0.6), neck);
                            s.AddLine(wing);
                            curve(p(len - u, v), b)
                        } else {
                            curve(p(len - u, v), wing);
                            s.AddLine(neck);
                            curve(p(len * 0.45, v * 0.6), a)
                        }
                    }
                    s.EndFigure(D2D1_FIGURE_END_CLOSED);
                    s.Close()?;
                    rt.FillGeometry(&path, &ink, None)
                }
                Rect => g2::stroke_g2_round_rect(rt, box_rect(r), width * 2., width, color(c))?,
                Ellipse => rt.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: P {
                            x: a.x + dx / 2.,
                            y: a.y + dy / 2.,
                        },
                        radiusX: dx.abs() / 2.,
                        radiusY: dy.abs() / 2.,
                    },
                    &ink,
                    width,
                    None,
                ),
                StepCounter => {
                    step += 1;
                    let rad = (width * 2.).max(13.);
                    let disk = circle(a, rad);
                    rt.FillEllipse(
                        &circle(
                            P {
                                x: a.x,
                                y: a.y + 2.,
                            },
                            rad + 1.,
                        ),
                        &brush(rt, [0, 0, 0, 90])?,
                    );
                    rt.FillEllipse(&disk, &ink);
                    rt.DrawEllipse(&disk, &brush(rt, WHITE)?, 2., None);
                    label(
                        rt,
                        dwrite,
                        rect(a.x - rad, a.y - rad, 2. * rad, 2. * rad),
                        &step.to_string(),
                        rad,
                        WHITE,
                    )?
                }
                Text => {
                    let chars: Vec<_> = text.encode_utf16().collect();
                    let size = width.max(14.);
                    let layout =
                        dwrite.CreateTextLayout(&chars, &format(dwrite, size)?, 16384., 16384.)?;
                    rt.DrawTextLayout(
                        P {
                            x: a.x + 1.,
                            y: a.y + 1.,
                        },
                        &layout,
                        &brush(rt, [0, 0, 0, 150])?,
                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                    );
                    rt.DrawTextLayout(a, &layout, &ink, D2D1_DRAW_TEXT_OPTIONS_NONE);
                    if editing_text == Some(index) {
                        let mut m = Default::default();
                        layout.GetMetrics(&mut m)?;
                        let edge = brush(rt, BLUE)?;
                        rt.DrawRectangle(
                            &rect(
                                a.x - 3.,
                                a.y - 2.,
                                m.widthIncludingTrailingWhitespace.max(12.) + 6.,
                                m.height + 4.,
                            ),
                            &edge,
                            1.,
                            None,
                        );
                        if caret_tick {
                            let (mut x, mut y, mut hit) = (0., 0., Default::default());
                            layout.HitTestTextPosition(
                                chars.len() as u32,
                                false,
                                &mut x,
                                &mut y,
                                &mut hit,
                            )?;
                            rt.FillRectangle(
                                &rect(a.x + x, a.y + y, 1.5, hit.height.max(size)),
                                &ink,
                            )
                        }
                    }
                }
                Move | Eraser => (),
            }
        }
        Ok(())
    }
}
fn box_rect(r: R) -> g2::Rect {
    g2::Rect {
        left: r.left,
        right: r.right,
        top: r.top,
        bottom: r.bottom,
    }
}

/// Selection is (left, top, right, bottom) in source pixels.
pub fn render_cropped_result(
    engine: &LiquidGlassEngine,
    captured: &CapturedImage,
    selection: (i32, i32, i32, i32),
    annotations: &[Item],
    mosaic_block_px: u32,
    blur_radius_px: u32,
) -> Option<(Vec<u8>, i32, i32)> {
    let (x, y, right, bottom) = selection;
    if !captured.valid()
        || x < 0
        || y < 0
        || right <= x
        || bottom <= y
        || right as u32 > captured.width
        || bottom as u32 > captured.height
    {
        return None;
    }
    let (w, h) = ((right - x) as u32, (bottom - y) as u32);
    let mut data = Vec::with_capacity((4 * w * h) as usize);
    for row in y..bottom {
        let start = ((row as u32 * captured.width + x as u32) * 4) as usize;
        data.extend_from_slice(&captured.bgra[start..start + (4 * w) as usize])
    }
    data.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
    if !annotations.is_empty() {
        unsafe {
            let factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let target = engine
                .wic
                .CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)
                .ok()?;
            let pixel = D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            };
            let rt = factory
                .CreateWicBitmapRenderTarget(
                    &target,
                    &D2D1_RENDER_TARGET_PROPERTIES {
                        pixelFormat: pixel,
                        dpiX: 96.,
                        dpiY: 96.,
                        ..Default::default()
                    },
                )
                .ok()?;
            let bitmap = |bytes: &[u8]| {
                rt.CreateBitmap(
                    D2D_SIZE_U {
                        width: w,
                        height: h,
                    },
                    Some(bytes.as_ptr().cast()),
                    4 * w,
                    &D2D1_BITMAP_PROPERTIES {
                        pixelFormat: pixel,
                        dpiX: 96.,
                        dpiY: 96.,
                    },
                )
            };
            let base = bitmap(&data).ok()?;
            let filtered = |kind| -> Result<Option<ID2D1Bitmap>> {
                if !annotations.iter().any(|i| tool(i) == kind) {
                    return Ok(None);
                }
                let mut copy = CapturedImage::new(w, h, data.clone());
                if kind == Mosaic {
                    copy.mosaic(mosaic_block_px)
                } else {
                    copy.blur(blur_radius_px)
                }
                bitmap(&copy.bgra).map(Some)
            };
            let mosaic = filtered(Mosaic).ok()?;
            let blur = filtered(Blur).ok()?;
            let style = factory
                .CreateStrokeStyle(
                    &D2D1_STROKE_STYLE_PROPERTIES {
                        startCap: D2D1_CAP_STYLE_ROUND,
                        endCap: D2D1_CAP_STYLE_ROUND,
                        lineJoin: D2D1_LINE_JOIN_ROUND,
                        miterLimit: 10.,
                        ..Default::default()
                    },
                    None,
                )
                .ok()?;
            rt.BeginDraw();
            rt.DrawBitmap(
                &base,
                None,
                1.,
                D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                None,
            );
            let result = draw_annotations(
                &rt,
                &factory,
                &engine.write,
                &style,
                annotations,
                None,
                None,
                false,
                mosaic.as_ref(),
                blur.as_ref(),
                x as f32,
                y as f32,
                -(x as f32),
                -(y as f32),
            );
            rt.EndDraw(None, None).ok()?;
            result.ok()?;
            drop(rt);
            target.CopyPixels(std::ptr::null(), 4 * w, &mut data).ok()?;
        }
    }
    Some((data, w as i32, h as i32))
}
/// Only overlay controls use this scale. All rectangles, including hit areas,
/// stay in the same image-local physical pixels as the cursor and selection.
#[derive(Clone, Copy)]
pub struct Ui {
    pub area: R,
    pub scale: f32,
}

fn center(r: R) -> P {
    P {
        x: (r.left + r.right) * 0.5,
        y: (r.top + r.bottom) * 0.5,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Tool(MochiIcon),
    Swatch(Color),
    Slider,
    Panel,
}

pub struct Toolbars {
    pub main: R,
    pub properties: R,
    buttons: Vec<(MochiIcon, R)>,
    swatches: Vec<(Color, R)>,
    slider: R,
    track: R,
    separators: Vec<R>,
}

impl Toolbars {
    pub fn hit(&self, p: (i32, i32)) -> Option<Hit> {
        use crate::overlay::inside;
        for &(icon, r) in &self.buttons {
            if inside(r, p) {
                return Some(Hit::Tool(icon));
            }
        }
        for &(c, r) in &self.swatches {
            if inside(r, p) {
                return Some(Hit::Swatch(c));
            }
        }
        if inside(self.slider, p) {
            return Some(Hit::Slider);
        }
        (inside(self.main, p) || inside(self.properties, p)).then_some(Hit::Panel)
    }
    pub fn value_at(&self, x: f32) -> f32 {
        ((x - self.track.left) / (self.track.right - self.track.left)).clamp(0., 1.)
    }
}

pub struct Panel {
    pub bounds: R,
    pub primary: R,
    pub close: R,
}

impl Ui {
    pub fn new(area: R, dpi_scale: f32) -> Self {
        // Last resort for work areas smaller than the 7-column, 3-row layout.
        let scale = dpi_scale
            .clamp(1., 3.)
            .min((area.right - area.left) / 318.)
            .min((area.bottom - area.top) / 246.);
        Self { area, scale }
    }

    fn place(self, x: f32, y: f32, w: f32, h: f32) -> R {
        let a = self.area;
        let pad = 6. * self.scale;
        let w = w.min(a.right - a.left - 2. * pad);
        let h = h.min(a.bottom - a.top - 2. * pad);
        rect(
            x.clamp(a.left + pad, (a.right - pad - w).max(a.left + pad)),
            y.clamp(a.top + pad, (a.bottom - pad - h).max(a.top + pad)),
            w,
            h,
        )
    }
    pub fn ocr(self) -> Panel {
        let s = self.scale;
        let c = center(self.area);
        let r = self.place(c.x - 300. * s, c.y - 180. * s, 600. * s, 360. * s);
        let button = |offset| rect(r.right - offset * s, r.bottom - 52. * s, 80. * s, 40. * s);
        Panel {
            bounds: r,
            primary: button(94.),
            close: button(184.),
        }
    }
    pub fn scroll(self) -> Panel {
        let s = self.scale;
        let r = self.place(
            center(self.area).x - 170. * s,
            self.area.top + 8. * s,
            340. * s,
            56. * s,
        );
        Panel {
            bounds: r,
            primary: rect(r.right - 90. * s, r.top + 8. * s, 80. * s, 40. * s),
            close: R::default(),
        }
    }
    pub fn toolbars(self, selection: R) -> Toolbars {
        use MochiIcon::*;
        let icons = [
            CursorMove,
            Pen,
            Highlighter,
            Line,
            Arrow,
            Rect,
            Ellipse,
            StepNumber,
            TextAa,
            Mosaic,
            Blur,
            Eraser,
            Undo,
            Redo,
            Trash,
            ScrollCapture,
            OcrText,
            Pin,
            SaveDisk,
            CloseCross,
            CheckCopy,
        ];
        let s = self.scale;
        let available = (self.area.right - self.area.left) / s - 12.;
        // Keep full-size targets on portrait and low-resolution monitors.
        const CELL: f32 = 42.;
        const PADDING: f32 = 6.;
        const SEPARATOR: f32 = 8.;
        let row_width = |cols: usize| 2. * PADDING + CELL * cols as f32;
        let cols = if available >= row_width(icons.len()) + 2. * SEPARATOR {
            21
        } else if available >= row_width(12) {
            12
        } else if available >= row_width(11) {
            11
        } else {
            7
        };
        let rows = icons.len().div_ceil(cols);
        let width = (row_width(cols) + if rows == 1 { 2. * SEPARATOR } else { 0. }) * s;
        let height = (2. * PADDING + rows as f32 * CELL) * s;
        let stacked = available < 400.;
        let pw = if stacked { 252. } else { 400. } * s;
        let ph = if stacked { 88. } else { 48. } * s;
        let total = height + 8. * s + ph;
        let below = selection.bottom + 12. * s;
        let above = selection.top - 12. * s - total;
        let y = if below + total <= self.area.bottom - 6. * s {
            below
        } else if above >= self.area.top + 6. * s {
            above
        } else {
            self.area.bottom - total - 14. * s
        };
        let group = self.place(selection.right - width.max(pw), y, width.max(pw), total);
        let main = rect(group.right - width, group.top, width, height);
        let properties = rect(group.right - pw, main.bottom + 8. * s, pw, ph);
        let mut buttons = Vec::with_capacity(icons.len());
        let mut separators = Vec::new();
        let mut gap = 0.;
        for (i, icon) in icons.into_iter().enumerate() {
            let mut left = main.left + (PADDING + CELL * (i % cols) as f32) * s + gap;
            if rows == 1 && (i == 12 || i == 15) {
                separators.push(rect(left + 3.5 * s, main.top + 14. * s, s, 26. * s));
                gap += SEPARATOR * s;
                left += 8. * s;
            }
            buttons.push((
                icon,
                rect(
                    left,
                    main.top + (PADDING + CELL * (i / cols) as f32) * s,
                    CELL * s,
                    CELL * s,
                ),
            ));
        }
        let swatches = [
            [246, 67, 81, 255],
            [255, 143, 38, 255],
            [255, 211, 45, 255],
            [24, 188, 124, 255],
            BLUE,
            DARK,
            WHITE,
        ]
        .into_iter()
        .enumerate()
        .map(|(i, c)| {
            (
                c,
                rect(
                    properties.left + (14. + 32. * i as f32) * s,
                    properties.top + 6. * s,
                    32. * s,
                    36. * s,
                ),
            )
        })
        .collect();
        let slider = rect(
            properties.left + if stacked { 14. } else { 252. } * s,
            properties.bottom - 42. * s,
            if stacked { 224. } else { 136. } * s,
            36. * s,
        );
        let track = rect(
            slider.left + 10. * s,
            center(slider).y - 2. * s,
            slider.right - slider.left - 20. * s,
            4. * s,
        );
        Toolbars {
            main,
            properties,
            buttons,
            swatches,
            slider,
            track,
            separators,
        }
    }
}

fn glass(rt: &Rt, r: R, s: f32) -> Result<()> {
    let bounds = box_rect(r);
    let mut shadow = bounds;
    shadow.top += 2. * s;
    shadow.bottom += 3. * s;
    g2::fill_g2_round_rect(rt, shadow, 17. * s, color([10, 22, 48, 42]))?;
    g2::fill_g2_round_rect(rt, bounds, 17. * s, color([229, 239, 255, 238]))?;
    g2::fill_g2_round_rect(
        rt,
        box_rect(rect(
            r.left + 2. * s,
            r.top + 2. * s,
            r.right - r.left - 4. * s,
            (r.bottom - r.top) * 0.46,
        )),
        15. * s,
        color([255, 255, 255, 78]),
    )?;
    g2::stroke_g2_round_rect(rt, bounds, 17. * s, 1.2 * s, color([255, 255, 255, 230]))
}

fn tooltip(icon: MochiIcon) -> &'static str {
    use MochiIcon::*;
    match icon {
        CursorMove => "移动选区",
        Pen => "画笔",
        Highlighter => "荧光笔",
        Line => "直线",
        Arrow => "箭头",
        Rect => "矩形",
        Ellipse => "椭圆",
        StepNumber => "序号",
        TextAa => "文字",
        Mosaic => "马赛克",
        Blur => "模糊",
        Eraser => "橡皮擦",
        Undo => "撤销  Ctrl+Z",
        Redo => "重做  Ctrl+Y",
        Trash => "清空标注",
        ScrollCapture => "滚动截图  L",
        OcrText => "文字识别  O",
        Pin => "贴图  T",
        SaveDisk => "保存  Ctrl+S",
        CloseCross => "取消  Esc",
        CheckCopy => "复制  Enter",
        CameraCrop => "截图",
    }
}

impl Ui {
    fn pill(self, rt: &Rt, dw: &IDWriteFactory, r: R, text: &str) -> Result<()> {
        g2::fill_g2_round_rect(rt, box_rect(r), 16. * self.scale, color([22, 30, 46, 238]))?;
        label(rt, dw, r, text, 14. * self.scale, WHITE)
    }

    pub fn dimensions(
        self,
        rt: &Rt,
        dw: &IDWriteFactory,
        selection: R,
        origin: (i32, i32),
        bars: Option<&Toolbars>,
    ) -> Result<()> {
        let s = self.scale;
        let text = format!(
            "{} × {}    ({}, {})",
            (selection.right - selection.left) as i32,
            (selection.bottom - selection.top) as i32,
            selection.left as i32 + origin.0,
            selection.top as i32 + origin.1
        );
        let width = (text.len() as f32 * 8. + 24.) * s;
        let mut r = self.place(selection.left, selection.top - 44. * s, width, 32. * s);
        if r.bottom > selection.top - 8. * s
            || bars.is_some_and(|b| r.top < b.properties.bottom && r.bottom > b.main.top)
        {
            r = self.place(selection.left, selection.top + 12. * s, width, 32. * s);
        }
        self.pill(rt, dw, r, &text)
    }

    pub fn draw_toolbars(
        self,
        rt: &Rt,
        dw: &IDWriteFactory,
        b: &Toolbars,
        active: MochiIcon,
        chosen: Color,
        value: f32,
        hover: Option<Hit>,
    ) -> Result<()> {
        let s = self.scale;
        glass(rt, b.main, s)?;
        glass(rt, b.properties, s)?;
        let dark = brush(rt, DARK)?;
        let light = brush(rt, WHITE)?;
        let blue = brush(rt, BLUE)?;
        unsafe {
            for r in &b.separators {
                rt.FillRectangle(r, &brush(rt, [50, 60, 90, 70])?)
            }
            for &(icon, r) in &b.buttons {
                let on = icon == active || icon == MochiIcon::CheckCopy;
                let hot = hover == Some(Hit::Tool(icon));
                if on || hot {
                    g2::fill_g2_round_rect(
                        rt,
                        box_rect(r),
                        12. * s,
                        color(if on { BLUE } else { [191, 216, 255, 255] }),
                    )?;
                }
                let p = center(r);
                draw_mochi_icon(
                    rt,
                    icon,
                    p.x,
                    p.y,
                    22. * s,
                    if on { &light } else { &dark },
                    1.9 * s,
                );
                if hot {
                    let y = if b.main.top - self.area.top >= 46. * s {
                        b.main.top - 40. * s
                    } else {
                        b.properties.bottom + 8. * s
                    };
                    let tip = self.place(p.x - 66. * s, y, 132. * s, 32. * s);
                    self.pill(rt, dw, tip, tooltip(icon))?;
                }
            }
            for &(c, r) in &b.swatches {
                let p = center(r);
                rt.FillEllipse(&circle(p, 11. * s), &brush(rt, c)?);
                if chosen == c || hover == Some(Hit::Swatch(c)) {
                    rt.DrawEllipse(
                        &circle(p, 14. * s),
                        if chosen == c { &dark } else { &blue },
                        2. * s,
                        None,
                    )
                }
            }
            let t = b.track;
            let x = t.left + value.clamp(0., 1.) * (t.right - t.left);
            rt.FillRectangle(&t, &brush(rt, [80, 100, 130, 90])?);
            rt.FillRectangle(&R { right: x, ..t }, &blue);
            let thumb = circle(
                P { x, y: center(t).y },
                if hover == Some(Hit::Slider) { 9. } else { 8. } * s,
            );
            rt.FillEllipse(&thumb, &light);
            rt.DrawEllipse(&thumb, &blue, 2. * s, None);
        }
        Ok(())
    }
}

pub fn draw_magnifier_loupe(
    ui: Ui,
    rt: &Rt,
    dw: &IDWriteFactory,
    img: &CapturedImage,
    cursor: (i32, i32),
    size: (i32, i32),
    hex: bool,
) -> Result<()> {
    unsafe {
        if !img.valid() {
            return Ok(());
        }
        let s = ui.scale;
        let place = |coord: i32, len: f32, end: f32| {
            let p = coord as f32;
            if p + (len + 26.) * s <= end {
                p + 20. * s
            } else {
                p - (len + 20.) * s
            }
        };
        let panel = ui.place(
            place(cursor.0, 178., ui.area.right),
            place(cursor.1, 228., ui.area.bottom),
            178. * s,
            228. * s,
        );
        let (x, y) = (panel.left, panel.top);
        glass(rt, panel, s)?;
        let cell_at = |i: i32, j: i32| {
            rect(
                x + (82. + 14. * i as f32) * s,
                y + (82. + 14. * j as f32) * s,
                14. * s,
                14. * s,
            )
        };
        let sample = |i: i32, j: i32| {
            let u = cursor.0.saturating_add(i).clamp(0, img.width as i32 - 1) as u32;
            let v = cursor.1.saturating_add(j).clamp(0, img.height as i32 - 1) as u32;
            let p = &img.bgra[((v * img.width + u) * 4) as usize..];
            [p[2], p[1], p[0], 255]
        };
        let grid = brush(rt, [128, 128, 128, 120])?;
        let pixel = rt.CreateSolidColorBrush(&color(WHITE), None)?;
        for j in -5..=5 {
            for i in -5..=5 {
                let cell = cell_at(i, j);
                pixel.SetColor(&color(sample(i, j)));
                rt.FillRectangle(&cell, &pixel);
                rt.DrawRectangle(&cell, &grid, s, None)
            }
        }
        let center = cell_at(0, 0);
        rt.DrawRectangle(&center, &brush(rt, DARK)?, 4. * s, None);
        rt.DrawRectangle(&center, &brush(rt, WHITE)?, 2. * s, None);
        let [r, g, b, _] = sample(0, 0);
        let code = if hex {
            format!("#{r:02X}{g:02X}{b:02X}")
        } else {
            format!("rgb({r},{g},{b})")
        };
        label(
            rt,
            dw,
            rect(x, y + 170. * s, 178. * s, 24. * s),
            &format!("{} × {}", size.0, size.1),
            14. * s,
            DARK,
        )?;
        label(
            rt,
            dw,
            rect(x, y + 194. * s, 178. * s, 26. * s),
            &code,
            14. * s,
            DARK,
        )
    }
}

fn button(rt: &Rt, dw: &IDWriteFactory, r: R, text: &str, s: f32, hover: bool) -> Result<()> {
    let fill = if hover { [22, 80, 202, 255] } else { BLUE };
    g2::fill_g2_round_rect(rt, box_rect(r), 12. * s, color(fill))?;
    label(rt, dw, r, text, 14. * s, WHITE)
}

pub fn draw_ocr_overlay(
    ui: Ui,
    rt: &Rt,
    dw: &IDWriteFactory,
    text: &str,
    cursor: (i32, i32),
) -> Result<()> {
    let panel = ui.ocr();
    let r = panel.bounds;
    let s = ui.scale;
    glass(rt, r, s)?;
    let body = R {
        left: r.left + 18. * s,
        top: r.top + 16. * s,
        right: r.right - 18. * s,
        bottom: panel.primary.top - 12. * s,
    };
    unsafe {
        rt.DrawText(
            &text.encode_utf16().collect::<Vec<_>>(),
            &format(dw, 16. * s)?,
            &body,
            &brush(rt, DARK)?,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        )
    }
    button(
        rt,
        dw,
        panel.close,
        "关闭",
        s,
        crate::overlay::inside(panel.close, cursor),
    )?;
    button(
        rt,
        dw,
        panel.primary,
        "复制",
        s,
        crate::overlay::inside(panel.primary, cursor),
    )
}

pub fn draw_scroll_status_bar(
    ui: Ui,
    rt: &Rt,
    dw: &IDWriteFactory,
    frames: usize,
    height: u32,
    cursor: (i32, i32),
) -> Result<()> {
    let panel = ui.scroll();
    let s = ui.scale;
    glass(rt, panel.bounds, s)?;
    label(
        rt,
        dw,
        R {
            right: panel.primary.left,
            ..panel.bounds
        },
        &format!("{frames} 帧   ·   {height} px"),
        15. * s,
        DARK,
    )?;
    button(
        rt,
        dw,
        panel.primary,
        "完成",
        s,
        crate::overlay::inside(panel.primary, cursor),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn contains(outer: R, inner: R) {
        assert!(
            inner.left >= outer.left
                && inner.right <= outer.right
                && inner.top >= outer.top
                && inner.bottom <= outer.bottom,
            "{inner:?} outside {outer:?}"
        );
    }

    fn check_hits(b: &Toolbars) {
        let check = |r: R, hit: Hit| {
            let (x0, x1) = (r.left.ceil() as i32, r.right.ceil() as i32);
            let (y0, y1) = (r.top.ceil() as i32, r.bottom.ceil() as i32);
            for x in [x0 - 1, x0, (x0 + x1) / 2, x1 - 1, x1] {
                for y in [y0 - 1, y0, (y0 + y1) / 2, y1 - 1, y1] {
                    assert_eq!(
                        b.hit((x, y)) == Some(hit),
                        (x0..x1).contains(&x) && (y0..y1).contains(&y),
                        "{hit:?} ({x},{y}) in {r:?}"
                    );
                }
            }
        };
        assert_eq!(b.buttons.len(), 21);
        assert_eq!(b.swatches.len(), 7);
        for &(icon, r) in &b.buttons {
            contains(b.main, r);
            check(r, Hit::Tool(icon));
        }
        for &(c, r) in &b.swatches {
            contains(b.properties, r);
            check(r, Hit::Swatch(c));
        }
        contains(b.properties, b.slider);
        check(b.slider, Hit::Slider);
        assert_eq!(b.value_at(b.track.left), 0.);
        assert_eq!(b.value_at(center(b.track).x), 0.5);
        assert_eq!(b.value_at(b.track.right), 1.);
    }

    #[test]
    fn toolbar_geometry_and_hits_scale_together() {
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            let ui = Ui {
                area: rect(123., 45., 2560., 1440.),
                scale,
            };
            let selection = rect(700., 200., 1300., 480.);
            let b = ui.toolbars(selection);
            let size = |r: R| ((r.right - r.left) / scale, (r.bottom - r.top) / scale);
            assert_eq!(size(b.main), (910., 54.));
            assert_eq!(size(b.properties), (400., 48.));
            assert_eq!(size(b.buttons[0].1), (42., 42.));
            assert_eq!(size(b.swatches[0].1), (32., 36.));
            assert_eq!(size(b.slider), (136., 36.));
            assert_eq!(b.main.top - selection.bottom, 12. * scale);
            assert_eq!(b.properties.top - b.main.bottom, 8. * scale);
            check_hits(&b);
        }
    }

    #[test]
    fn smallest_work_area_fits_wrapped_controls() {
        for area in [rect(60., 20., 768., 1024.), rect(0., 0., 640., 480.)] {
            let ui = Ui::new(area, 3.);
            let b = ui.toolbars(area);
            contains(area, b.main);
            contains(area, b.properties);
            contains(b.properties, b.slider);
            for (_, r) in b.buttons {
                contains(b.main, r);
            }
            for (_, r) in b.swatches {
                contains(b.properties, r);
            }
        }
    }

    #[test]
    fn panels_stay_on_selected_monitor() {
        for scale in [1., 1.25, 1.5, 1.75, 2., 3.] {
            for width in [1080., 1920., 3840.] {
                let area = rect(1543., 117., width, 1440.);
                let ui = Ui::new(area, scale);
                for selection in [
                    area,
                    rect(area.left - 100., area.top, 110., 100.),
                    rect(area.right - 80., area.top, 200., 120.),
                    rect(area.left, area.bottom - 48., 50., 48.),
                    rect(area.right - 50., area.bottom - 48., 50., 48.),
                ] {
                    let b = ui.toolbars(selection);
                    contains(area, b.main);
                    contains(area, b.properties);
                    assert!(b.main.bottom < b.properties.top);
                    if selection.top == area.bottom - 48. {
                        assert!(b.properties.bottom < selection.top);
                    }
                    check_hits(&b);
                }
                for panel in [ui.ocr(), ui.scroll()] {
                    contains(area, panel.bounds);
                    contains(panel.bounds, panel.primary);
                }
                contains(ui.ocr().bounds, ui.ocr().close);
            }
        }
    }

    #[test]
    fn crop_annotations() {
        let engine = LiquidGlassEngine::new().unwrap();
        let src = CapturedImage::new(
            320,
            200,
            (0..64000)
                .flat_map(|i| {
                    [
                        if (i % 320 + i / 320) % 2 == 0 { 240 } else { 0 },
                        60,
                        30,
                        0,
                    ]
                })
                .collect(),
        );
        let red = [255, 0, 0, 255];
        let shape = |tool, y| Item::Shape {
            tool,
            from: (50., y),
            to: (
                120.,
                if matches!(tool, Mosaic | Blur) {
                    y + 20.
                } else {
                    y
                },
            ),
            color: red,
            width: 6.,
        };
        let items = [
            Item::Stroke {
                tool: Pen,
                points: vec![(50., 30.), (85., 30.), (120., 30.)],
                color: red,
                width: 5.,
                text: None,
            },
            shape(Line, 50.),
            shape(Arrow, 70.),
            shape(Mosaic, 80.),
            shape(Blur, 110.),
            Item::Stroke {
                tool: Text,
                points: vec![(50., 140.)],
                color: red,
                width: 22.,
                text: Some("Test".into()),
            },
        ];
        let crop = |items: &[Item]| {
            render_cropped_result(&engine, &src, (40, 20, 280, 180), items, 8, 4).unwrap()
        };
        let (raw, _, _) = crop(&[]);
        let (data, w, h) = crop(&items);
        assert_eq!((w, h, data.len()), (240, 160, 240 * 160 * 4));
        assert!(data.chunks_exact(4).all(|p| p[3] == 255));
        assert_eq!(&data[..40], &raw[..40]);
        assert_eq!(&raw[..4], &[240, 60, 30, 255]);
        let at = |y: usize| 4 * ((y - 20) * 240 + 45);
        for y in [30, 50, 70] {
            assert_eq!(&data[at(y)..at(y) + 4], &[0, 0, 255, 255])
        }
        for y in [90, 120] {
            assert!((115..=125).contains(&data[at(y)]))
        }
        assert!(data[at(139)..].chunks_exact(4).any(|p| p[2] > 200));
    }
}
