//! Reusable professional-DAW components shared by the Cadence editors.
//!
//! Everything here is custom-painted on the navy-graphite theme: hairline
//! separators, quiet section labels, inset monospace readouts, fixed-size
//! transport buttons, state toggles, rounded navigation pills, aligned
//! parameter rows with units and reset, splitters, and segmented level meters
//! with peak indication. Color is reserved for state that means something:
//! amber for primary/transport, sky blue for selection/navigation, red for
//! clipping.
//!
//! Interactive rows return [`RowResponse`] so callers can implement
//! gesture-level undo: one checkpoint per drag gesture or discrete change.

use crate::theme;
use cadence_core::Waveform;
use eframe::egui::{
    self, Align, Align2, Color32, CursorIcon, FontId, Label, Layout, Pos2, Rect, Response,
    RichText, Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
};
use std::ops::RangeInclusive;

/// What an interactive row did this frame, for gesture-level undo.
#[derive(Clone, Copy, Debug, Default)]
pub struct RowResponse {
    pub changed: bool,
    pub drag_started: bool,
    pub drag_stopped: bool,
    /// Double-click reset on the value readout.
    pub reset: bool,
}

/// Consume the region's full rect so fixed-size child regions cannot shrink.
/// egui measures a child region by its actual `min_rect` usage ("you can
/// request a lot of space and then use less"), so without this the parent
/// advances only by the content height and dead space appears below.
pub fn fill(ui: &mut Ui) {
    let max_rect = ui.max_rect();
    ui.expand_to_include_rect(max_rect);
}

/// [`Ui::allocate_ui_with_layout`] inside a unique ID scope. Default child
/// scopes share their `scope_id` (`parent.with("child")`), which makes
/// persistent widget IDs (scroll areas, combo boxes, text edits) collide
/// across sibling regions. Always give repeated regions a stable salt.
pub fn region<R>(
    ui: &mut Ui,
    salt: impl egui::AsIdSalt,
    size: Vec2,
    layout: Layout,
    add: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    ui.push_id(salt, |ui| ui.allocate_ui_with_layout(size, layout, add))
        .inner
}

/// 1 px horizontal hairline spanning the available width.
pub fn hsep(ui: &mut Ui) {
    let width = ui.available_width().max(1.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 1.0), Sense::hover());
    ui.painter()
        .line_segment([rect.left_top(), rect.right_top()], theme::HAIRLINE);
}

/// 1 px vertical hairline, centered in the current row.
pub fn vsep(ui: &mut Ui) {
    let height = ui.available_height().clamp(10.0, 20.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(1.0, height), Sense::hover());
    ui.painter()
        .line_segment([rect.center_top(), rect.center_bottom()], theme::HAIRLINE);
}

/// Full-band vertical rule for the unified header: separates identity,
/// commands and engine status without floating a 20 px stub.
pub fn header_rule(ui: &mut Ui) {
    let height = (ui.available_height() - 14.0).clamp(12.0, 28.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(1.0, height), Sense::hover());
    ui.painter()
        .line_segment([rect.center_top(), rect.center_bottom()], theme::HAIRLINE);
}

/// Continuous control deck: one raised hardware surface for a group of
/// related segments. Segments are separated by interior hairlines, so the
/// console reads as a single unit instead of a row of competing cards.
pub fn deck<R>(
    ui: &mut Ui,
    salt: impl egui::AsIdSalt,
    size: Vec2,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    region(ui, salt, size, Layout::left_to_right(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let rect = ui.max_rect();
        let painter = ui.painter();
        painter.rect_filled(
            rect.translate(egui::vec2(0.0, 1.0)),
            theme::CORNER,
            Color32::from_black_alpha(45),
        );
        painter.rect_filled(rect, theme::CORNER, theme::BG_DECK);
        painter.rect_stroke(rect, theme::CORNER, theme::HAIRLINE, StrokeKind::Inside);
        // A one-pixel highlight along the top edge lifts the deck off the
        // panel canvas without adding a second border.
        painter.line_segment(
            [
                Pos2::new(rect.left() + 1.0, rect.top() + 1.0),
                Pos2::new(rect.right() - 1.0, rect.top() + 1.0),
            ],
            Stroke::new(1.0, Color32::from_white_alpha(11)),
        );
        let result = add(ui);
        fill(ui);
        result
    })
    .inner
}

/// One labeled segment of a [`deck`]: 14 px caption band above the controls,
/// sized exactly so neighboring segments never shift.
pub fn deck_segment<R>(
    ui: &mut Ui,
    salt: impl egui::AsIdSalt,
    caption: &str,
    width: f32,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let height = ui.available_height();
    region(
        ui,
        salt,
        egui::vec2(width, height),
        Layout::top_down(Align::LEFT),
        |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.allocate_ui_with_layout(
                egui::vec2(width, 14.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(caption)
                            .size(10.0)
                            .strong()
                            .variation("wght", 600.0)
                            .extra_letter_spacing(0.6)
                            .color(theme::FAINT),
                    );
                    fill(ui);
                },
            );
            let result = ui.allocate_ui_with_layout(
                egui::vec2((width - 20.0).max(24.0), (height - 14.0).max(24.0)),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.add_space(10.0);
                    add(ui)
                },
            );
            fill(ui);
            result.inner
        },
    )
    .inner
}

/// Interior hairline between deck segments.
pub fn deck_separator(ui: &mut Ui) {
    let height = ui.available_height();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(1.0, height), Sense::hover());
    ui.painter().line_segment(
        [
            Pos2::new(rect.center().x, rect.top() + 6.0),
            Pos2::new(rect.center().x, rect.bottom() - 6.0),
        ],
        theme::HAIRLINE,
    );
}

/// Inset status pill: a semantic dot plus a short monospace readout. Used for
/// the audio-engine state in the unified header.
pub fn status_pill(ui: &mut Ui, color: Color32, label: &str, tooltip: &str) -> Response {
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), FontId::monospace(11.0), theme::MUTED);
    let width = galley.size().x + 30.0;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 24.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, egui::CornerRadius::same(12), theme::BG_INSET);
    painter.rect_stroke(
        rect,
        egui::CornerRadius::same(12),
        theme::HAIRLINE,
        StrokeKind::Inside,
    );
    painter.circle_filled(Pos2::new(rect.left() + 11.0, rect.center().y), 3.5, color);
    painter.text(
        Pos2::new(rect.left() + 20.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::monospace(11.0),
        theme::MUTED,
    );
    response.on_hover_text(tooltip)
}

/// Secondary action with an accent outline: used for Save while the project
/// has unsaved changes, so the commit action reads as the next step without
/// competing with the amber transport fill.
pub fn action_button_emphasis(ui: &mut Ui, label: &str, tooltip: &str, enabled: bool) -> Response {
    let font_id = theme::semibold_font(12.5);
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), font_id.clone(), theme::ACCENT_BRIGHT);
    let size = egui::vec2(galley.size().x + 34.0, 28.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let painter = ui.painter();
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let fill = if !enabled {
        theme::BG_PANEL
    } else if pressed {
        theme::ACCENT_FILL
    } else if hovered {
        theme::mix(theme::ACCENT_FILL, theme::BG_HOVER, 0.5)
    } else {
        theme::BG_RAISED
    };
    painter.rect_filled(rect, theme::CORNER, fill);
    painter.rect_stroke(
        rect,
        theme::CORNER,
        if enabled {
            Stroke::new(1.0, theme::ACCENT)
        } else {
            theme::HAIRLINE
        },
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font_id,
        if enabled {
            theme::ACCENT_BRIGHT
        } else {
            theme::FAINT
        },
    );
    response.on_hover_text(tooltip)
}

/// Small semantic status light with an explanatory hover target.
pub fn status_dot(ui: &mut Ui, color: Color32, tooltip: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, color);
    response.on_hover_text(tooltip)
}

/// Cadence's vector brand mark: a compact amber tile with an audio-waveform
/// cutout. No image asset or font glyph is required.
pub fn brand_mark(ui: &mut Ui) -> Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(26.0, 26.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(
        rect.translate(egui::vec2(0.0, 1.0)),
        theme::CORNER_LG,
        Color32::from_black_alpha(80),
    );
    painter.rect_filled(rect, theme::CORNER_LG, theme::ACCENT);
    for (index, height) in [8.0_f32, 14.0, 18.0, 11.0].into_iter().enumerate() {
        let x = rect.left() + 6.0 + index as f32 * 4.5;
        let bar = Rect::from_center_size(Pos2::new(x, rect.center().y), egui::vec2(2.5, height));
        painter.rect_filled(bar, 1.25, theme::ACCENT_INK);
    }
    response.on_hover_text("Cadence Studio")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowControl {
    Minimize,
    Maximize,
    Restore,
    Close,
}

/// Borderless-window control drawn entirely with vector shapes. `height`
/// matches the hosting title band so its hover fill reaches both edges.
pub fn window_control_sized(
    ui: &mut Ui,
    control: WindowControl,
    height: f32,
    tooltip: &str,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(42.0, height), Sense::click());
    let painter = ui.painter();
    let hovered = response.hovered();
    let close = control == WindowControl::Close;
    if hovered {
        painter.rect_filled(
            rect,
            0.0,
            if close {
                theme::WARNING
            } else {
                theme::BG_HOVER
            },
        );
    } else if response.is_pointer_button_down_on() {
        painter.rect_filled(rect, 0.0, theme::BG_ACTIVE);
    }
    let foreground = if hovered && close {
        Color32::WHITE
    } else if hovered {
        theme::TEXT
    } else {
        theme::MUTED
    };
    let center = rect.center();
    let stroke = Stroke::new(1.4, foreground);
    match control {
        WindowControl::Minimize => {
            painter.line_segment(
                [
                    Pos2::new(center.x - 5.0, center.y + 4.0),
                    Pos2::new(center.x + 5.0, center.y + 4.0),
                ],
                stroke,
            );
        }
        WindowControl::Maximize => {
            painter.rect_stroke(
                Rect::from_center_size(center, egui::vec2(10.0, 10.0)),
                0.0,
                stroke,
                StrokeKind::Inside,
            );
        }
        WindowControl::Restore => {
            let back =
                Rect::from_center_size(center + egui::vec2(-2.0, -2.0), egui::vec2(8.0, 8.0));
            let front = Rect::from_center_size(center + egui::vec2(2.0, 2.0), egui::vec2(8.0, 8.0));
            painter.rect_stroke(back, 0.0, stroke, StrokeKind::Inside);
            painter.rect_filled(
                front,
                0.0,
                if hovered {
                    theme::BG_HOVER
                } else {
                    theme::BG_PANEL
                },
            );
            painter.rect_stroke(front, 0.0, stroke, StrokeKind::Inside);
        }
        WindowControl::Close => {
            painter.line_segment(
                [
                    Pos2::new(center.x - 5.0, center.y - 5.0),
                    Pos2::new(center.x + 5.0, center.y + 5.0),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x + 5.0, center.y - 5.0),
                    Pos2::new(center.x - 5.0, center.y + 5.0),
                ],
                stroke,
            );
        }
    }
    response.on_hover_text(tooltip)
}

/// Bottom-right resize affordance for the custom borderless shell.
pub fn resize_grip(ui: &mut Ui) -> Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), Sense::click_and_drag());
    if response.drag_started() {
        ui.ctx()
            .send_viewport_cmd(egui::ViewportCommand::BeginResize(
                egui::ResizeDirection::SouthEast,
            ));
    }
    let active = response.hovered() || response.dragged();
    if active {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeSouthEast);
    }
    let color = if active {
        theme::SELECT
    } else {
        theme::LINE_STRONG
    };
    for offset in [4.0_f32, 8.0, 12.0] {
        ui.painter().line_segment(
            [
                Pos2::new(rect.right() - offset, rect.bottom() - 2.0),
                Pos2::new(rect.right() - 2.0, rect.bottom() - offset),
            ],
            Stroke::new(1.2, color),
        );
    }
    response.on_hover_text("Resize window")
}

/// Toolbar action with a clear primary/secondary hierarchy. Disabled actions
/// remain visible but cannot produce click responses.
pub fn action_button(
    ui: &mut Ui,
    label: &str,
    tooltip: &str,
    primary: bool,
    enabled: bool,
) -> Response {
    action_button_metrics(
        ui,
        label,
        tooltip,
        primary,
        enabled,
        ActionButtonMetrics {
            height: 28.0,
            horizontal_padding: 22.0,
            min_width: 0.0,
        },
    )
}

/// Primary/secondary action with a guaranteed minimum width, used for fixed
/// dialog footers where the commit action must remain visible and substantial.
pub fn action_button_width(
    ui: &mut Ui,
    label: &str,
    tooltip: &str,
    primary: bool,
    enabled: bool,
    min_width: f32,
) -> Response {
    action_button_metrics(
        ui,
        label,
        tooltip,
        primary,
        enabled,
        ActionButtonMetrics {
            height: 32.0,
            horizontal_padding: 22.0,
            min_width,
        },
    )
}

struct ActionButtonMetrics {
    height: f32,
    horizontal_padding: f32,
    min_width: f32,
}

fn action_button_metrics(
    ui: &mut Ui,
    label: &str,
    tooltip: &str,
    primary: bool,
    enabled: bool,
    metrics: ActionButtonMetrics,
) -> Response {
    let font_id = theme::semibold_font(12.5);
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        font_id.clone(),
        if primary {
            theme::ACCENT_INK
        } else {
            theme::TEXT
        },
    );
    let size = egui::vec2(
        (galley.size().x + metrics.horizontal_padding).max(metrics.min_width),
        metrics.height,
    );
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let painter = ui.painter();
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let fill = if !enabled {
        // Disabled actions sink toward the panel canvas.
        theme::BG_PANEL
    } else if primary {
        if pressed {
            theme::ACCENT.gamma_multiply(0.82)
        } else if hovered {
            theme::ACCENT_BRIGHT
        } else {
            theme::ACCENT
        }
    } else if pressed {
        theme::BG_ACTIVE
    } else if hovered {
        theme::BG_HOVER
    } else {
        // Secondary by default: a quiet raised chip, never amber.
        theme::BG_RAISED
    };
    painter.rect_filled(rect, theme::CORNER, fill);
    let border = if !enabled {
        theme::HAIRLINE
    } else if primary {
        Stroke::new(1.0, theme::ACCENT_BRIGHT)
    } else if hovered {
        Stroke::new(1.0, theme::LINE_STRONG)
    } else {
        theme::HAIRLINE
    };
    painter.rect_stroke(rect, theme::CORNER, border, StrokeKind::Inside);
    let foreground = if !enabled {
        theme::FAINT
    } else if primary {
        theme::ACCENT_INK
    } else if hovered {
        theme::TEXT
    } else {
        theme::MUTED
    };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font_id,
        foreground,
    );
    response.on_hover_text(tooltip)
}

/// Inset LCD-style monospace readout well with an exact size (fixed chrome
/// controls use this so neighboring controls never shift).
pub fn readout_sized(ui: &mut Ui, text: &str, size: f32, color: Color32, exact: Vec2) -> Response {
    readout_paint(ui, text, FontId::monospace(size), color, exact)
}

fn readout_paint(
    ui: &mut Ui,
    text: &str,
    font_id: FontId,
    color: Color32,
    desired: Vec2,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(desired, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(
        rect.translate(egui::vec2(0.0, 1.0)),
        theme::CORNER,
        Color32::from_black_alpha(55),
    );
    painter.rect_filled(rect, theme::CORNER, theme::BG_INSET);
    painter.rect_stroke(
        rect,
        theme::CORNER,
        Stroke::new(1.0, theme::LINE_STRONG),
        StrokeKind::Inside,
    );
    painter.line_segment(
        [
            Pos2::new(rect.left() + 4.0, rect.top() + 1.0),
            Pos2::new(rect.right() - 4.0, rect.top() + 1.0),
        ],
        Stroke::new(1.0, Color32::from_white_alpha(14)),
    );
    painter.text(rect.center(), Align2::CENTER_CENTER, text, font_id, color);
    response
}

/// Live oscillator shape drawn from the actual instrument parameter. This is
/// a parameter preview, not an audio-scope: it makes the selected waveform
/// scannable without inventing meter or analysis data.
pub fn waveform_preview(ui: &mut Ui, waveform: Waveform, height: f32) -> Response {
    let width = ui.available_width().max(80.0);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, theme::CORNER, theme::BG_INSET);
    painter.rect_stroke(rect, theme::CORNER, theme::HAIRLINE, StrokeKind::Inside);
    let plot = rect.shrink2(egui::vec2(10.0, 8.0));
    painter.line_segment(
        [plot.left_center(), plot.right_center()],
        Stroke::new(1.0, theme::GRID_SUB),
    );
    for fraction in [0.25, 0.5, 0.75] {
        let x = plot.left() + plot.width() * fraction;
        painter.line_segment(
            [Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())],
            Stroke::new(1.0, theme::GRID_SUB),
        );
    }
    let points: Vec<Pos2> = (0..=128)
        .map(|index| {
            let phase = index as f32 / 128.0 * std::f32::consts::TAU * 2.0;
            let sample = match waveform {
                Waveform::Sine => phase.sin(),
                Waveform::Triangle => (phase.sin()).asin() * (2.0 / std::f32::consts::PI),
                Waveform::Saw => {
                    let cycle = phase / std::f32::consts::TAU;
                    2.0 * (cycle - (cycle + 0.5).floor())
                }
                Waveform::Square => {
                    if phase.sin() >= 0.0 {
                        0.85
                    } else {
                        -0.85
                    }
                }
            };
            Pos2::new(
                plot.left() + plot.width() * index as f32 / 128.0,
                plot.center().y - sample * plot.height() * 0.42,
            )
        })
        .collect();
    painter.add(Shape::line(points, Stroke::new(1.6, theme::SELECT)));
    response.on_hover_text(format!("{} oscillator shape", waveform.label()))
}

/// ADSR curve drawn from the same four values edited by the rows below.
/// Segment widths and sustain height are normalized to the well, so both very
/// short and very long envelopes remain readable.
pub fn envelope_preview(
    ui: &mut Ui,
    attack: f32,
    decay: f32,
    sustain: f32,
    release: f32,
    height: f32,
) -> Response {
    let width = ui.available_width().max(80.0);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, theme::CORNER, theme::BG_INSET);
    painter.rect_stroke(rect, theme::CORNER, theme::HAIRLINE, StrokeKind::Inside);
    let plot = Rect::from_min_max(
        rect.left_top() + egui::vec2(10.0, 8.0),
        rect.right_bottom() - egui::vec2(10.0, 18.0),
    );
    for fraction in [0.25, 0.5, 0.75] {
        let y = plot.top() + plot.height() * fraction;
        painter.line_segment(
            [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
            Stroke::new(1.0, theme::GRID_SUB),
        );
    }
    let attack = attack.max(0.001);
    let decay = decay.max(0.001);
    let release = release.max(0.001);
    let sustain = sustain.clamp(0.0, 1.0);
    let hold = (attack + decay + release) * 0.45;
    let total = attack + decay + hold + release;
    let attack_w = plot.width() * attack / total;
    let decay_w = plot.width() * decay / total;
    let hold_w = plot.width() * hold / total;
    let sustain_y = plot.bottom() - plot.height() * sustain;
    let points = [
        plot.left_bottom(),
        Pos2::new(plot.left() + attack_w, plot.top()),
        Pos2::new(plot.left() + attack_w + decay_w, sustain_y),
        Pos2::new(plot.left() + attack_w + decay_w + hold_w, sustain_y),
        plot.right_bottom(),
    ];
    // A quiet area fill made from real curve samples; no analysis data.
    for index in 0..points.len() - 1 {
        let start = points[index];
        let end = points[index + 1];
        let steps = ((end.x - start.x).max(1.0) / 3.0) as usize;
        for step in 0..steps {
            let t0 = step as f32 / steps as f32;
            let t1 = (step + 1) as f32 / steps as f32;
            let x0 = start.x + (end.x - start.x) * t0;
            let x1 = start.x + (end.x - start.x) * t1;
            let y0 = start.y + (end.y - start.y) * t0;
            let y1 = start.y + (end.y - start.y) * t1;
            painter.add(Shape::convex_polygon(
                vec![
                    Pos2::new(x0, y0),
                    Pos2::new(x1, y1),
                    Pos2::new(x1, plot.bottom()),
                    Pos2::new(x0, plot.bottom()),
                ],
                theme::SELECT_FILL_SOFT,
                Stroke::NONE,
            ));
        }
    }
    painter.add(Shape::line(
        points.to_vec(),
        Stroke::new(1.7, theme::SELECT),
    ));
    for point in points.iter().take(points.len() - 1) {
        painter.circle_filled(*point, 2.2, theme::SELECT);
    }
    let labels = [
        ("A", plot.left(), plot.left() + attack_w),
        (
            "D",
            plot.left() + attack_w,
            plot.left() + attack_w + decay_w,
        ),
        (
            "S",
            plot.left() + attack_w + decay_w,
            plot.left() + attack_w + decay_w + hold_w,
        ),
        ("R", plot.left() + attack_w + decay_w + hold_w, plot.right()),
    ];
    for (label, left, right) in labels {
        if right - left >= 8.0 {
            painter.text(
                Pos2::new((left + right) * 0.5, rect.bottom() - 7.0),
                Align2::CENTER_CENTER,
                label,
                FontId::monospace(9.0),
                theme::FAINT,
            );
        }
    }
    response.on_hover_text(format!(
        "Envelope · attack {attack:.2}s · decay {decay:.2}s · sustain {:.0}% · release {release:.2}s",
        sustain * 100.0
    ))
}

/// Shared note painting for Arrange and Piano Roll. Track color stays constant;
/// velocity belongs in the velocity lane rather than changing note identity.
pub fn paint_note(
    painter: &egui::Painter,
    rect: Rect,
    fill: Color32,
    selected: bool,
    label: Option<&str>,
    label_size: f32,
) {
    let radius =
        egui::CornerRadius::same((rect.width().min(rect.height()) * 0.20).clamp(1.0, 4.0) as u8);
    let body = theme::mix(fill, theme::BG_PANEL, 0.78);
    painter.rect_filled(
        rect.translate(egui::vec2(0.0, 1.0)),
        radius,
        Color32::from_black_alpha(75),
    );
    painter.rect_filled(rect, radius, body);
    if rect.width() > 4.0 && rect.height() > 3.0 {
        // A quiet edge keeps short Arrange notes and dense Piano Roll chords
        // readable without increasing their geometry or hiding the grid.
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0, theme::mix(fill, theme::BG_INSET, 0.45)),
            StrokeKind::Inside,
        );
    }
    if rect.width() > 10.0 && rect.height() > 7.0 {
        painter.line_segment(
            [
                Pos2::new(rect.left() + 3.0, rect.top() + 1.0),
                Pos2::new(rect.right() - 3.0, rect.top() + 1.0),
            ],
            Stroke::new(2.0, fill),
        );
    }
    let ink = theme::contrasting_text(body);
    if selected {
        painter.rect_stroke(
            rect.expand(1.0),
            radius,
            Stroke::new(2.0, theme::SELECT),
            StrokeKind::Inside,
        );
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0, theme::BG_INSET),
            StrokeKind::Inside,
        );
        if rect.width() >= 14.0 {
            painter.line_segment(
                [
                    Pos2::new(rect.right() - 3.0, rect.top() + 2.0),
                    Pos2::new(rect.right() - 3.0, rect.bottom() - 2.0),
                ],
                Stroke::new(2.0, ink),
            );
        }
    }
    if let Some(label) = label {
        let font_id = theme::semibold_font(label_size);
        let galley = painter.layout_no_wrap(label.to_owned(), font_id.clone(), ink);
        if galley.size().x <= (rect.width() - 9.0).max(0.0) && rect.height() >= 10.0 {
            painter.text(
                rect.left_center() + Vec2::new(4.5, 0.0),
                Align2::LEFT_CENTER,
                label,
                font_id,
                ink,
            );
        }
    }
}

/// Shared vertical time grid with distinct snap, beat, and bar roles.
pub fn paint_time_grid(painter: &egui::Painter, rect: Rect, beats: f64, ppb: f32, snap: f64) {
    let sub_step = snap.max(0.0625);
    if sub_step * f64::from(ppb) >= 10.0 {
        let count = (beats / sub_step).ceil() as usize;
        for index in 0..=count {
            let beat = index as f64 * sub_step;
            if beat.fract() != 0.0 {
                let x = rect.left() + beat as f32 * ppb;
                painter.line_segment(
                    [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
                    Stroke::new(1.0, theme::GRID_SUB),
                );
            }
        }
    }
    for beat in 0..=beats as usize {
        let x = rect.left() + beat as f32 * ppb;
        let bar = beat % 4 == 0;
        painter.line_segment(
            [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
            Stroke::new(
                1.0,
                if bar {
                    theme::GRID_BAR
                } else {
                    theme::GRID_BEAT
                },
            ),
        );
    }
}

/// Transport glyph drawn with vector shapes (no font glyphs, no emoji).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportIcon {
    Play,
    Pause,
    Stop,
}

fn paint_transport_icon(painter: &egui::Painter, icon: TransportIcon, center: Pos2, fg: Color32) {
    match icon {
        TransportIcon::Play => {
            let points = vec![
                Pos2::new(center.x - 4.5, center.y - 6.0),
                Pos2::new(center.x - 4.5, center.y + 6.0),
                Pos2::new(center.x + 6.0, center.y),
            ];
            painter.add(Shape::convex_polygon(points, fg, Stroke::NONE));
        }
        TransportIcon::Pause => {
            let bar = egui::vec2(3.5, 12.0);
            painter.rect_filled(
                Rect::from_center_size(Pos2::new(center.x - 3.25, center.y), bar),
                1.0,
                fg,
            );
            painter.rect_filled(
                Rect::from_center_size(Pos2::new(center.x + 3.25, center.y), bar),
                1.0,
                fg,
            );
        }
        TransportIcon::Stop => {
            painter.rect_filled(
                Rect::from_center_size(center, egui::vec2(10.0, 10.0)),
                1.0,
                fg,
            );
        }
    }
}

/// Fixed-size transport button (32 px tall) with a painted glyph and an
/// optional text label. Fixed bounds mean Play/Pause never shifts its
/// neighbors. Amber fill is reserved for the engaged (playing) state, so the
/// transport deck is quiet at rest and unmistakable while running.
pub fn transport_button(
    ui: &mut Ui,
    icon: TransportIcon,
    engaged: bool,
    label: Option<&str>,
    width: f32,
    tooltip: &str,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 32.0), Sense::click());
    let painter = ui.painter();
    let hovered = response.hovered();
    let pressed = response.is_pointer_button_down_on();
    let fill = if pressed {
        if engaged {
            theme::ACCENT.gamma_multiply(0.82)
        } else {
            theme::BG_ACTIVE
        }
    } else if hovered {
        if engaged {
            theme::ACCENT_BRIGHT
        } else {
            theme::BG_HOVER
        }
    } else if engaged {
        theme::ACCENT
    } else {
        theme::BG_RAISED
    };
    painter.rect_filled(
        rect.translate(egui::vec2(0.0, 1.0)),
        theme::CORNER,
        Color32::from_black_alpha(55),
    );
    painter.rect_filled(rect, theme::CORNER, fill);
    let border = if engaged {
        Stroke::new(1.5, theme::ACCENT_BRIGHT)
    } else if hovered {
        Stroke::new(1.0, theme::LINE_STRONG)
    } else {
        theme::HAIRLINE
    };
    painter.rect_stroke(rect, theme::CORNER, border, StrokeKind::Inside);

    let fg = if engaged {
        theme::ACCENT_INK
    } else if hovered {
        Color32::WHITE
    } else {
        theme::TEXT
    };
    // At rest the glyph still carries the transport meaning (amber triangle,
    // red record dot) while the label stays neutral text.
    let glyph_fg = if engaged {
        theme::ACCENT_INK
    } else if label.is_some() {
        theme::ACCENT_BRIGHT
    } else if hovered {
        Color32::WHITE
    } else {
        theme::TEXT
    };

    match label {
        Some(text) => {
            let font_id = theme::semibold_font(13.0);
            let galley = painter.layout_no_wrap(text.to_owned(), font_id.clone(), fg);
            let icon_w = 12.0;
            let gap = 7.0;
            let total = icon_w + gap + galley.size().x;
            let start_x = rect.center().x - total / 2.0;
            paint_transport_icon(
                painter,
                icon,
                Pos2::new(start_x + icon_w / 2.0, rect.center().y),
                glyph_fg,
            );
            painter.text(
                Pos2::new(start_x + icon_w + gap, rect.center().y),
                Align2::LEFT_CENTER,
                text,
                font_id,
                fg,
            );
        }
        None => paint_transport_icon(painter, icon, rect.center(), fg),
    }
    response.on_hover_text(tooltip)
}

/// Record arm/transport action with a persistent warning-color identity.
/// Idle shows a red circle; recording shows a stop square and a tinted border.
pub fn record_button(ui: &mut Ui, active: bool, label: &str, tooltip: &str) -> Response {
    let font_id = theme::semibold_font(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font_id.clone(), theme::TEXT);
    let width = if label.is_empty() {
        40.0
    } else {
        (galley.size().x + 42.0).max(88.0)
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 32.0), Sense::click());
    let painter = ui.painter();
    let hovered = response.hovered();
    let fill = if active {
        theme::mix(theme::WARNING, theme::BG_RAISED, 0.18)
    } else if hovered {
        theme::BG_HOVER
    } else {
        theme::BG_RAISED
    };
    painter.rect_filled(rect, theme::CORNER, fill);
    painter.rect_stroke(
        rect,
        theme::CORNER,
        if active {
            Stroke::new(2.0, theme::WARNING)
        } else if hovered {
            Stroke::new(1.0, theme::WARNING)
        } else {
            theme::HAIRLINE
        },
        StrokeKind::Inside,
    );
    let icon_center = if label.is_empty() {
        rect.center()
    } else {
        Pos2::new(rect.left() + 16.0, rect.center().y)
    };
    if active {
        painter.rect_filled(
            Rect::from_center_size(icon_center, egui::vec2(9.0, 9.0)),
            1.0,
            theme::WARNING,
        );
    } else {
        painter.circle_filled(icon_center, 5.0, theme::WARNING);
    }
    if !label.is_empty() {
        painter.text(
            Pos2::new(rect.left() + 29.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            font_id,
            theme::TEXT,
        );
    }
    response.on_hover_text(tooltip)
}

/// Compact state toggle (mute / solo / loop / limiter). When `active` the
/// control takes a translucent tint, border and label in `active_color` so
/// the engaged state carries meaning beyond hue (border + tint + bright text).
pub fn toggle(
    ui: &mut Ui,
    active: bool,
    label: &str,
    active_color: Color32,
    height: f32,
    min_width: f32,
    tooltip: &str,
) -> Response {
    let font_id = theme::semibold_font(11.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font_id.clone(), theme::TEXT);
    let size = egui::vec2((galley.size().x + 16.0).max(min_width), height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter();
    let hovered = response.hovered();

    if active {
        painter.rect_filled(rect, theme::CORNER, theme::BG_RAISED);
        let tint = Color32::from_rgba_unmultiplied_const(
            active_color.r(),
            active_color.g(),
            active_color.b(),
            56,
        );
        painter.rect_filled(rect, theme::CORNER, tint);
        painter.rect_stroke(
            rect,
            theme::CORNER,
            Stroke::new(1.0, active_color),
            StrokeKind::Inside,
        );
        painter.line_segment(
            [
                Pos2::new(rect.left() + 5.0, rect.bottom() - 2.0),
                Pos2::new(rect.right() - 5.0, rect.bottom() - 2.0),
            ],
            Stroke::new(2.0, active_color),
        );
    } else {
        let fill = if hovered {
            theme::BG_HOVER
        } else {
            theme::BG_RAISED
        };
        painter.rect_filled(rect, theme::CORNER, fill);
        let border = if hovered {
            Stroke::new(1.0, theme::LINE_STRONG)
        } else {
            theme::HAIRLINE
        };
        painter.rect_stroke(rect, theme::CORNER, border, StrokeKind::Inside);
    }

    let text_color = if active {
        active_color
    } else if hovered {
        theme::TEXT
    } else {
        theme::MUTED
    };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font_id,
        text_color,
    );
    response.on_hover_text(tooltip)
}

/// Small square button with a painted X glyph (track removal etc.).
pub fn close_button(ui: &mut Ui, tooltip: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), Sense::click());
    let painter = ui.painter();
    let hovered = response.hovered();
    if hovered {
        painter.rect_filled(rect, theme::CORNER, theme::BG_HOVER);
    }
    let fg = if hovered {
        theme::WARNING
    } else {
        theme::LINE_STRONG
    };
    let inset = 5.0;
    let stroke = Stroke::new(1.2, fg);
    painter.line_segment(
        [
            Pos2::new(rect.left() + inset, rect.top() + inset),
            Pos2::new(rect.right() - inset, rect.bottom() - inset),
        ],
        stroke,
    );
    painter.line_segment(
        [
            Pos2::new(rect.right() - inset, rect.top() + inset),
            Pos2::new(rect.left() + inset, rect.bottom() - inset),
        ],
        stroke,
    );
    response.on_hover_text(tooltip)
}

/// Painted chevron button for collapsing/expanding the bottom dock.
/// `up = true` draws an up-pointing chevron (dock hidden, click to show).
pub fn chevron_button(ui: &mut Ui, up: bool, tooltip: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), Sense::click());
    let painter = ui.painter();
    let hovered = response.hovered();
    if hovered {
        painter.rect_filled(rect, theme::CORNER, theme::BG_HOVER);
    }
    let fg = if hovered { theme::TEXT } else { theme::MUTED };
    let c = rect.center();
    let (y0, y1) = if up {
        (c.y + 3.0, c.y - 3.0)
    } else {
        (c.y - 3.0, c.y + 3.0)
    };
    let stroke = Stroke::new(1.5, fg);
    painter.line_segment([Pos2::new(c.x - 5.0, y0), Pos2::new(c.x, y1)], stroke);
    painter.line_segment([Pos2::new(c.x, y1), Pos2::new(c.x + 5.0, y0)], stroke);
    response.on_hover_text(tooltip)
}

/// Editor navigation strip rendered as a quiet segmented control. The active
/// tab uses the same deep selection surface as editors, with a sky-blue edge
/// instead of a saturated pill, so navigation does not overpower the workspace.
pub fn tab_strip(ui: &mut Ui, tabs: &[&str], current: usize) -> Option<usize> {
    let mut clicked = None;
    // horizontal_top pins the tabs to the top of the strip rather than
    // letting a centered horizontal row float inside tall parents.
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let tab_h = (ui.available_height() - 10.0).clamp(28.0, 32.0);
        for (index, label) in tabs.iter().enumerate() {
            ui.push_id(index, |ui| {
                let active = index == current;
                let font_id = if active {
                    theme::semibold_font(12.5)
                } else {
                    FontId::proportional(12.5)
                };
                let galley =
                    ui.painter()
                        .layout_no_wrap((*label).to_owned(), font_id.clone(), theme::TEXT);
                let size = egui::vec2(galley.size().x + 26.0, tab_h);
                let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                let painter = ui.painter();
                let hovered = response.hovered();

                if active {
                    painter.rect_filled(rect, theme::CORNER, theme::SELECT_FILL);
                    painter.rect_stroke(
                        rect,
                        theme::CORNER,
                        Stroke::new(1.0, theme::SELECT),
                        StrokeKind::Inside,
                    );
                } else if hovered {
                    painter.rect_filled(rect, theme::CORNER, theme::BG_HOVER);
                }

                let text_color = if active || hovered {
                    theme::TEXT
                } else {
                    theme::MUTED
                };
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    *label,
                    font_id,
                    text_color,
                );
                if active {
                    painter.rect_filled(
                        Rect::from_min_size(
                            Pos2::new(rect.left() + 8.0, rect.bottom() - 2.0),
                            egui::vec2((rect.width() - 16.0).max(1.0), 2.0),
                        ),
                        1.0,
                        theme::SELECT,
                    );
                }
                if response.clicked() {
                    clicked = Some(index);
                }
            });
        }
    });
    clicked
}

/// Consistent small toolbar button (28 px tall).
pub fn tool_button(ui: &mut Ui, label: &str, tooltip: &str) -> Response {
    action_button(ui, label, tooltip, false, true)
}

/// Compact square-ish button for octave steppers and similar dense controls.
pub fn small_button(ui: &mut Ui, label: &str, tooltip: &str) -> Response {
    action_button_metrics(
        ui,
        label,
        tooltip,
        false,
        true,
        ActionButtonMetrics {
            height: 24.0,
            horizontal_padding: 14.0,
            min_width: 24.0,
        },
    )
}

fn custom_slider_visuals(ui: &mut Ui) {
    // Sliders are controls, not text rows: a 20 px hit height keeps dense
    // mixer strips compact without collapsing the pointer target.
    ui.spacing_mut().interact_size.y = 20.0;
    ui.style_mut()
        .text_styles
        .insert(egui::TextStyle::Body, FontId::proportional(10.0));
    let visuals = ui.visuals_mut();
    visuals.handle_shape = egui::style::HandleShape::Rect { aspect_ratio: 0.30 };
    visuals.selection.bg_fill = theme::mix(theme::SELECT, theme::BG_PANEL, 0.60);
    visuals.widgets.inactive.bg_fill = theme::BG_INSET;
    visuals.widgets.inactive.weak_bg_fill = theme::BG_INSET;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.2, theme::SELECT);
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(3);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.8, theme::SELECT);
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(3);
    visuals.widgets.active.fg_stroke = Stroke::new(2.0, theme::SELECT);
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(3);
}

/// Cadence's custom-painted slider skin over egui's accessible interaction
/// model: inset rail, sky-blue fill, and a narrow rectangular handle. The ID salt
/// keeps persistent slider state independent across repeated editors.
pub fn slider<T: egui::emath::Numeric>(
    ui: &mut Ui,
    id_salt: impl egui::AsIdSalt,
    value: &mut T,
    range: RangeInclusive<T>,
    width: f32,
) -> Response {
    slider_opts(ui, id_salt, value, range, width, false, true)
}

pub fn slider_opts<T: egui::emath::Numeric>(
    ui: &mut Ui,
    id_salt: impl egui::AsIdSalt,
    value: &mut T,
    range: RangeInclusive<T>,
    width: f32,
    logarithmic: bool,
    trailing_fill: bool,
) -> Response {
    ui.push_id(id_salt, |ui| {
        ui.spacing_mut().slider_width = width;
        custom_slider_visuals(ui);
        ui.add(
            egui::Slider::new(&mut *value, range)
                .logarithmic(logarithmic)
                .show_value(false)
                .trailing_fill(trailing_fill),
        )
    })
    .inner
}

/// Parameter editors use a quieter resting rail than transport/mixer faders:
/// sky blue is reserved for hover, focus, and active editing rather than every
/// parameter competing for attention at once.
fn param_slider_opts<T: egui::emath::Numeric>(
    ui: &mut Ui,
    id_salt: impl egui::AsIdSalt,
    value: &mut T,
    range: RangeInclusive<T>,
    width: f32,
    logarithmic: bool,
) -> Response {
    ui.push_id(id_salt, |ui| {
        ui.spacing_mut().slider_width = width;
        custom_slider_visuals(ui);
        let visuals = ui.visuals_mut();
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.2, theme::MUTED);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.8, theme::SELECT);
        visuals.widgets.active.fg_stroke = Stroke::new(2.0, theme::SELECT);
        visuals.selection.bg_fill = theme::mix(theme::MUTED, theme::BG_PANEL, 0.88);
        ui.add(
            egui::Slider::new(&mut *value, range)
                .logarithmic(logarithmic)
                .show_value(false)
                .trailing_fill(true),
        )
    })
    .inner
}

/// Aligned parameter row: fixed muted label column, flexible slider, fixed
/// monospace value column with units. Double-clicking the value resets to
/// `default`. Returns a [`RowResponse`] for gesture-level undo.
pub fn param_row<T: egui::emath::Numeric>(
    ui: &mut Ui,
    label: &str,
    value: &mut T,
    range: RangeInclusive<T>,
    logarithmic: bool,
    default: T,
    format: impl Fn(f64) -> String,
) -> RowResponse {
    let row_height = ui.spacing().interact_size.y.max(24.0);
    let mut result = RowResponse::default();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.allocate_ui_with_layout(
            egui::vec2(118.0, row_height),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.label(RichText::new(label).size(13.0).color(theme::MUTED));
            },
        );
        let value_width = 76.0;
        let slider_width = (ui.available_width() - value_width - 8.0).max(48.0);
        ui.allocate_ui_with_layout(
            egui::vec2(slider_width, row_height),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().slider_width = slider_width;
                let response = param_slider_opts(
                    ui,
                    ("param_slider", label),
                    &mut *value,
                    range,
                    slider_width,
                    logarithmic,
                );
                result.changed |= response.changed();
                result.drag_started |= response.drag_started();
                result.drag_stopped |= response.drag_stopped();
            },
        );
        ui.allocate_ui_with_layout(
            egui::vec2(value_width, row_height),
            Layout::right_to_left(Align::Center),
            |ui| {
                let response = ui
                    .add(
                        Label::new(theme::readout_text(
                            format(value.to_f64()),
                            12.5,
                            theme::TEXT,
                        ))
                        .sense(Sense::click()),
                    )
                    .on_hover_text("Double-click to reset");
                if response.double_clicked() {
                    *value = default;
                    result.reset = true;
                    result.changed = true;
                }
            },
        );
    });
    result
}

/// Aligned label + combo box row matching [`param_row`] geometry.
/// Menu interactions are reported by the caller's menu closure.
pub fn combo_row(
    ui: &mut Ui,
    label: &str,
    id_salt: &str,
    selected_text: &str,
    menu: impl FnOnce(&mut Ui),
) {
    let row_height = ui.spacing().interact_size.y.max(24.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.allocate_ui_with_layout(
            egui::vec2(118.0, row_height),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.label(RichText::new(label).size(13.0).color(theme::MUTED));
            },
        );
        let width = (ui.available_width() - 8.0).max(120.0);
        egui::ComboBox::from_id_salt(id_salt)
            .selected_text(RichText::new(selected_text).size(13.0))
            .width(width)
            .show_ui(ui, menu);
    });
}

/// Map a linear gain onto a fader with an exact-zero zone and a −60 dB taper.
pub fn gain_to_fader_position(gain: f32, max_gain: f32) -> f32 {
    if gain <= 0.0 {
        return 0.0;
    }
    let max_gain = max_gain.max(0.001);
    let max_db = 20.0 * max_gain.log10();
    let db = 20.0 * gain.max(0.001).log10();
    let travel = ((db + 60.0) / (max_db + 60.0)).clamp(0.0, 1.0);
    0.05 + travel * 0.95
}

/// Inverse of [`gain_to_fader_position`], preserving an exact zero endpoint.
pub fn fader_position_to_gain(position: f32, max_gain: f32) -> f32 {
    if position <= 0.05 {
        return 0.0;
    }
    let max_gain = max_gain.max(0.001);
    let max_db = 20.0 * max_gain.log10();
    let travel = ((position - 0.05) / 0.95).clamp(0.0, 1.0);
    10.0_f32.powf((-60.0 + travel * (max_db + 60.0)) / 20.0)
}

/// Labeled vertical dB-taper fader. The project value remains linear gain;
/// only the control geometry changes. Returns gesture-level undo signals.
pub fn fader(
    ui: &mut Ui,
    value: &mut f32,
    range: RangeInclusive<f32>,
    height: f32,
    format: impl Fn(f64) -> String,
) -> RowResponse {
    let mut result = RowResponse::default();
    let max_gain = (*range.end()).max(0.001);
    ui.allocate_ui_with_layout(
        egui::vec2(54.0, height + 18.0),
        Layout::top_down(Align::Center),
        |ui| {
            ui.spacing_mut().slider_width = height;
            custom_slider_visuals(ui);
            let mut position = gain_to_fader_position(*value, max_gain);
            let response = ui.add(
                egui::Slider::new(&mut position, 0.0..=1.0)
                    .vertical()
                    .show_value(false)
                    .trailing_fill(true),
            );
            if response.changed() {
                *value = fader_position_to_gain(position, max_gain);
            }
            result.changed |= response.changed();
            result.drag_started |= response.drag_started();
            result.drag_stopped |= response.drag_stopped();
            ui.label(theme::readout_text(
                format(f64::from(*value)),
                11.5,
                theme::MUTED,
            ));
        },
    );
    result
}

/// dB ticks sharing the fader's exact geometry. Fewer labels are used in
/// short docks so values never collide.
pub fn paint_db_ticks(ui: &mut Ui, fader_h: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(44.0, fader_h + 18.0), Sense::hover());
    let painter = ui.painter();
    let slider = Rect::from_min_max(
        rect.left_top(),
        Pos2::new(rect.right(), rect.top() + fader_h),
    );
    let labels: &[f32] = if fader_h < 100.0 {
        &[0.0, -12.0, -48.0]
    } else {
        &[0.0, -6.0, -12.0, -24.0, -48.0]
    };
    for &db in labels {
        let gain = 10.0_f32.powf(db / 20.0);
        let fraction = gain_to_fader_position(gain, 1.5);
        let y = slider.bottom() - fraction * slider.height();
        painter.line_segment(
            [
                Pos2::new(slider.left(), y),
                Pos2::new(slider.left() + 4.0, y),
            ],
            Stroke::new(1.0, theme::FAINT),
        );
        painter.text(
            Pos2::new(slider.left() + 7.0, y),
            Align2::LEFT_CENTER,
            format!("{db:+.0}"),
            FontId::monospace(10.5),
            theme::FAINT,
        );
    }
}

/// Mixer-strip control: micro label left, monospace value right, slider
/// beneath. Returns a [`RowResponse`] for gesture-level undo.
pub fn strip_control<T: egui::emath::Numeric>(
    ui: &mut Ui,
    label: &str,
    value: &mut T,
    range: RangeInclusive<T>,
    width: f32,
    value_text: &str,
) -> RowResponse {
    let mut result = RowResponse::default();
    ui.allocate_ui_with_layout(
        egui::vec2(width, 38.0),
        Layout::top_down(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.spacing_mut().interact_size.y = 12.0;
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(label)
                        .size(10.5)
                        .color(theme::MUTED)
                        .strong()
                        .variation("wght", 600.0),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(theme::readout_text(value_text, 11.0, theme::MUTED));
                });
            });
            ui.spacing_mut().slider_width = width;
            let response = slider_opts(
                ui,
                ("strip_slider", label),
                &mut *value,
                range,
                width,
                false,
                true,
            );
            result.changed |= response.changed();
            result.drag_started |= response.drag_started();
            result.drag_stopped |= response.drag_stopped();
        },
    );
    result
}

/// Bipolar pan control with a center-origin fill and a visible center detent.
pub fn pan_control(ui: &mut Ui, value: &mut f32, width: f32) -> RowResponse {
    let mut result = RowResponse::default();
    ui.allocate_ui_with_layout(
        egui::vec2(width, 38.0),
        Layout::top_down(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.spacing_mut().interact_size.y = 12.0;
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("PAN")
                        .size(10.5)
                        .color(theme::MUTED)
                        .strong()
                        .variation("wght", 600.0),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(theme::readout_text(
                        theme::format_pan(*value),
                        11.0,
                        theme::MUTED,
                    ));
                });
            });
            ui.spacing_mut().slider_width = width;
            let response = slider_opts(
                ui,
                "pan_slider",
                &mut *value,
                -1.0..=1.0,
                width,
                false,
                false,
            );
            result.changed |= response.changed();
            result.drag_started |= response.drag_started();
            result.drag_stopped |= response.drag_stopped();

            let rect = response.rect;
            let y = rect.center().y;
            let left = rect.left() + 8.0;
            let right = rect.right() - 8.0;
            let center_x = (left + right) * 0.5;
            let t = ((*value + 1.0) * 0.5).clamp(0.0, 1.0);
            let handle_x = left + (right - left) * t;
            let tint = Color32::from_rgba_unmultiplied_const(
                theme::SELECT.r(),
                theme::SELECT.g(),
                theme::SELECT.b(),
                80,
            );
            ui.painter().line_segment(
                [Pos2::new(center_x, y), Pos2::new(handle_x, y)],
                Stroke::new(3.0, tint),
            );
            ui.painter().line_segment(
                [Pos2::new(center_x, y - 5.0), Pos2::new(center_x, y + 5.0)],
                Stroke::new(1.0, theme::TEXT),
            );
            response.on_hover_text("Pan — center detent marks C");
        },
    );
    result
}

/// Map linear gain to a −60…0 dBFS meter fraction.
pub fn meter_fraction(gain: f32) -> f32 {
    if gain <= 0.0 {
        return 0.0;
    }
    let db = 20.0 * gain.log10();
    ((db + 60.0) / 60.0).clamp(0.0, 1.0)
}

/// Paint one segmented dBFS meter into an existing rectangle. Green sits
/// below −6 dB, amber covers −6…−3 dB, and red marks hotter signals.
fn paint_meter(painter: &egui::Painter, rect: Rect, level: f32, peak: f32) {
    painter.rect_filled(rect, theme::CORNER, theme::BG_INSET);
    painter.rect_stroke(rect, theme::CORNER, theme::HAIRLINE, StrokeKind::Inside);

    let vertical = rect.height() > rect.width();
    let long_axis = if vertical {
        rect.height()
    } else {
        rect.width()
    };
    let segments: usize = (long_axis / 5.0).clamp(8.0, 32.0) as usize;
    let gap = 1.0;
    let inner = rect.shrink(2.0);
    let lit = (meter_fraction(level) * segments as f32).round() as usize;

    for index in 0..segments {
        // Segment 0 is the lowest level: left for horizontal, bottom for vertical.
        let fraction = index as f32 / segments.saturating_sub(1).max(1) as f32;
        let segment_db = -60.0 + fraction * 60.0;
        let seg_rect = if vertical {
            let seg_h = (inner.height() - gap * (segments - 1) as f32) / segments as f32;
            let y = inner.bottom() - (index + 1) as f32 * seg_h - index as f32 * gap;
            Rect::from_min_max(
                Pos2::new(inner.left(), y),
                Pos2::new(inner.right(), y + seg_h),
            )
        } else {
            let seg_w = (inner.width() - gap * (segments - 1) as f32) / segments as f32;
            let x = inner.left() + index as f32 * (seg_w + gap);
            Rect::from_min_max(
                Pos2::new(x, inner.top()),
                Pos2::new(x + seg_w, inner.bottom()),
            )
        };
        let color = if index < lit {
            if segment_db > -3.0 {
                theme::WARNING
            } else if segment_db > -6.0 {
                theme::ACCENT
            } else {
                theme::OK
            }
        } else {
            theme::mix(theme::BG_INSET, theme::LINE, 0.55)
        };
        painter.rect_filled(seg_rect, 1.0, color);
    }

    let peak = meter_fraction(peak);
    if peak > 0.0 {
        if vertical {
            let y = inner.bottom() - peak * inner.height();
            painter.line_segment(
                [Pos2::new(inner.left(), y), Pos2::new(inner.right(), y)],
                Stroke::new(3.0, theme::BG_INSET),
            );
            painter.line_segment(
                [Pos2::new(inner.left(), y), Pos2::new(inner.right(), y)],
                Stroke::new(2.0, theme::TEXT),
            );
        } else {
            let x = inner.left() + peak * inner.width();
            painter.line_segment(
                [Pos2::new(x, inner.top()), Pos2::new(x, inner.bottom())],
                Stroke::new(3.0, theme::BG_INSET),
            );
            painter.line_segment(
                [Pos2::new(x, inner.top()), Pos2::new(x, inner.bottom())],
                Stroke::new(2.0, theme::TEXT),
            );
        }
    }
}

/// Segmented dBFS meter with peak indication.
pub fn meter(ui: &mut Ui, level: f32, peak: f32, size: Vec2) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    paint_meter(ui.painter(), rect, level, peak);
    response
}

/// Compact left/right stereo meter pair. The clip LED contains an exclamation
/// mark as well as color, so clipping is not communicated by hue alone.
pub fn stereo_meter(
    ui: &mut Ui,
    left_level: f32,
    left_peak: f32,
    right_level: f32,
    right_peak: f32,
    size: Vec2,
    clipped: bool,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter();
    painter.rect_filled(rect, theme::CORNER, theme::BG_INSET);
    painter.rect_stroke(rect, theme::CORNER, theme::HAIRLINE, StrokeKind::Inside);

    let inner = rect.shrink(2.0);
    let gap = 2.0;
    let channel_w = ((inner.width() - gap) * 0.5).max(1.0);
    let left_rect = Rect::from_min_max(
        inner.left_top(),
        Pos2::new(inner.left() + channel_w, inner.bottom()),
    );
    let right_rect = Rect::from_min_max(
        Pos2::new(inner.left() + channel_w + gap, inner.top()),
        Pos2::new(inner.right(), inner.bottom()),
    );
    paint_meter(painter, left_rect, left_level, left_peak);
    paint_meter(painter, right_rect, right_level, right_peak);

    if clipped {
        painter.rect_stroke(
            rect,
            theme::CORNER,
            Stroke::new(1.5, theme::WARNING),
            StrokeKind::Inside,
        );
        let led_radius = (rect.height() * 0.18).clamp(2.5, 5.0);
        let led = Pos2::new(rect.center().x, rect.top() + led_radius + 2.0);
        painter.circle_filled(led, led_radius, theme::WARNING);
        painter.text(
            led,
            Align2::CENTER_CENTER,
            "!",
            FontId::monospace((led_radius * 1.8).clamp(7.0, 9.0)),
            theme::BG_INSET,
        );
    }
    response
}

/// Horizontal splitter above the bottom dock. Dragging up grows the dock,
/// dragging down shrinks it. `dock_height` is clamped to `min..=max`.
pub fn dock_splitter(ui: &mut Ui, dock_height: &mut f32, min: f32, max: f32) {
    let width = ui.available_width().max(1.0);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 5.0), Sense::click_and_drag());
    let painter = ui.painter();
    let active = response.hovered() || response.dragged();
    let y = rect.center().y;
    painter.line_segment(
        [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
        if active {
            Stroke::new(2.0, theme::SELECT)
        } else {
            theme::HAIRLINE
        },
    );
    if active {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
    }
    if response.dragged() {
        let delta = ui.input(|input| input.pointer.delta().y);
        *dock_height = (*dock_height - delta).clamp(min, max);
    }
    response.on_hover_text("Drag to resize the editor dock");
}

/// Vertical splitter beside the track-header column. Dragging right widens
/// the column. `width` is clamped to `min..=max`.
pub fn vsplitter(ui: &mut Ui, width: &mut f32, min: f32, max: f32) {
    let height = ui.available_height().max(1.0);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(5.0, height), Sense::click_and_drag());
    let painter = ui.painter();
    let active = response.hovered() || response.dragged();
    let x = rect.center().x;
    painter.line_segment(
        [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
        if active {
            Stroke::new(2.0, theme::SELECT)
        } else {
            theme::HAIRLINE
        },
    );
    if active {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
    }
    if response.dragged() {
        let delta = ui.input(|input| input.pointer.delta().x);
        *width = (*width + delta).clamp(min, max);
    }
    response.on_hover_text("Drag to resize the track-header column");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fader_taper_preserves_zero_and_roundtrips_audible_gains() {
        assert_eq!(gain_to_fader_position(0.0, 1.5), 0.0);
        assert_eq!(fader_position_to_gain(0.0, 1.5), 0.0);
        assert_eq!(fader_position_to_gain(0.05, 1.5), 0.0);
        assert!((gain_to_fader_position(1.5, 1.5) - 1.0).abs() < 0.000_001);
        assert!((fader_position_to_gain(1.0, 1.5) - 1.5).abs() < 0.000_01);
        for gain in [0.01, 0.1, 0.72, 1.0, 1.5] {
            let position = gain_to_fader_position(gain, 1.5);
            let roundtrip = fader_position_to_gain(position, 1.5);
            assert!((roundtrip - gain).abs() < 0.000_1, "gain {gain}");
        }
    }

    #[test]
    fn meter_uses_a_readable_db_scale() {
        assert_eq!(meter_fraction(0.0), 0.0);
        assert!((meter_fraction(1.0) - 1.0).abs() < 0.000_001);
        assert!(meter_fraction(0.08) > 0.6, "−22 dBFS should be visible");
        assert_eq!(meter_fraction(2.0), 1.0);
    }
}
