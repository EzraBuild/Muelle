//! Menu bar and status pictures: font glyphs, Wi-Fi, bell, battery and usage
//! rings.

use super::*;

/// Shared font glyphs belong to drawing code, which is also used by the
/// standalone diagnostics without a menu bar or application lifecycle.
mod network_glyph {
    pub const WIFI: [char; 4] = ['\u{E872}', '\u{E873}', '\u{E874}', '\u{E701}'];
    pub const WIFI_FULL: char = '\u{E701}';
}

const BATTERY_CRITICAL_PERCENT: u8 = 6;

/// An accessory is red from here down, as in the Dock's card.
const ACCESSORY_LOW_PERCENT: u8 = 20;

/// And yellow from here down, in time to charge it.
const ACCESSORY_MEDIUM_PERCENT: u8 = 40;

const BATTERY_CHARGING_COLOR: D2D1_COLOR_F = rgb(0.20, 0.78, 0.35, 1.0);

const BATTERY_CRITICAL_COLOR: D2D1_COLOR_F = rgb(1.0, 0.27, 0.23, 1.0);

const BATTERY_SAVER_COLOR: D2D1_COLOR_F = rgb(0.98, 0.60, 0.0, 1.0);

fn battery_fill_color(percent: u8, charging: bool, saver: bool, ink: Ink) -> D2D1_COLOR_F {
    if charging {
        BATTERY_CHARGING_COLOR
    } else if percent <= BATTERY_CRITICAL_PERCENT {
        BATTERY_CRITICAL_COLOR
    } else if saver {
        BATTERY_SAVER_COLOR
    } else {
        ink.color()
    }
}

/// An accessory's color, which keeps telling its level while it charges.
/// Darker on a light bar, where the bright ones are hard to see.
fn accessory_color(percent: u8, ink: Ink) -> D2D1_COLOR_F {
    match (percent, ink) {
        (..=ACCESSORY_LOW_PERCENT, Ink::Light) => BATTERY_CRITICAL_COLOR,
        (..=ACCESSORY_LOW_PERCENT, Ink::Dark) => rgb(0.82, 0.13, 0.11, 1.0),
        (..=ACCESSORY_MEDIUM_PERCENT, Ink::Light) => rgb(1.0, 0.80, 0.0, 1.0),
        (..=ACCESSORY_MEDIUM_PERCENT, Ink::Dark) => rgb(0.66, 0.45, 0.0, 1.0),
        (_, Ink::Light) => BATTERY_CHARGING_COLOR,
        (_, Ink::Dark) => rgb(0.09, 0.52, 0.21, 1.0),
    }
}

/// A charging bolt around `center`, with a clear gap cut around it so it reads
/// over the level.
fn draw_bolt(
    dc: &ID2D1DeviceContext,
    center: Vector2,
    height: f32,
    stroke: f32,
    ink: Ink,
) -> Result<()> {
    let width = height * 0.6;
    let at = |x: f32, y: f32| Vector2 {
        X: center.X + (x - 0.5) * width,
        Y: center.Y + (y - 0.5) * height,
    };
    // SAFETY: The geometry, sink and brushes live for the drawing calls.
    unsafe {
        let bolt = dc.GetFactory()?.CreatePathGeometry()?;
        let sink = bolt.Open()?;
        sink.BeginFigure(at(0.62, 0.0), D2D1_FIGURE_BEGIN_FILLED);
        for (x, y) in [
            (0.08, 0.58),
            (0.46, 0.58),
            (0.36, 1.0),
            (0.92, 0.40),
            (0.54, 0.40),
        ] {
            sink.AddLine(at(x, y));
        }
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        let clear = dc.CreateSolidColorBrush(&TRANSPARENT, None)?;
        dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
        dc.DrawGeometry(&bolt, &clear, 2.0 * stroke, None);
        dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
        let ink = dc.CreateSolidColorBrush(&ink.color(), None)?;
        dc.FillGeometry(&bolt, &ink, None);
    }
    Ok(())
}

impl Gfx {
    /// Vector silhouette for `MenuBarIcon::Macos` (26×26 viewBox) rendered crisply
    /// at any display DPI with Direct2D cubic Béziers.
    pub fn macos_icon_brush(&self, side: f32, ink: Ink) -> Result<CompositionSurfaceBrush> {
        let pixels = side.round().max(1.0) as u32;
        let k = pixels as f32 / 26.0;
        let pt = |x: f32, y: f32| Vector2 { X: x * k, Y: y * k };
        self.draw(pixels, pixels, |dc| {
            // SAFETY: The path geometry, sink and solid brush stay alive through FillGeometry.
            unsafe {
                let brush = dc.CreateSolidColorBrush(&ink.color(), None)?;
                let shape = dc.GetFactory()?.CreatePathGeometry()?;
                let sink = shape.Open()?;

                let add_rel =
                    |cx: &mut f32, cy: &mut f32, segs: &[(f32, f32, f32, f32, f32, f32)]| {
                        for &(dx1, dy1, dx2, dy2, dx, dy) in segs {
                            let (x, y) = (*cx, *cy);
                            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                                point1: pt(x + dx1, y + dy1),
                                point2: pt(x + dx2, y + dy2),
                                point3: pt(x + dx, y + dy),
                            });
                            *cx = x + dx;
                            *cy = y + dy;
                        }
                    };

                // Main body (viewBox 0 0 26 26).
                let (mut cx, mut cy) = (23.934, 18.947);
                sink.BeginFigure(pt(cx, cy), D2D1_FIGURE_BEGIN_FILLED);
                add_rel(
                    &mut cx,
                    &mut cy,
                    &[
                        (-0.598, 1.324, -0.884, 1.916, -1.652, 3.086),
                        (-1.073, 1.634, -2.588, 3.673, -4.461, 3.687),
                        (-1.666, 0.014, -2.096, -1.087, -4.357, -1.069),
                        (-2.261, 0.011, -2.732, 1.089, -4.4, 1.072),
                        (-1.873, -0.017, -3.307, -1.854, -4.381, -3.485),
                        (-3.003, -4.575, -3.32, -9.937, -1.464, -12.79),
                    ],
                );
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pt(4.532, 7.425),
                    point2: pt(6.61, 6.237),
                    point3: pt(8.561, 6.237),
                });
                (cx, cy) = (8.561, 6.237);
                add_rel(
                    &mut cx,
                    &mut cy,
                    &[
                        (1.987, 0.0, 3.236, 1.092, 4.879, 1.092),
                        (1.594, 0.0, 2.565, -1.095, 4.863, -1.095),
                        (1.738, 0.0, 3.576, 0.947, 4.889, 2.581),
                        (-4.296, 2.354, -3.598, 8.49, 0.742, 10.132),
                    ],
                );
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);

                // Top leaf.
                (cx, cy) = (16.559, 4.408);
                sink.BeginFigure(pt(cx, cy), D2D1_FIGURE_BEGIN_FILLED);
                add_rel(
                    &mut cx,
                    &mut cy,
                    &[
                        (0.836, -1.073, 1.47, -2.587, 1.24, -4.131),
                        (-1.364, 0.093, -2.959, 0.964, -3.891, 2.092),
                        (-0.844, 1.027, -1.544, 2.553, -1.271, 4.029),
                        (1.488, 0.048, 3.028, -0.839, 3.922, -1.99),
                    ],
                );
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);

                sink.Close()?;
                dc.FillGeometry(&shape, &brush, None);
            }
            Ok(())
        })
    }

    pub fn usage_ring(
        &self,
        used_percent: Option<u8>,
        scale: f32,
        accent: Color,
    ) -> Result<LabelBrush> {
        let side = (18.0 * scale).round();
        let center = side / 2.0;
        let radius = center - 2.0 * scale;
        let stroke = (2.4 * scale).max(1.0);
        let brush = self.draw(side as u32, side as u32, |dc| {
            // SAFETY: Brushes remain alive for the drawing calls.
            unsafe {
                let track = dc.CreateSolidColorBrush(&rgb(0.53, 0.56, 0.6, 0.4), None)?;
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 {
                            X: center,
                            Y: center,
                        },
                        radiusX: radius,
                        radiusY: radius,
                    },
                    &track,
                    stroke,
                    None,
                );
                if let Some(percent) = used_percent {
                    let foreground = dc.CreateSolidColorBrush(
                        &rgb(
                            f32::from(accent.R) / 255.0,
                            f32::from(accent.G) / 255.0,
                            f32::from(accent.B) / 255.0,
                            1.0,
                        ),
                        None,
                    )?;
                    let steps = usize::from(percent) * 36 / 100;
                    for index in 0..steps {
                        let start = -std::f32::consts::FRAC_PI_2
                            + index as f32 * std::f32::consts::TAU / 36.0;
                        let end = start + std::f32::consts::TAU / 36.0;
                        let a = Vector2 {
                            X: center + radius * start.cos(),
                            Y: center + radius * start.sin(),
                        };
                        let b = Vector2 {
                            X: center + radius * end.cos(),
                            Y: center + radius * end.sin(),
                        };
                        dc.DrawLine(a, b, &foreground, stroke, None);
                    }
                }
            }
            Ok(())
        })?;
        Ok(LabelBrush {
            brush,
            width: side,
            height: side,
        })
    }

    /// Symbols from the system icon font (see `icon_font`), centered
    /// in a square. Layers are drawn in order with their opacity, so a dim full
    /// Wi-Fi fan can sit behind the bars actually received.
    pub fn glyph_brush(&self, layers: &[(char, f32)], scale: f32, ink: Ink) -> Result<LabelBrush> {
        self.glyph_brush_in(layers, scale, ink.color())
    }

    /// An accessory's symbol, in the color of its level when that is known.
    pub fn accessory_glyph_brush(
        &self,
        glyph: char,
        percent: Option<u8>,
        scale: f32,
        ink: Ink,
    ) -> Result<LabelBrush> {
        let color = percent.map_or_else(|| ink.color(), |percent| accessory_color(percent, ink));
        self.glyph_brush_in(&[(glyph, 1.0)], scale, color)
    }

    fn glyph_brush_in(
        &self,
        layers: &[(char, f32)],
        scale: f32,
        color: D2D1_COLOR_F,
    ) -> Result<LabelBrush> {
        let side = (18.0 * scale).round();
        // SAFETY: The format lives for the drawing below.
        let format = unsafe {
            let format = self.dwrite.CreateTextFormat(
                icon_font(),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                15.0 * scale,
                w!(""),
            )?;
            format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format
        };
        let brush = self.draw(side as u32, side as u32, |dc| {
            let area = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: side,
                bottom: side,
            };
            // SAFETY: The brush, format and text live for each drawing call.
            unsafe {
                let ink = dc.CreateSolidColorBrush(&color, None)?;
                for &(glyph, opacity) in layers {
                    let mut units = [0u16; 2];
                    let text = glyph.encode_utf16(&mut units);
                    ink.SetOpacity(opacity);
                    dc.DrawText(
                        text,
                        &format,
                        &area,
                        &ink,
                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }
            Ok(())
        })?;
        Ok(LabelBrush {
            brush,
            width: side,
            height: side,
        })
    }

    /// Notification bell glyph, with a crisp red unread dot when `unread` is true.
    pub fn notification_bell_brush(
        &self,
        glyph: char,
        scale: f32,
        ink: Ink,
        unread: bool,
    ) -> Result<LabelBrush> {
        if !unread {
            return self.glyph_brush(&[(glyph, 1.0)], scale, ink);
        }
        let side = (18.0 * scale).round();
        // SAFETY: The format lives for the drawing below.
        let format = unsafe {
            let format = self.dwrite.CreateTextFormat(
                icon_font(),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                15.0 * scale,
                w!(""),
            )?;
            format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format
        };
        let brush = self.draw(side as u32, side as u32, |dc| {
            let area = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: side,
                bottom: side,
            };
            let radius = (2.6 * scale).max(2.0);
            let center = Vector2 {
                X: (side * 0.78).min(side - radius - 0.5),
                Y: (side * 0.24).max(radius + 0.5),
            };
            // SAFETY: Brushes, format and text live for the drawing calls.
            unsafe {
                let ink_brush = dc.CreateSolidColorBrush(&ink.color(), None)?;
                let mut units = [0u16; 2];
                let text = glyph.encode_utf16(&mut units);
                dc.DrawText(
                    text,
                    &format,
                    &area,
                    &ink_brush,
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
                let dot_color = D2D1_COLOR_F {
                    r: 1.0,
                    g: 0.231,
                    b: 0.188,
                    a: 1.0,
                };
                let dot_brush = dc.CreateSolidColorBrush(&dot_color, None)?;
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: center,
                        radiusX: radius,
                        radiusY: radius,
                    },
                    &dot_brush,
                );
            }
            Ok(())
        })?;
        Ok(LabelBrush {
            brush,
            width: side,
            height: side,
        })
    }

    /// Wi-Fi icon filled to `bars` with faint fan background.
    /// If `has_internet` is false, an exclamation mark is drawn beside the Wi-Fi icon.
    pub fn wifi_brush(
        &self,
        bars: u8,
        has_internet: bool,
        scale: f32,
        ink: Ink,
    ) -> Result<LabelBrush> {
        let icon_side = (18.0 * scale).round();
        let width = if has_internet {
            icon_side
        } else {
            (icon_side + 7.0 * scale).round()
        };
        let height = icon_side;
        // SAFETY: The format lives for the drawing below.
        let format = unsafe {
            let format = self.dwrite.CreateTextFormat(
                icon_font(),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                15.0 * scale,
                w!(""),
            )?;
            format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format
        };
        let brush = self.draw(width as u32, height as u32, |dc| {
            let icon_area = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: icon_side,
                bottom: height,
            };
            // SAFETY: The brush, format and text live for each drawing call.
            unsafe {
                let ink_brush = dc.CreateSolidColorBrush(&ink.color(), None)?;
                let wifi_glyph = network_glyph::WIFI[usize::from(bars.clamp(1, 4)) - 1];
                for &(glyph, opacity) in &[(network_glyph::WIFI_FULL, 0.3f32), (wifi_glyph, 1.0f32)]
                {
                    let mut units = [0u16; 2];
                    let text = glyph.encode_utf16(&mut units);
                    ink_brush.SetOpacity(opacity);
                    dc.DrawText(
                        text,
                        &format,
                        &icon_area,
                        &ink_brush,
                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
                if !has_internet {
                    let warn_color = rgb(0.98, 0.60, 0.0, 1.0);
                    let warn_brush = dc.CreateSolidColorBrush(&warn_color, None)?;
                    let ex_x = icon_side + 2.5 * scale;
                    let stroke = (1.8 * scale).max(1.0);
                    let bar_top = height * 0.22;
                    let bar_bottom = height * 0.58;
                    dc.DrawLine(
                        Vector2 {
                            X: ex_x,
                            Y: bar_top,
                        },
                        Vector2 {
                            X: ex_x,
                            Y: bar_bottom,
                        },
                        &warn_brush,
                        stroke,
                        None,
                    );
                    let dot_radius = (stroke * 0.55).max(1.0);
                    let dot_y = height * 0.74;
                    dc.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: Vector2 { X: ex_x, Y: dot_y },
                            radiusX: dot_radius,
                            radiusY: dot_radius,
                        },
                        &warn_brush,
                    );
                }
            }
            Ok(())
        })?;
        Ok(LabelBrush {
            brush,
            width,
            height,
        })
    }

    /// Two switches, one on and one off: the control center glyph.
    pub fn control_center_brush(&self, scale: f32, ink: Ink) -> Result<LabelBrush> {
        let (width, height) = ((19.0 * scale).round(), (16.0 * scale).round());
        let brush = self.draw(width as u32, height as u32, |dc| {
            let pill_height = height * 0.44;
            let radius = pill_height / 2.0;
            let stroke = (1.2 * scale).max(1.0);
            // SAFETY: The brush lives for the drawing calls.
            unsafe {
                let ink = dc.CreateSolidColorBrush(&ink.color(), None)?;
                for (row, knob_right) in [(0.0, true), (height - pill_height, false)] {
                    let pill = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: stroke / 2.0,
                            top: row + stroke / 2.0,
                            right: width - stroke / 2.0,
                            bottom: row + pill_height - stroke / 2.0,
                        },
                        radiusX: radius,
                        radiusY: radius,
                    };
                    dc.DrawRoundedRectangle(&pill, &ink, stroke, None);
                    let center = if knob_right { width - radius } else { radius };
                    dc.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: Vector2 {
                                X: center,
                                Y: row + radius,
                            },
                            radiusX: radius - stroke * 0.3,
                            radiusY: radius - stroke * 0.3,
                        },
                        &ink,
                    );
                }
            }
            Ok(())
        })?;
        Ok(LabelBrush {
            brush,
            width,
            height,
        })
    }

    /// An accessory's level as a plain bar `width` pixels wide, empty when
    /// unknown, with a bolt over it while charging.
    pub fn level_bar_brush(
        &self,
        percent: Option<u8>,
        charging: bool,
        width: f32,
        scale: f32,
        ink: Ink,
    ) -> Result<LabelBrush> {
        let (width, thick) = (width.round(), (5.0 * scale).round());
        // Room for the bolt, with the bar on whole pixels.
        let top = (4.0 * scale).round();
        let height = thick + 2.0 * top;
        let brush = self.draw(width as u32, height as u32, |dc| {
            let bar = |right: f32| D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 0.0,
                    top,
                    right,
                    bottom: top + thick,
                },
                radiusX: thick / 2.0,
                radiusY: thick / 2.0,
            };
            // SAFETY: The brushes live for the drawing calls.
            unsafe {
                let empty = D2D1_COLOR_F {
                    a: 0.22,
                    ..ink.color()
                };
                let track = dc.CreateSolidColorBrush(&empty, None)?;
                dc.FillRoundedRectangle(&bar(width), &track);
                if let Some(percent) = percent.filter(|percent| *percent > 0) {
                    let fill = dc.CreateSolidColorBrush(&accessory_color(percent, ink), None)?;
                    // Never narrower than its round ends.
                    let level = (width * f32::from(percent.min(100)) / 100.0).max(thick);
                    dc.FillRoundedRectangle(&bar(level), &fill);
                }
            }
            if charging {
                let center = Vector2 {
                    X: width / 2.0,
                    Y: height / 2.0,
                };
                draw_bolt(dc, center, height, scale.max(1.0), ink)?;
            }
            Ok(())
        })?;
        Ok(LabelBrush {
            brush,
            width,
            height,
        })
    }

    /// Battery outline filled to `percent`, matching Windows 11 status colors:
    /// green while charging, red when critically low (<= 6%), orange on energy
    /// saver, and the bar ink otherwise.
    pub fn battery_brush(
        &self,
        percent: u8,
        charging: bool,
        saver: bool,
        scale: f32,
        ink: Ink,
    ) -> Result<LabelBrush> {
        let (width, height) = ((26.0 * scale).round(), (12.0 * scale).round());
        let brush = self.draw(width as u32, height as u32, |dc| {
            let stroke = (1.0 * scale).max(1.0);
            let cap = 2.0 * scale;
            let body_right = width - cap - stroke;
            let level = battery_fill_color(percent, charging, saver, ink);
            // SAFETY: The brushes live for the drawing calls.
            unsafe {
                let outline = dc.CreateSolidColorBrush(&ink.faded(), None)?;
                let fill = dc.CreateSolidColorBrush(&level, None)?;
                dc.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: stroke / 2.0,
                            top: stroke / 2.0,
                            right: body_right,
                            bottom: height - stroke / 2.0,
                        },
                        radiusX: 3.0 * scale,
                        radiusY: 3.0 * scale,
                    },
                    &outline,
                    stroke,
                    None,
                );
                dc.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: body_right + stroke,
                            top: height * 0.32,
                            right: width,
                            bottom: height * 0.68,
                        },
                        radiusX: scale,
                        radiusY: scale,
                    },
                    &outline,
                );
                let inset = stroke * 2.0;
                let room = body_right - 2.0 * inset;
                dc.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: inset,
                            top: inset,
                            right: inset + room * f32::from(percent.min(100)) / 100.0,
                            bottom: height - inset,
                        },
                        radiusX: 1.5 * scale,
                        radiusY: 1.5 * scale,
                    },
                    &fill,
                );
            }
            if charging {
                // Over the middle of the body, as on a Mac.
                let center = Vector2 {
                    X: body_right / 2.0,
                    Y: height / 2.0,
                };
                draw_bolt(dc, center, height * 1.04, stroke, ink)?;
            }
            Ok(())
        })?;
        Ok(LabelBrush {
            brush,
            width,
            height,
        })
    }
}

#[cfg(test)]
mod battery_color_tests {
    use super::*;

    #[test]
    fn accessory_color_changes_at_40_and_20_percent() {
        for ink in [Ink::Light, Ink::Dark] {
            let [red, yellow, green] = [20, 40, 41].map(|percent| accessory_color(percent, ink));
            assert!(red != yellow && yellow != green && red != green);
            assert_eq!(accessory_color(0, ink), red);
            assert_eq!(accessory_color(21, ink), yellow);
            assert_eq!(accessory_color(100, ink), green);
        }
    }

    #[test]
    fn battery_color_follows_windows_11_priority_and_thresholds() {
        for percent in [0, 5, 6, 7, 20, 100] {
            for saver in [false, true] {
                assert_eq!(
                    battery_fill_color(percent, true, saver, Ink::Light),
                    BATTERY_CHARGING_COLOR
                );
            }
        }
        for percent in [0, 1, 5, 6] {
            for saver in [false, true] {
                assert_eq!(
                    battery_fill_color(percent, false, saver, Ink::Light),
                    BATTERY_CRITICAL_COLOR
                );
            }
        }
        for percent in [7, 15, 20, 30, 80, 100] {
            assert_eq!(
                battery_fill_color(percent, false, true, Ink::Light),
                BATTERY_SAVER_COLOR
            );
            assert_eq!(
                battery_fill_color(percent, false, false, Ink::Light),
                Ink::Light.color()
            );
            assert_eq!(
                battery_fill_color(percent, false, false, Ink::Dark),
                Ink::Dark.color()
            );
        }
    }
}
