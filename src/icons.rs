use windows::Win32::Graphics::Direct2D::{Common::*, *};
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MochiIcon {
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
    CheckCopy,
    CloseCross,
    CameraCrop,
}
pub fn draw_mochi_icon(
    rt: &ID2D1RenderTarget,
    icon: MochiIcon,
    cx: f32,
    cy: f32,
    size: f32,
    brush: &ID2D1Brush,
    stroke: f32,
) {
    use MochiIcon::*;
    if size <= 2. {
        return;
    }
    unsafe {
        let r = size * 0.42;
        let p = |x: f32, y: f32| D2D_POINT_2F {
            x: cx + x * r,
            y: cy + y * r,
        };
        let line = |a, b, c, d| rt.DrawLine(p(a, b), p(c, d), brush, stroke, None);
        let path = |points: &[(f32, f32)]| {
            for pair in points.windows(2) {
                let [(a, b), (c, d)] = [pair[0], pair[1]];
                line(a, b, c, d)
            }
        };
        let oval = |x, y, a: f32, b: f32| {
            rt.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: p(x, y),
                    radiusX: a * r,
                    radiusY: b * r,
                },
                brush,
                stroke,
                None,
            )
        };
        let rect = |a, b, c, d, k: f32| {
            rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: p(a, b).x,
                        top: p(a, b).y,
                        right: p(c, d).x,
                        bottom: p(c, d).y,
                    },
                    radiusX: k * r,
                    radiusY: k * r,
                },
                brush,
                stroke,
                None,
            )
        };
        match icon {
            Line => line(-0.8, 0.8, 0.8, -0.8),
            Eraser => {
                path(&[
                    (-0.8, 0.3),
                    (0.25, -0.75),
                    (0.82, -0.18),
                    (-0.1, 0.74),
                    (-0.36, 0.74),
                    (-0.8, 0.3),
                ]);
                line(-0.42, -0.08, 0.15, 0.49);
                line(-0.2, 0.74, 0.8, 0.74)
            }
            ScrollCapture => {
                rect(-0.7, -0.9, 0.7, 0.9, 0.2);
                line(0., -0.5, 0., 0.5);
                path(&[(-0.34, 0.16), (0., 0.5), (0.34, 0.16)])
            }
            OcrText => {
                for x in [-0.8, 0.8] {
                    for y in [-0.8, 0.8] {
                        path(&[(x * 0.5, y), (x, y), (x, y * 0.5)])
                    }
                }
                line(-0.4, -0.35, 0.4, -0.35);
                line(0., -0.35, 0., 0.45)
            }
            CursorMove => {
                line(-0.85, 0.0, 0.85, 0.0);
                line(0.0, -0.85, 0.0, 0.85);
                line(-0.85, 0.0, -0.52, -0.32);
                line(-0.85, 0.0, -0.52, 0.32);
                line(0.85, 0.0, 0.52, -0.32);
                line(0.85, 0.0, 0.52, 0.32);
                line(0.0, -0.85, -0.32, -0.52);
                line(0.0, -0.85, 0.32, -0.52);
                line(0.0, 0.85, -0.32, 0.52);
                line(0.0, 0.85, 0.32, 0.52);
            }
            Pen => {
                path(&[
                    (-0.78, 0.78),
                    (-0.62, 0.22),
                    (0.36, -0.76),
                    (0.76, -0.36),
                    (-0.22, 0.62),
                    (-0.78, 0.78),
                ]);
                line(0.14, -0.54, 0.54, -0.14);
            }
            Highlighter => {
                line(-0.72, 0.72, -0.32, 0.72);
                line(-0.52, 0.45, 0.35, -0.42);
                line(-0.12, 0.68, 0.72, -0.16);
                line(0.35, -0.42, 0.72, -0.16);
                line(-0.52, 0.45, -0.58, 0.72);
                line(-0.12, 0.68, -0.32, 0.72);
            }
            Rect => {
                rect(-0.82, -0.66, 0.82, 0.66, 0.32);
            }
            Ellipse => {
                oval(0., 0., 0.84, 0.68);
            }
            Arrow => {
                line(-0.72, 0.72, 0.72, -0.72);
                line(0.05, -0.72, 0.72, -0.72);
                line(0.72, -0.72, 0.72, -0.05);
            }
            StepNumber => {
                oval(0., 0., 0.84, 0.84);
                line(-0.16, -0.26, 0.06, -0.44);
                line(0.06, -0.44, 0.06, 0.44);
                line(-0.22, 0.44, 0.30, 0.44);
            }
            TextAa => {
                oval(0.58, 0.28, 0.24, 0.34);
                line(-0.72, 0.68, -0.22, -0.68);
                line(-0.22, -0.68, 0.28, 0.68);
                line(-0.55, 0.22, 0.11, 0.22);
                line(0.82, -0.06, 0.82, 0.66);
            }
            Mosaic => {
                rect(-0.8, -0.8, 0.8, 0.8, 0.2);
                for (x, y) in [
                    (-0.52, -0.52),
                    (0.52, -0.52),
                    (0., 0.),
                    (-0.52, 0.52),
                    (0.52, 0.52),
                ] {
                    let a = p(x - 0.19, y - 0.19);
                    let b = p(x + 0.19, y + 0.19);
                    rt.FillRectangle(
                        &D2D_RECT_F {
                            left: a.x,
                            top: a.y,
                            right: b.x,
                            bottom: b.y,
                        },
                        brush,
                    );
                }
            }
            Blur => {
                for sign in [-1., 1.] {
                    let mut last = (0., -0.85);
                    for i in 1..=20 {
                        let t = i as f32 / 20.;
                        let u = 1. - t;
                        let next = (
                            sign * 3. * u * t * (0.65 * u + 0.72 * t),
                            -0.85 * u * u * u - 0.45 * u * u * t
                                + 2.34 * u * t * t
                                + 0.82 * t * t * t,
                        );
                        line(last.0, last.1, next.0, next.1);
                        last = next;
                    }
                }
                line(-0.30, 0.25, 0.30, 0.25);
                line(-0.20, 0.50, 0.20, 0.50);
            }
            Undo => {
                let sign = if icon == Undo { 1. } else { -1. };
                line(-0.72 * sign, -0.18, 0.18 * sign, -0.18);
                let arc = |i: i32| {
                    let a = std::f32::consts::PI * i as f32 / 20.;
                    (sign * (0.18 + 0.42 * a.sin()), 0.24 - 0.42 * a.cos())
                };
                for i in 0..20 {
                    path(&[arc(i), arc(i + 1)])
                }
                line(0.18 * sign, 0.66, -0.35 * sign, 0.66);
                line(-0.75, -0.18, -0.32, -0.58);
                line(-0.75, -0.18, -0.32, 0.22);
            }
            Redo => {
                let sign = if icon == Undo { 1. } else { -1. };
                line(-0.72 * sign, -0.18, 0.18 * sign, -0.18);
                let arc = |i: i32| {
                    let a = std::f32::consts::PI * i as f32 / 20.;
                    (sign * (0.18 + 0.42 * a.sin()), 0.24 - 0.42 * a.cos())
                };
                for i in 0..20 {
                    path(&[arc(i), arc(i + 1)])
                }
                line(0.18 * sign, 0.66, -0.35 * sign, 0.66);
                line(0.75, -0.18, 0.32, -0.58);
                line(0.75, -0.18, 0.32, 0.22);
            }
            Trash => {
                rect(-0.54, -0.45, 0.54, 0.78, 0.22);
                line(-0.72, -0.45, 0.72, -0.45);
                line(-0.28, -0.45, -0.20, -0.72);
                line(-0.20, -0.72, 0.20, -0.72);
                line(0.20, -0.72, 0.28, -0.45);
                line(-0.18, -0.12, -0.18, 0.45);
                line(0.18, -0.12, 0.18, 0.45);
            }
            Pin => {
                line(0.0, 0.22, 0.0, 0.85);
                line(-0.62, 0.22, 0.62, 0.22);
                line(-0.42, -0.68, 0.42, -0.68);
                line(-0.34, -0.68, -0.52, 0.22);
                line(0.34, -0.68, 0.52, 0.22);
            }
            SaveDisk => {
                line(0.0, -0.78, 0.0, 0.28);
                line(0.0, 0.28, -0.42, -0.12);
                line(0.0, 0.28, 0.42, -0.12);
                line(-0.74, 0.38, -0.74, 0.72);
                line(-0.74, 0.72, 0.74, 0.72);
                line(0.74, 0.72, 0.74, 0.38);
            }
            CheckCopy => {
                line(-0.72, 0.06, -0.18, 0.60);
                line(-0.18, 0.60, 0.76, -0.48);
            }
            CloseCross => {
                line(-0.62, -0.62, 0.62, 0.62);
                line(0.62, -0.62, -0.62, 0.62);
            }
            CameraCrop => {
                line(-0.85, -0.48, 0.48, -0.48);
                line(0.48, -0.48, 0.48, 0.85);
                line(-0.48, -0.85, -0.48, 0.48);
                line(-0.48, 0.48, 0.85, 0.48);
            }
        }
    }
}
