//! Cadence Studio visual theme.
//!
//! A deep navy-graphite studio palette with a clear elevation hierarchy,
//! warm amber reserved for primary and transport meaning, and a cool sky
//! blue for selection and navigation. Spacing follows a 4/8 px grid; inset
//! editors, raised controls, and quiet metadata stay visually distinct
//! without making the workspace feel like a dashboard.
//!
//! Contrast targets (WCAG): normal text >= 4.5:1, essential graphics
//! (bar lines, playhead, loop bounds, selection) >= 3:1 on every surface.

use eframe::egui::{self, Color32, CornerRadius, FontId, Margin, Stroke, TextStyle};

// ---------------------------------------------------------------------------
// Elevation scale (deep navy graphite). Larger surfaces are lighter; inset wells
// (readouts, text fields, grids) are darker than their surroundings.
// ---------------------------------------------------------------------------

/// Deepest surface: editor grids, canvas backgrounds.
pub const BG_APP: Color32 = Color32::from_rgb(10, 13, 20);
/// Docked panels: transport deck, track panel, status bar.
pub const BG_PANEL: Color32 = Color32::from_rgb(17, 22, 31);
/// Raised surfaces: cards, section headers, tab strip, mixer strips.
pub const BG_RAISED: Color32 = Color32::from_rgb(30, 38, 51);
/// Hovered controls.
pub const BG_HOVER: Color32 = Color32::from_rgb(42, 52, 68);
/// Pressed / toggled controls.
pub const BG_ACTIVE: Color32 = Color32::from_rgb(50, 62, 82);
/// Inset wells: numeric readouts, text inputs, meter wells.
pub const BG_INSET: Color32 = Color32::from_rgb(7, 10, 16);
/// Continuous control deck: the transport hardware surface. Sits between the
/// raised cards and the panel canvas so segmented controls read as one unit.
pub const BG_DECK: Color32 = Color32::from_rgb(25, 32, 44);

// ---------------------------------------------------------------------------
// Separators (1 px hairlines)
// ---------------------------------------------------------------------------

pub const LINE: Color32 = Color32::from_rgb(50, 61, 78);
pub const LINE_STRONG: Color32 = Color32::from_rgb(84, 99, 124);

// ---------------------------------------------------------------------------
// Text. FAINT is raised to >= 4.5:1 on every surface (was ~3.0-3.7:1).
// ---------------------------------------------------------------------------

pub const TEXT: Color32 = Color32::from_rgb(238, 241, 247);
pub const MUTED: Color32 = Color32::from_rgb(172, 181, 197);
pub const FAINT: Color32 = Color32::from_rgb(150, 161, 179);

// ---------------------------------------------------------------------------
// Accent — amber, used for meaning: playhead, transport-active states,
// engaged toggles, primary readouts. Never for decoration.
// ---------------------------------------------------------------------------

pub const ACCENT: Color32 = Color32::from_rgb(240, 174, 74);
pub const ACCENT_BRIGHT: Color32 = Color32::from_rgb(255, 203, 112);
/// Translucent amber fill for engaged toggle backgrounds.
pub const ACCENT_FILL: Color32 = Color32::from_rgba_unmultiplied_const(240, 174, 74, 52);
/// Dark ink for text placed on a filled amber primary control.
pub const ACCENT_INK: Color32 = Color32::from_rgb(35, 25, 12);

// ---------------------------------------------------------------------------
// Selection — cool sky blue for focus, navigation, and active tabs, clearly
// distinct from the warm transport amber.
// ---------------------------------------------------------------------------

/// Sky-blue focus/navigation color: selection outlines, active tab pills,
/// slider handles, splitters, hyperlinks.
pub const SELECT: Color32 = Color32::from_rgb(125, 190, 255);
/// Deep blue selection fill (text fields, highlighted rows).
pub const SELECT_FILL: Color32 = Color32::from_rgb(30, 58, 92);
/// Translucent sky-blue wash for marquees and row highlights.
pub const SELECT_FILL_SOFT: Color32 = Color32::from_rgba_unmultiplied_const(125, 190, 255, 26);

// ---------------------------------------------------------------------------
// Semantic state colors
// ---------------------------------------------------------------------------

/// Engaged mute uses a soft desaturated gold, kept clearly distinct from the
/// saturated transport amber so amber keeps its primary/transport meaning.
pub const MUTE: Color32 = Color32::from_rgb(206, 172, 104);
/// Engaged solo uses violet so it remains distinct from the sky-blue focus ring.
pub const SOLO: Color32 = Color32::from_rgb(178, 142, 255);
pub const WARNING: Color32 = Color32::from_rgb(244, 116, 108);
pub const OK: Color32 = Color32::from_rgb(83, 205, 158);

/// Playhead / loop boundary: bright amber, the most salient line on screen.
pub const PLAYHEAD: Color32 = ACCENT_BRIGHT;

// ---------------------------------------------------------------------------
// Grid graphics. Bar lines are essential (>= 3:1); beat and subdivision
// lines are lower emphasis and always paired with bar lines / snap labels.
// ---------------------------------------------------------------------------

pub const GRID_BAR: Color32 = Color32::from_rgb(112, 135, 170);
pub const GRID_BEAT: Color32 = Color32::from_rgb(72, 90, 116);
pub const GRID_SUB: Color32 = Color32::from_rgb(48, 62, 82);
/// Alternating piano-roll rows and other quiet canvas bands.
pub const GRID_ROW: Color32 = Color32::from_rgb(20, 26, 36);
/// Loop region fill; always accompanied by 2 px ACCENT boundary lines.
pub const LOOP_FILL: Color32 = Color32::from_rgba_unmultiplied_const(240, 174, 74, 10);

// ---------------------------------------------------------------------------
// Shared metrics (4/8 px grid)
// ---------------------------------------------------------------------------

pub const CORNER: CornerRadius = CornerRadius::same(6);
pub const CORNER_LG: CornerRadius = CornerRadius::same(10);
pub const HAIRLINE: Stroke = Stroke {
    width: 1.0,
    color: LINE,
};

/// Standard raised card: filled, hairline border, tight corners.
pub fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(BG_RAISED)
        .stroke(HAIRLINE)
        .corner_radius(CORNER_LG)
        .inner_margin(Margin::same(10))
}

/// Shared modal/dialog surface. Keeping this in the theme prevents library,
/// creator, export, help, and confirmation windows from drifting into stock
/// egui chrome as features are added.
pub fn window_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(BG_PANEL)
        .stroke(Stroke::new(1.0, LINE_STRONG))
        .corner_radius(CORNER_LG)
        .inner_margin(Margin::same(12))
}

pub const SEMIBOLD_FAMILY: &str = "cadence-semibold";

/// Real 600-weight Inter for custom-painted labels and single-line editors.
pub fn semibold_font(size: f32) -> FontId {
    FontId::new(
        size,
        egui::text::FontFamily::Name(std::sync::Arc::from(SEMIBOLD_FAMILY)),
    )
}

pub fn apply(context: &egui::Context) {
    // Bundled variable fonts give Cadence a distinct technical voice and real
    // semibold weights; the default egui fonts remain only as glyph fallbacks.
    let mut fonts = egui::text::FontDefinitions::default();
    fonts.font_data.insert(
        "CadenceInter".to_owned(),
        std::sync::Arc::new(egui::text::FontData::from_static(include_bytes!(
            "../assets/fonts/InterVariable.ttf"
        ))),
    );
    fonts.font_data.insert(
        "CadenceMono".to_owned(),
        std::sync::Arc::new(egui::text::FontData::from_static(include_bytes!(
            "../assets/fonts/JetBrainsMonoVariable.ttf"
        ))),
    );
    let mut semibold_tweak = egui::FontTweak::default();
    semibold_tweak.coords.push("wght", 600.0);
    fonts.font_data.insert(
        "CadenceInterSemibold".to_owned(),
        std::sync::Arc::new(
            egui::text::FontData::from_static(include_bytes!("../assets/fonts/InterVariable.ttf"))
                .tweak(semibold_tweak),
        ),
    );
    fonts
        .families
        .get_mut(&egui::text::FontFamily::Proportional)
        .unwrap()
        .insert(0, "CadenceInter".to_owned());
    fonts
        .families
        .get_mut(&egui::text::FontFamily::Monospace)
        .unwrap()
        .insert(0, "CadenceMono".to_owned());
    fonts.families.insert(
        egui::text::FontFamily::Name(std::sync::Arc::from(SEMIBOLD_FAMILY)),
        vec!["CadenceInterSemibold".to_owned()],
    );
    context.set_fonts(fonts);

    // Cadence is a dark-room tool by design; force dark so the token set
    // below is always the one in effect (no half-configured light theme).
    context.set_theme(egui::Theme::Dark);

    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG_PANEL;
    visuals.window_fill = BG_PANEL;
    visuals.window_stroke = Stroke::new(1.0, LINE_STRONG);
    visuals.window_corner_radius = CORNER_LG;
    visuals.window_shadow = egui::epaint::Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(110),
    };
    visuals.menu_corner_radius = CORNER;
    visuals.extreme_bg_color = BG_INSET;
    visuals.faint_bg_color = BG_PANEL;
    visuals.code_bg_color = BG_INSET;
    visuals.text_edit_bg_color = Some(BG_INSET);
    visuals.selection.bg_fill = SELECT_FILL;
    visuals.selection.stroke = Stroke::new(2.0, SELECT);
    visuals.hyperlink_color = SELECT;
    visuals.warn_fg_color = WARNING;
    visuals.error_fg_color = WARNING;
    visuals.weak_text_color = Some(MUTED);
    // No global override: widget states drive text color so hierarchy survives.
    visuals.override_text_color = None;

    let noninteractive = &mut visuals.widgets.noninteractive;
    noninteractive.bg_fill = BG_PANEL;
    noninteractive.weak_bg_fill = BG_PANEL;
    noninteractive.bg_stroke = Stroke::NONE;
    noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    noninteractive.corner_radius = CORNER;

    // Stock controls (buttons, drag values, combo boxes) read as raised chips
    // on the panel canvas rather than flat default-egui fill; inset wells
    // (text edits, custom readouts) stay darker via their own tokens.
    let inactive = &mut visuals.widgets.inactive;
    inactive.bg_fill = BG_RAISED;
    inactive.weak_bg_fill = BG_RAISED;
    inactive.bg_stroke = HAIRLINE;
    inactive.fg_stroke = Stroke::new(1.0, MUTED);
    inactive.corner_radius = CORNER;

    let hovered = &mut visuals.widgets.hovered;
    hovered.bg_fill = BG_HOVER;
    hovered.weak_bg_fill = BG_HOVER;
    hovered.bg_stroke = Stroke::new(1.0, LINE_STRONG);
    hovered.fg_stroke = Stroke::new(1.0, TEXT);
    hovered.corner_radius = CORNER;

    let active = &mut visuals.widgets.active;
    active.bg_fill = BG_ACTIVE;
    active.weak_bg_fill = BG_ACTIVE;
    active.bg_stroke = Stroke::new(2.0, SELECT);
    active.fg_stroke = Stroke::new(1.0, TEXT);
    active.corner_radius = CORNER;

    let open = &mut visuals.widgets.open;
    open.bg_fill = BG_HOVER;
    open.weak_bg_fill = BG_HOVER;
    open.bg_stroke = Stroke::new(1.0, LINE_STRONG);
    open.fg_stroke = Stroke::new(1.0, TEXT);
    open.corner_radius = CORNER;

    visuals.button_frame = true;
    visuals.collapsing_header_frame = false;
    visuals.indent_has_left_vline = false;
    visuals.striped = false;
    visuals.slider_trailing_fill = true;
    visuals.handle_shape = egui::style::HandleShape::Rect { aspect_ratio: 0.45 };
    visuals.interact_cursor = None;
    visuals.disabled_alpha = 0.45;

    context.set_visuals_of(egui::Theme::Dark, visuals.clone());
    // Safety net: if anything ever requests Light, it gets the same tokens
    // rather than a broken half-themed mix.
    context.set_visuals_of(egui::Theme::Light, visuals);

    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        context.style_mut_of(theme, |style| {
            style.spacing.item_spacing = egui::vec2(8.0, 6.0);
            style.spacing.button_padding = egui::vec2(12.0, 6.0);
            style.spacing.window_margin = Margin::same(10);
            style.spacing.menu_margin = Margin::same(7);
            style.spacing.interact_size = egui::vec2(40.0, 28.0);
            style.spacing.slider_width = 140.0;
            style.spacing.slider_rail_height = 4.0;
            style.spacing.combo_width = 130.0;
            style.spacing.text_edit_width = 170.0;
            style.spacing.icon_width = 14.0;
            style.spacing.icon_width_inner = 9.0;
            style.spacing.icon_spacing = 6.0;
            style.spacing.indent = 14.0;
            style.spacing.scroll.bar_width = 9.0;
            style.spacing.scroll.floating_width = 6.0;
            style.spacing.scroll.bar_inner_margin = 2.0;
            style.spacing.scroll.bar_outer_margin = 2.0;
            // Keep a quiet handle visible at rest so compact editors make
            // their overflow discoverable. Bars still float (zero allocated
            // width), preserving the shared Arrange/Piano Roll geometry.
            style.spacing.scroll.foreground_color = true;
            style.spacing.scroll.dormant_background_opacity = 0.30;
            style.spacing.scroll.dormant_handle_opacity = 0.55;
            style.spacing.scroll.active_background_opacity = 0.55;
            style.spacing.scroll.active_handle_opacity = 0.85;
            style.spacing.scroll.interact_background_opacity = 0.75;
            style.spacing.scroll.interact_handle_opacity = 1.0;

            style
                .text_styles
                .insert(TextStyle::Heading, FontId::proportional(19.0));
            style
                .text_styles
                .insert(TextStyle::Body, FontId::proportional(14.5));
            style
                .text_styles
                .insert(TextStyle::Button, FontId::proportional(13.5));
            style
                .text_styles
                .insert(TextStyle::Monospace, FontId::monospace(13.0));
            style
                .text_styles
                .insert(TextStyle::Small, FontId::proportional(12.5));
            // Numeric drag values read as tabular instrument readouts.
            style.drag_value_text_style = TextStyle::Monospace;
        });
    }
}

/// Track identity color, unpacked from the project's 0x00RRGGBB value.
pub fn track_color(packed: u32) -> Color32 {
    Color32::from_rgb(
        ((packed >> 16) & 0xFF) as u8,
        ((packed >> 8) & 0xFF) as u8,
        (packed & 0xFF) as u8,
    )
}

/// Linear RGB mix used for painted surfaces; `a_weight` is the contribution
/// from `a`. Project colors themselves are never modified.
pub fn mix(a: Color32, b: Color32, a_weight: f32) -> Color32 {
    let t = a_weight.clamp(0.0, 1.0);
    let channel = |a: u8, b: u8| (f32::from(a) * t + f32::from(b) * (1.0 - t)).round() as u8;
    Color32::from_rgb(
        channel(a.r(), b.r()),
        channel(a.g(), b.g()),
        channel(a.b(), b.b()),
    )
}

/// Mix a small amount of `accent` into `background` (0 = background,
/// 1 = accent). This argument order is intended for surface tinting.
pub fn tint(background: Color32, accent: Color32, amount: f32) -> Color32 {
    mix(accent, background, amount)
}

/// Section label above groups of controls and for inline labels in dense
/// toolbars. Sentence case with only a trace of letter spacing: quieter
/// than the old uppercase micro-label, but still distinct from body text.
pub fn section_text(text: &str) -> egui::RichText {
    egui::RichText::new(text)
        .size(11.5)
        .extra_letter_spacing(0.2)
        .color(MUTED)
        .strong()
        .variation("wght", 600.0)
}

/// Panel title: the strongest text role below `TextStyle::Heading`. Used at
/// the top of docked panels, cards, and dialogs to anchor the hierarchy.
pub fn panel_title(text: &str) -> egui::RichText {
    egui::RichText::new(text)
        .size(15.0)
        .color(TEXT)
        .strong()
        .variation("wght", 650.0)
}

/// Monospace numeric readout text with tabular figures.
pub fn readout_text(text: impl Into<String>, size: f32, color: Color32) -> egui::RichText {
    egui::RichText::new(text.into())
        .family(egui::FontFamily::Monospace)
        .size(size)
        .color(color)
}

/// Relative luminance (WCAG) of a color, used to pick readable foregrounds.
fn luminance(color: Color32) -> f32 {
    let channel = |c: u8| {
        let c = f32::from(c) / 255.0;
        if c <= 0.039_38 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
}

fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Pick a readable label color for text drawn on top of `background`.
/// All stock track colors resolve to the dark ink; darkened (low-velocity)
/// fills resolve to white. Never assume white on arbitrary track colors.
pub fn contrasting_text(background: Color32) -> Color32 {
    const DARK_INK: Color32 = Color32::from_rgb(14, 16, 20);
    const LIGHT_INK: Color32 = Color32::from_rgb(255, 255, 255);
    if contrast_ratio(LIGHT_INK, background) >= contrast_ratio(DARK_INK, background) {
        LIGHT_INK
    } else {
        DARK_INK
    }
}

/// Convert a linear gain to decibels. 1.0 = 0 dB, 0.0 = -inf.
pub fn gain_to_db(gain: f32) -> f32 {
    if gain <= 0.0001 {
        f32::NEG_INFINITY
    } else {
        20.0 * gain.log10()
    }
}

/// Format a linear gain as a compact dB readout ("+3.5 dB", "-∞ dB").
pub fn format_db(gain: f32) -> String {
    let db = gain_to_db(gain);
    if db.is_infinite() {
        "-inf dB".to_string()
    } else {
        format!("{db:+.1} dB")
    }
}

/// Format a pan value as center/L/R ("C", "L35", "R80").
pub fn format_pan(pan: f32) -> String {
    if pan.abs() < 0.005 {
        "C".to_string()
    } else if pan < 0.0 {
        format!("L{:.0}", -pan * 100.0)
    } else {
        format!("R{:.0}", pan * 100.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_tokens_meet_contrast_on_workspace_surfaces() {
        for surface in [BG_APP, BG_PANEL, BG_RAISED] {
            assert!(contrast_ratio(TEXT, surface) >= 4.5, "primary text");
            assert!(contrast_ratio(MUTED, surface) >= 4.5, "secondary text");
            assert!(contrast_ratio(FAINT, surface) >= 4.5, "metadata text");
        }
    }

    #[test]
    fn bundled_fonts_expose_a_real_weight_axis() {
        let fonts: [&[u8]; 2] = [
            include_bytes!("../assets/fonts/InterVariable.ttf"),
            include_bytes!("../assets/fonts/JetBrainsMonoVariable.ttf"),
        ];
        for bytes in fonts {
            let data = egui::text::FontData::from_static(bytes);
            let axes = data.variation_axes();
            assert!(
                axes.iter().any(|axis| axis.tag == "wght"),
                "bundled font is missing its weight axis"
            );
        }
    }

    #[test]
    fn essential_graphics_have_distinct_contrast() {
        assert!(contrast_ratio(GRID_BAR, BG_APP) >= 3.0);
        assert!(contrast_ratio(SELECT, BG_PANEL) >= 3.0);
        assert!(contrast_ratio(ACCENT, BG_PANEL) >= 3.0);
    }

    #[test]
    fn sky_blue_selection_keeps_text_readable() {
        // Selected navigation surfaces use primary text on the deep fill.
        assert!(contrast_ratio(TEXT, SELECT_FILL) >= 4.5);
        assert!(contrast_ratio(SELECT, SELECT_FILL) >= 3.0);
        // Sky blue also works as text (hyperlinks, engaged toggle labels).
        assert!(contrast_ratio(SELECT, BG_RAISED) >= 4.5);
    }

    #[test]
    fn color_mix_preserves_endpoints() {
        let a = Color32::from_rgb(200, 100, 50);
        let b = Color32::from_rgb(20, 30, 40);
        assert_eq!(mix(a, b, 1.0), a);
        assert_eq!(mix(a, b, 0.0), b);
        assert_eq!(mix(a, b, 0.5), Color32::from_rgb(110, 65, 45));
        assert_eq!(tint(a, b, 0.0), a);
        assert_eq!(tint(a, b, 1.0), b);
        assert_eq!(tint(a, b, 0.5), Color32::from_rgb(110, 65, 45));
    }
}
