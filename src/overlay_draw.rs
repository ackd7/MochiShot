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
fn glass(rt: &Rt, r: R) -> Result<()> {
    let bounds = box_rect(r);
    g2::draw_thumb_contact_shadow(rt, bounds)?;
    g2::fill_g2_round_rect(rt, bounds, 17., color([229, 239, 255, 205]))?;
    g2::fill_g2_round_rect(
        rt,
        box_rect(rect(
            r.left + 2.,
            r.top + 2.,
            r.right - r.left - 4.,
            (r.bottom - r.top) * 0.46,
        )),
        15.,
        color([255, 255, 255, 78]),
    )?;
    g2::stroke_g2_round_rect(rt, bounds, 17., 1.2, color([255, 255, 255, 230]))
}
pub struct ToolbarHits {
    pub buttons: Vec<(MochiIcon, R)>,
    pub swatches: Vec<(Color, R)>,
    pub slider: R,
}
/// The normalized slider controls stroke size or filter strength for the current tool.
pub fn build_and_draw_toolbars(
    rt: &Rt,
    dw: &IDWriteFactory,
    selection: R,
    active: MochiIcon,
    chosen: Color,
    value: f32,
) -> Result<ToolbarHits> {
    unsafe {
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
        let viewport = rt.GetSize();
        let cell = ((viewport.width - 36.) / 21.).clamp(4., 36.);
        let width = cell * 21. + 28.;
        let x = (selection.right - width)
            .min(viewport.width - width - 4.)
            .max(4.);
        let below = selection.bottom + 110. <= viewport.height;
        let y = if below {
            selection.bottom + 8.
        } else if selection.top >= 110. {
            selection.top - 102.
        } else {
            (viewport.height - 102.).max(0.)
        };
        glass(rt, rect(x, y, width, 46.))?;
        let mut buttons = Vec::new();
        let mut left = x + 6.;
        let dark = brush(rt, DARK)?;
        let light = brush(rt, WHITE)?;
        for (i, icon) in icons.into_iter().enumerate() {
            if i == 12 || i == 15 {
                rt.FillRectangle(
                    &rect(left + 3., y + 12., 1., 22.),
                    &brush(rt, [50, 60, 90, 70])?,
                );
                left += 8.
            }
            let r = rect(left, y + 4., cell, 38.);
            let on = icon == active || icon == CheckCopy;
            if on {
                g2::fill_g2_round_rect(rt, box_rect(r), 12., color(BLUE))?
            }
            let key = match icon {
                ScrollCapture => "L",
                OcrText => "O",
                Pin => "T",
                _ => "",
            };
            let cx = left + cell / 2.;
            draw_mochi_icon(
                rt,
                icon,
                cx,
                y + if key.is_empty() { 23. } else { 18. },
                cell * 0.59,
                if on { &light } else { &dark },
                1.7,
            );
            if !key.is_empty() {
                label(rt, dw, rect(left, y + 28., cell, 14.), key, 10., DARK)?
            }
            buttons.push((icon, r));
            left += cell;
        }
        let scale = (width / 312.).min(1.);
        let px = x + width - 312. * scale;
        let py = y + 52.;
        glass(rt, rect(px, py, 312. * scale, 42.))?;
        let mut swatches = Vec::new();
        for (i, c) in [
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
        {
            let cx = px + (20. + 26. * i as f32) * scale;
            let center = P { x: cx, y: py + 21. };
            rt.FillEllipse(&circle(center, 9. * scale), &brush(rt, c)?);
            if chosen == c {
                rt.DrawEllipse(&circle(center, 11. * scale), &dark, 1.5, None)
            }
            swatches.push((c, rect(cx - 12. * scale, py + 8., 24. * scale, 26.)))
        }
        let slider = rect(px + 200. * scale, py + 8., 94. * scale, 26.);
        let knob = slider.left + value.clamp(0., 1.) * 94. * scale;
        let blue = brush(rt, BLUE)?;
        rt.FillRectangle(
            &rect(slider.left, py + 19., 94. * scale, 4.),
            &brush(rt, [80, 100, 130, 70])?,
        );
        rt.FillRectangle(&rect(slider.left, py + 19., knob - slider.left, 4.), &blue);
        let thumb = circle(
            P {
                x: knob,
                y: py + 21.,
            },
            7.,
        );
        rt.FillEllipse(&thumb, &light);
        rt.DrawEllipse(&thumb, &blue, 2., None);
        Ok(ToolbarHits {
            buttons,
            swatches,
            slider,
        })
    }
}

pub fn draw_magnifier_loupe(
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
        let v = rt.GetSize();
        let place = |p: f32, len: f32, limit: f32| {
            if p + len + 18. <= limit {
                p + 18.
            } else {
                (p - len - 18.).max(0.)
            }
        };
        let x = place(cursor.0 as f32, 154., v.width);
        let y = place(cursor.1 as f32, 202., v.height);
        glass(rt, rect(x, y, 154., 202.))?;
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
                let cell = rect(x + 71. + 12. * i as f32, y + 71. + 12. * j as f32, 12., 12.);
                pixel.SetColor(&color(sample(i, j)));
                rt.FillRectangle(&cell, &pixel);
                rt.DrawRectangle(&cell, &grid, 1., None)
            }
        }
        let center = rect(x + 71., y + 71., 12., 12.);
        rt.DrawRectangle(&center, &brush(rt, DARK)?, 4., None);
        rt.DrawRectangle(&center, &brush(rt, WHITE)?, 2., None);
        let [r, g, b, _] = sample(0, 0);
        let code = if hex {
            format!("#{r:02X}{g:02X}{b:02X}")
        } else {
            format!("rgb({r},{g},{b})")
        };
        label(
            rt,
            dw,
            rect(x, y + 146., 154., 24.),
            &format!("{} × {}", size.0, size.1),
            14.,
            DARK,
        )?;
        label(rt, dw, rect(x, y + 170., 154., 24.), &code, 14., DARK)
    }
}
fn button(rt: &Rt, dw: &IDWriteFactory, r: R, s: &str) -> Result<R> {
    g2::fill_g2_round_rect(rt, box_rect(r), 10., color(BLUE))?;
    label(rt, dw, r, s, 14., WHITE)?;
    Ok(r)
}
/// Returns close and copy hit areas, in that order.
pub fn draw_ocr_overlay(rt: &Rt, dw: &IDWriteFactory, r: R, text: &str) -> Result<(R, R)> {
    glass(rt, r)?;
    let body = rect(
        r.left + 14.,
        r.top + 12.,
        r.right - r.left - 28.,
        r.bottom - r.top - 64.,
    );
    unsafe {
        rt.DrawText(
            &text.encode_utf16().collect::<Vec<_>>(),
            &format(dw, 16.)?,
            &body,
            &brush(rt, DARK)?,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        )
    }
    Ok((
        button(
            rt,
            dw,
            rect(r.right - 152., r.bottom - 42., 64., 32.),
            "关闭",
        )?,
        button(
            rt,
            dw,
            rect(r.right - 76., r.bottom - 42., 64., 32.),
            "复制",
        )?,
    ))
}
pub fn draw_scroll_status_bar(
    rt: &Rt,
    dw: &IDWriteFactory,
    x: f32,
    y: f32,
    frames: usize,
    height: u32,
) -> Result<R> {
    glass(rt, rect(x, y, 300., 48.))?;
    label(
        rt,
        dw,
        rect(x, y, 220., 48.),
        &format!("{frames} 帧   ·   {height} px"),
        15.,
        DARK,
    )?;
    button(rt, dw, rect(x + 222., y + 8., 68., 32.), "完成")
}
#[cfg(test)]
mod tests {
    use super::*;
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
