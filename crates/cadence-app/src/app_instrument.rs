//! Instrument rack (grouped parameter modules with units, reset and
//! gesture-level undo), mixer (scrolling strips + pinned master), and the
//! modal dialogs (export, delete confirmation, help, status details).

use super::widgets;
use super::*;
use crate::theme;
use cadence_core::{
    AdditiveParams, DrumParams, FilterMode, FmParams, Instrument, InstrumentKind, InstrumentPreset,
    PluckParams, SynthParams, Track, TrackEffects, Waveform,
};
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind,
};
use std::ops::RangeInclusive;

/// Centered instrument-rack cap: wide windows get symmetric gutters instead
/// of a dead right void (inside the 1180–1440 px design range).
const RACK_MAX_W: f32 = 1280.0;
/// Rack width at which 02 OUTPUT & EFFECTS moves into a right-hand sidebar
/// beside 01 SOUND instead of stacking below it.
const RACK_WIDE_W: f32 = 1040.0;
/// Sound-region width that switches synthesis modules to two balanced columns.
const RACK_2COL_W: f32 = 640.0;
/// Mixer strips flex to fill a small session, then keep a bounded width and
/// scroll when the project has many tracks. The extra room is for real L/R
/// meters beside the fader rather than a dead area before Master.
const MIN_STRIP_CONTENT_W: f32 = 144.0;
const MAX_STRIP_CONTENT_W: f32 = 300.0;
/// Pinned master bay width (~144 px).
const MASTER_BAY_W: f32 = 144.0;

impl CadenceApp {
    pub(crate) fn show_instrument(&mut self, ui: &mut egui::Ui) {
        let Some(track_id) = self.selected_track_id() else {
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(if self.project.tracks.is_empty() {
                        "No tracks yet — use + Track in Arrange to create one"
                    } else {
                        "Select a track to edit its instrument"
                    })
                    .size(12.5)
                    .color(theme::FAINT),
                );
            });
            return;
        };
        let track = self.project.track(track_id).unwrap().clone();
        let factory = Self::source_factory(track.instrument_source.as_deref()).or_else(|| {
            InstrumentPreset::ALL.iter().copied().find(|preset| {
                let factory = preset.instrument();
                track.instrument_base.as_ref() == Some(&factory)
                    || (track.instrument_base.is_none() && track.instrument == factory)
            })
        });
        let base_instrument = track
            .instrument_base
            .clone()
            .or_else(|| factory.map(|preset| preset.instrument()))
            .unwrap_or_else(|| track.instrument.clone());
        let instrument_source = track
            .instrument_source
            .clone()
            .or_else(|| factory.map(Self::factory_source));
        let custom_id = Self::source_custom(instrument_source.as_deref());
        let base_preset = Self::source_factory(instrument_source.as_deref()).or(factory);
        let description = if let Some(preset) = base_preset {
            preset.description().to_string()
        } else if let Some(id) = custom_id {
            self.project
                .user_preset(id)
                .map(|preset| {
                    format!(
                        "Project custom preset · {} · loaded tracks keep an independent copy.",
                        preset.instrument.kind.family_label()
                    )
                })
                .unwrap_or_else(|| "Custom track instrument".to_string())
        } else {
            format!(
                "{} · embedded track instrument",
                track.instrument.kind.family_label()
            )
        };
        let mut instrument = track.instrument.clone();
        let mut effects = track.effects.clone();
        let mut txn = TxnFlags::default();

        let edited = instrument != base_instrument;

        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;

            // Identity banner: the instrument name is the panel's real title,
            // with the track it belongs to above it and the preset actions on
            // the right. One 76 px band replaces the old two-row micro-label
            // stack, so the rack below starts sooner and scans faster.
            let width = (ui.available_width() - 16.0).max(280.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(8.0);
                widgets::region(
                    ui,
                    "instrument_header",
                    egui::vec2(width, 76.0),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        let rect = ui.max_rect();
                        let painter = ui.painter();
                        painter.rect_filled(rect, theme::CORNER_LG, theme::BG_PANEL);
                        painter.rect_stroke(
                            rect,
                            theme::CORNER_LG,
                            theme::HAIRLINE,
                            StrokeKind::Inside,
                        );
                        // Track identity rail: the same color the track uses in
                        // Arrange, so the instrument always names its owner.
                        let rail = Rect::from_min_size(
                            Pos2::new(rect.left() + 1.0, rect.top() + 10.0),
                            egui::vec2(4.0, rect.height() - 20.0),
                        );
                        painter.rect_filled(
                            rail,
                            egui::CornerRadius::same(2),
                            theme::track_color(track.color),
                        );

                        // Row 1: track context, preset name, preset actions.
                        ui.allocate_ui_with_layout(
                            egui::vec2(width, 48.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.add_space(18.0);
                                let actions_w = if custom_id.is_some() { 268.0 } else { 198.0 };
                                let title_w = (ui.available_width() - actions_w - 12.0).max(120.0);
                                ui.allocate_ui_with_layout(
                                    egui::vec2(title_w, 44.0),
                                    Layout::top_down(Align::LEFT),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.y = 1.0;
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 8.0;
                                            ui.label(
                                                RichText::new(track.name.to_uppercase())
                                                    .size(9.5)
                                                    .strong()
                                                    .variation("wght", 600.0)
                                                    .extra_letter_spacing(1.2)
                                                    .color(theme::FAINT),
                                            );
                                            let (badge_text, badge_fg, badge_bg) =
                                                if custom_id.is_some() {
                                                    ("CUSTOM", theme::SELECT, theme::SELECT_FILL_SOFT)
                                                } else if base_preset.is_some() {
                                                    ("FACTORY", theme::MUTED, theme::BG_RAISED)
                                                } else {
                                                    ("TRACK", theme::FAINT, theme::BG_RAISED)
                                                };
                                            header_badge(ui, badge_text, badge_fg, badge_bg);
                                            if edited {
                                                header_badge(
                                                    ui,
                                                    "EDITED",
                                                    theme::ACCENT_BRIGHT,
                                                    theme::ACCENT_FILL,
                                                )
                                                .on_hover_text(
                                                    "Different from the loaded snapshot — Reset preset restores it",
                                                );
                                            }
                                        });
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&instrument.name)
                                                    .size(19.0)
                                                    .strong()
                                                    .variation("wght", 650.0)
                                                    .color(theme::TEXT),
                                            )
                                            .truncate(),
                                        );
                                    },
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    ui.add_space(4.0);
                                    if widgets::action_button(
                                        ui,
                                        "Browse library",
                                        "Browse factory and project custom instruments",
                                        true,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        self.open_library(LibraryMode::EditTrack(track_id));
                                    }
                                    if let Some(id) = custom_id
                                        && widgets::tool_button(
                                            ui,
                                            "Update",
                                            "Update the linked custom preset from this track",
                                        )
                                        .clicked()
                                    {
                                        self.open_custom_dialog(
                                            CustomDialogMode::Update(id),
                                            Some(instrument.clone()),
                                        );
                                    }
                                    if widgets::tool_button(
                                        ui,
                                        "Save as",
                                        "Save the current sound as a project custom instrument",
                                    )
                                    .clicked()
                                    {
                                        self.open_custom_dialog(
                                            CustomDialogMode::SaveInstrument,
                                            Some(instrument.clone()),
                                        );
                                    }
                                });
                            },
                        );

                        // Row 2: family and description as metadata, plus the
                        // edited-only Reset preset action.
                        ui.allocate_ui_with_layout(
                            egui::vec2(width, 28.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                ui.add_space(18.0);
                                header_badge(
                                    ui,
                                    instrument.kind.family_label(),
                                    theme::SELECT,
                                    theme::SELECT_FILL_SOFT,
                                );
                                let right_reserve = if edited { 130.0 } else { 8.0 };
                                let desc_w = (ui.available_width() - right_reserve).max(60.0);
                                ui.allocate_ui_with_layout(
                                    egui::vec2(desc_w, 24.0),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&description)
                                                    .size(12.0)
                                                    .color(theme::FAINT),
                                            )
                                            .truncate(),
                                        );
                                    },
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.add_space(4.0);
                                    if edited
                                        && widgets::small_button(
                                            ui,
                                            "Reset preset",
                                            "Restore the loaded instrument snapshot (undoable)",
                                        )
                                        .clicked()
                                    {
                                        instrument = base_instrument.clone();
                                        txn.discrete = true;
                                    }
                                });
                                widgets::fill(ui);
                            },
                        );
                        widgets::fill(ui);
                    },
                );
            });

            // Modules: a centered, responsive rack. Wide racks give 01 SOUND
            // the left side and move 02 OUTPUT & EFFECTS into a dedicated
            // right sidebar; narrow racks stack the two regions. Symmetric
            // gutters kill the dead right void (1180–1440 px design range).
            egui::ScrollArea::vertical()
                .id_salt("instrument_scroll")
                .scroll_bar_visibility(
                    egui::containers::scroll_area::ScrollBarVisibility::AlwaysVisible,
                )
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add_space(12.0);
                    let full_w = ui.available_width();
                    let rack_w = (full_w - 24.0).clamp(280.0, RACK_MAX_W);
                    let gutter = ((full_w - rack_w) * 0.5).max(0.0);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(gutter);
                        ui.vertical(|ui| {
                            ui.set_min_width(rack_w);
                            ui.set_max_width(rack_w);
                            ui.spacing_mut().item_spacing.y = 4.0;
                            let defaults = base_instrument.clone();
                            let effect_defaults = TrackEffects::default();
                            if rack_w >= RACK_WIDE_W {
                                // Wide rack: synthesis modules on the left,
                                // Output and Track Effects in a separate
                                // right sidebar.
                                let sidebar_w = (rack_w * 0.34).clamp(320.0, 380.0);
                                let sound_w = rack_w - sidebar_w - 16.0;
                                ui.horizontal_top(|ui| {
                                    ui.spacing_mut().item_spacing.x = 0.0;
                                    ui.vertical(|ui| {
                                        ui.set_min_width(sound_w);
                                        ui.set_max_width(sound_w);
                                        ui.spacing_mut().item_spacing.y = 4.0;
                                        rack_section_header(ui, "01", "Sound", |_| {});
                                        show_sound_modules(
                                            ui,
                                            &mut instrument.kind,
                                            &defaults,
                                            sound_w,
                                            &mut txn,
                                        );
                                    });
                                    ui.add_space(16.0);
                                    ui.push_id("instrument_effects", |ui| {
                                        egui::Frame::new()
                                            .fill(theme::mix(
                                                theme::BG_PANEL,
                                                theme::BG_APP,
                                                0.45,
                                            ))
                                            .corner_radius(theme::CORNER_LG)
                                            .inner_margin(Margin::symmetric(12, 10))
                                            .show(ui, |ui| {
                                                ui.vertical(|ui| {
                                                let inner_w = sidebar_w - 24.0;
                                                ui.set_min_width(inner_w);
                                                ui.set_max_width(inner_w);
                                                ui.spacing_mut().item_spacing.y = 4.0;
                                                rack_section_header(
                                                    ui,
                                                    "02",
                                                    "Output & effects",
                                                    |ui| {
                                                        if effects != effect_defaults
                                                            && widgets::small_button(
                                                                ui,
                                                                "Reset effects",
                                                                "Restore drive, delay and reverb defaults (undoable)",
                                                            )
                                                            .clicked()
                                                        {
                                                            effects = effect_defaults.clone();
                                                            txn.discrete = true;
                                                        }
                                                    },
                                                );
                                                let (volume, volume_default) =
                                                    output_volume(&mut instrument.kind, &defaults);
                                                module_output(
                                                    ui,
                                                    volume,
                                                    volume_default,
                                                    &mut txn,
                                                );
                                                module_effect_drive(
                                                    ui,
                                                    &mut effects,
                                                    &effect_defaults,
                                                    &mut txn,
                                                );
                                                module_effect_delay(
                                                    ui,
                                                    &mut effects,
                                                    &effect_defaults,
                                                    &mut txn,
                                                );
                                                module_effect_reverb(
                                                    ui,
                                                    &mut effects,
                                                    &effect_defaults,
                                                    &mut txn,
                                                );
                                                });
                                            });
                                    });
                                });
                            } else {
                                // Narrow rack: the two regions stack, sound
                                // first, then Output and Track Effects.
                                rack_section_header(ui, "01", "Sound", |_| {});
                                show_sound_modules(
                                    ui,
                                    &mut instrument.kind,
                                    &defaults,
                                    rack_w,
                                    &mut txn,
                                );
                                ui.add_space(14.0);
                                ui.push_id("instrument_effects", |ui| {
                                    rack_section_header(ui, "02", "Output & effects", |ui| {
                                        if effects != effect_defaults
                                            && widgets::small_button(
                                                ui,
                                                "Reset effects",
                                                "Restore drive, delay and reverb defaults (undoable)",
                                            )
                                            .clicked()
                                        {
                                            effects = effect_defaults.clone();
                                            txn.discrete = true;
                                        }
                                    });
                                    let (volume, volume_default) =
                                        output_volume(&mut instrument.kind, &defaults);
                                    if rack_w >= RACK_2COL_W {
                                        // Balanced pairings: Output with
                                        // Delay, Drive with Reverb.
                                        ui.columns(2, |cols| {
                                            module_output(
                                                &mut cols[0],
                                                volume,
                                                volume_default,
                                                &mut txn,
                                            );
                                            module_effect_delay(
                                                &mut cols[0],
                                                &mut effects,
                                                &effect_defaults,
                                                &mut txn,
                                            );
                                            module_effect_drive(
                                                &mut cols[1],
                                                &mut effects,
                                                &effect_defaults,
                                                &mut txn,
                                            );
                                            module_effect_reverb(
                                                &mut cols[1],
                                                &mut effects,
                                                &effect_defaults,
                                                &mut txn,
                                            );
                                        });
                                    } else {
                                        module_output(ui, volume, volume_default, &mut txn);
                                        module_effect_drive(
                                            ui,
                                            &mut effects,
                                            &effect_defaults,
                                            &mut txn,
                                        );
                                        module_effect_delay(
                                            ui,
                                            &mut effects,
                                            &effect_defaults,
                                            &mut txn,
                                        );
                                        module_effect_reverb(
                                            ui,
                                            &mut effects,
                                            &effect_defaults,
                                            &mut txn,
                                        );
                                    }
                                });
                            }
                        });
                        ui.add_space(gutter);
                    });
                    ui.add_space(12.0);
                });
            widgets::fill(ui);
        });

        self.txn_commit(&txn);
        if instrument != track.instrument || effects != track.effects {
            let destination = self.project.track_mut(track_id).unwrap();
            destination.instrument = instrument;
            destination.instrument_base = Some(base_instrument);
            destination.instrument_source = instrument_source;
            destination.effects = effects;
        }
    }

    // -----------------------------------------------------------------
    // Mixer: scrolling track strips + pinned master
    // -----------------------------------------------------------------

    pub(crate) fn show_mixer(&mut self, ui: &mut egui::Ui) {
        let content_h = ui.available_height();
        // Fader height is derived from the measured strip chrome: the fader
        // gets whatever the dock leaves after the real content, targeting
        // 160 px and never dropping below 80 px. At short dock heights the
        // strips then overflow on purpose and the scroll area keeps
        // Delay/Reverb reachable instead of clipping them.
        let fixed_h = mixer_strip_fixed_height(ui);
        let fader_h = (content_h - fixed_h).clamp(80.0, 160.0);
        ui.push_id("mixer_row", |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let master_w = MASTER_BAY_W;
                let strips_w = (ui.available_width() - master_w).max(200.0);
                widgets::region(
                    ui,
                    "mixer_strips_region",
                    egui::vec2(strips_w, content_h),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        if self.project.tracks.is_empty() {
                            ui.vertical_centered(|ui| {
                                ui.add_space(24.0);
                                ui.label(
                                    RichText::new("No tracks yet — use + Track in Arrange")
                                        .size(12.5)
                                        .color(theme::MUTED),
                                );
                                ui.label(
                                    RichText::new("Master output remains available on the right")
                                        .size(11.5)
                                        .color(theme::FAINT),
                                );
                            });
                        } else {
                            // Track strips start at the left like the Arrange
                            // headers; Master remains pinned on the right.
                            let leading = 12.0;
                            let track_count = self.project.tracks.len();
                            let strip_w = mixer_strip_width(strips_w, track_count);
                            egui::ScrollArea::both()
                                .id_salt("mixer_strips_scroll")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.horizontal_top(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        ui.add_space(leading);
                                        for index in 0..self.project.tracks.len() {
                                            let track = self.project.tracks[index].clone();
                                            ui.push_id(("mixer_strip", track.id), |ui| {
                                                self.show_mixer_strip(ui, &track, fader_h, strip_w);
                                            });
                                        }
                                        ui.add_space(4.0);
                                    });
                                });
                        }
                        widgets::fill(ui);
                    },
                );
                widgets::region(
                    ui,
                    "mixer_master_region",
                    egui::vec2(master_w, content_h),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        let rect = ui.max_rect();
                        // Deliberate full-height bus bay behind the pinned
                        // master, separated from the strips by a hairline.
                        ui.painter().rect_filled(
                            rect,
                            0.0,
                            theme::mix(theme::BG_PANEL, theme::BG_APP, 0.4),
                        );
                        ui.painter()
                            .line_segment([rect.left_top(), rect.left_bottom()], theme::HAIRLINE);
                        // The bay scrolls only when the dock is too short for
                        // the master content, so LIMIT/CLIP stay reachable.
                        egui::ScrollArea::vertical()
                            .id_salt("mixer_master_scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                ui.push_id("master_strip", |ui| {
                                    self.show_master_strip(ui, fader_h, content_h);
                                });
                            });
                        widgets::fill(ui);
                    },
                );
                widgets::fill(ui);
            });
        });
        widgets::fill(ui);
    }

    fn show_mixer_strip(&mut self, ui: &mut egui::Ui, track: &Track, fader_h: f32, strip_w: f32) {
        let track_id = track.id;
        let selected = self.selected_track_id() == Some(track_id);
        let mut volume = track.volume;
        let mut pan = track.pan;
        let mut mute = track.mute;
        let mut solo = track.solo;
        let mut effects = track.effects.clone();
        let mut txn = TxnFlags::default();
        let meter_state = self
            .track_meters
            .get(&track_id)
            .copied()
            .unwrap_or_default();
        let meter_clipped = meter_state
            .channels
            .iter()
            .any(|channel| channel.clip_latched);

        let card = theme::card_frame()
            .inner_margin(Margin::symmetric(6, 6))
            .show(ui, |ui| {
                // Fixed ~120 px strips: truncating labels expand to the full
                // available width, which would otherwise stretch the first
                // strip across the whole mixer and push the others off-screen.
                ui.set_min_width(strip_w);
                ui.set_max_width(strip_w);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    // Header (color bar + names): clicking selects the track.
                    let bar_w = ui.available_width();
                    let (bar, bar_response) =
                        ui.allocate_exact_size(egui::vec2(bar_w, 4.0), Sense::click());
                    ui.painter()
                        .rect_filled(bar, 2.0, theme::track_color(track.color));
                    let bar_response = bar_response.on_hover_text("Select track");
                    let name_response = ui.add(
                        egui::Label::new(
                            RichText::new(&track.name)
                                .size(12.0)
                                .strong()
                                .variation("wght", 600.0)
                                .color(theme::TEXT),
                        )
                        .truncate()
                        .sense(Sense::click()),
                    );
                    let instrument_response = ui.add(
                        egui::Label::new(
                            RichText::new(&track.instrument.name)
                                .size(10.5)
                                .color(theme::FAINT),
                        )
                        .truncate()
                        .sense(Sense::click()),
                    );
                    if bar_response.clicked()
                        || name_response.clicked()
                        || instrument_response.clicked()
                    {
                        self.selected_track = Some(track_id);
                        self.clear_note_selection();
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        txn.absorb(widgets::fader(ui, &mut volume, 0.0..=1.5, fader_h, fmt_db));
                        widgets::paint_db_ticks(ui, fader_h);
                        let left = meter_state.channels[0];
                        let right = meter_state.channels[1];
                        let meter_w = (strip_w - 106.0).clamp(26.0, 64.0);
                        let meter_response = widgets::stereo_meter(
                            ui,
                            left.display,
                            left.peak,
                            right.display,
                            right.peak,
                            egui::vec2(meter_w, fader_h),
                            meter_clipped,
                        );
                        if meter_response.clicked() {
                            self.reset_track_meter_peak(track_id);
                        }
                        meter_response.on_hover_text(format!(
                            "{} L / {} R · peaks {} / {}\nPost-fader stereo · click to reset peaks and clip",
                            theme::format_db(left.display),
                            theme::format_db(right.display),
                            theme::format_db(left.peak),
                            theme::format_db(right.peak),
                        ));
                        let scale_w = strip_w - 106.0 - meter_w;
                        if scale_w > 28.0 {
                            ui.add_space(4.0);
                            paint_meter_scale(ui, fader_h);
                        }
                    });
                    txn.absorb(widgets::pan_control(ui, &mut pan, strip_w));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if widgets::toggle(ui, mute, "M", theme::MUTE, 24.0, 30.0, "Mute").clicked()
                        {
                            mute = !mute;
                            txn.discrete = true;
                        }
                        if widgets::toggle(ui, solo, "S", theme::SOLO, 24.0, 30.0, "Solo").clicked()
                        {
                            solo = !solo;
                            txn.discrete = true;
                        }
                    });
                    let delay_text = format!("{:.0}%", effects.delay_mix * 100.0);
                    txn.absorb(widgets::strip_control(
                        ui,
                        "DELAY",
                        &mut effects.delay_mix,
                        0.0..=1.0,
                        strip_w,
                        &delay_text,
                    ));
                    let reverb_text = format!("{:.0}%", effects.reverb_mix * 100.0);
                    txn.absorb(widgets::strip_control(
                        ui,
                        "REVERB",
                        &mut effects.reverb_mix,
                        0.0..=1.0,
                        strip_w,
                        &reverb_text,
                    ));
                });
            });

        // Selected-strip outline, painted over the card frame.
        if selected {
            ui.painter().rect_stroke(
                card.response.rect,
                theme::CORNER_LG,
                Stroke::new(2.0, theme::SELECT),
                StrokeKind::Inside,
            );
        }

        self.txn_commit(&txn);
        if volume != track.volume
            || pan != track.pan
            || mute != track.mute
            || solo != track.solo
            || effects != track.effects
        {
            let destination = self.project.track_mut(track_id).unwrap();
            destination.volume = volume;
            destination.pan = pan;
            destination.mute = mute;
            destination.solo = solo;
            destination.effects = effects;
        }
    }

    fn show_master_strip(&mut self, ui: &mut egui::Ui, fader_h: f32, bay_h: f32) {
        let mut volume = self.project.master_volume;
        let mut limiter = self.project.master_limiter;
        let mut txn = TxnFlags::default();

        let available_w = ui.available_width();
        theme::card_frame()
            .inner_margin(Margin::symmetric(8, 8))
            .outer_margin(Margin::symmetric(6, 8))
            .show(ui, |ui| {
                // Fill the bay so the master reads as a pinned, full-height
                // bus rather than a floating card. The width follows the
                // viewport so the card never clips when the bay's scroll bar
                // appears.
                ui.set_min_width((available_w - 30.0).max(96.0));
                ui.set_min_height((bay_h - 40.0).max(120.0));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    ui.label(theme::section_text("Master"))
                        .on_hover_text("Master volume, meter and limiter apply to all tracks");
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        txn.absorb(widgets::fader(ui, &mut volume, 0.0..=1.5, fader_h, fmt_db));
                        let meter_response = widgets::meter(
                            ui,
                            self.meter_display,
                            self.meter_peak,
                            egui::vec2(17.0, fader_h),
                        );
                        if meter_response.clicked() {
                            self.reset_meter_peak();
                        }
                        meter_response.on_hover_text(format!(
                            "Master output {} · peak {}\nClick to reset peak and clip indication",
                            theme::format_db(self.meter_display),
                            theme::format_db(self.meter_peak)
                        ));
                        paint_meter_scale(ui, fader_h);
                    });
                    let peak_color = if self.clip_latched {
                        theme::WARNING
                    } else {
                        theme::MUTED
                    };
                    let peak_response = ui
                        .add(
                            egui::Label::new(theme::readout_text(
                                format!("PK {}", theme::format_db(self.meter_peak)),
                                11.0,
                                peak_color,
                            ))
                            .sense(Sense::click()),
                        )
                        .on_hover_text(
                            "Peak output level — click to reset peak and clip indication",
                        );
                    if peak_response.clicked() {
                        self.reset_meter_peak();
                    }
                    if widgets::toggle(
                        ui,
                        limiter,
                        "LIMIT",
                        theme::OK,
                        24.0,
                        56.0,
                        "Master limiter",
                    )
                    .clicked()
                    {
                        limiter = !limiter;
                        txn.discrete = true;
                    }
                    // Latched clip indicator: stays until the peak is reset,
                    // independent of the instantaneous level.
                    if self.clip_latched {
                        ui.label(
                            RichText::new("CLIP")
                                .size(10.0)
                                .strong()
                                .variation("wght", 600.0)
                                .extra_letter_spacing(1.0)
                                .color(theme::WARNING),
                        )
                        .on_hover_text("Output clipped — click the meter or peak readout to reset");
                    }
                });
            });

        self.txn_commit(&txn);
        if volume != self.project.master_volume {
            self.project.master_volume = volume;
        }
        if limiter != self.project.master_limiter {
            self.project.master_limiter = limiter;
        }
    }

    // -----------------------------------------------------------------
    // Dialogs
    // -----------------------------------------------------------------

    pub(crate) fn show_dialogs(&mut self, context: &egui::Context) {
        self.show_library_dialogs(context);
        if self.export_dialog_open {
            let mut open = self.export_dialog_open;
            let mut close = false;
            egui::Window::new("Export WAV")
                .open(&mut open)
                .frame(theme::window_frame())
                .collapsible(false)
                .resizable(false)
                .show(context, |ui| {
                    ui.label(
                        RichText::new("Offline render settings")
                            .size(12.0)
                            .color(theme::MUTED),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(theme::section_text("Sample rate"));
                        egui::ComboBox::from_id_salt("export_sample_rate")
                            .selected_text(format!("{} Hz", self.project.sample_rate))
                            .show_ui(ui, |ui| {
                                for rate in [44_100, 48_000, 88_200, 96_000] {
                                    ui.selectable_value(
                                        &mut self.project.sample_rate,
                                        rate,
                                        format!("{rate} Hz"),
                                    );
                                }
                            });
                    });
                    ui.label(
                        RichText::new("24-bit stereo PCM · 2.5 second tail")
                            .size(11.5)
                            .color(theme::FAINT),
                    );
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if widgets::tool_button(ui, "Cancel", "Close without exporting").clicked() {
                            close = true;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add_enabled(
                                    !self.exporting,
                                    egui::Button::new(
                                        RichText::new("Choose file & render…").size(12.0),
                                    ),
                                )
                                .clicked()
                            {
                                close = true;
                                self.export_wav();
                            }
                        });
                    });
                });
            if close || !open {
                self.export_dialog_open = false;
            }
        }

        if let Some(track_id) = self.confirm_delete {
            let mut open = true;
            let mut close = false;
            egui::Window::new("Delete track")
                .open(&mut open)
                .frame(theme::window_frame())
                .collapsible(false)
                .resizable(false)
                .show(context, |ui| {
                    let (name, notes) = self
                        .project
                        .track(track_id)
                        .map(|track| (track.name.clone(), track.notes.len()))
                        .unwrap_or_default();
                    ui.label(
                        RichText::new(format!("Delete “{name}” and its {notes} notes?")).size(12.5),
                    );
                    ui.label(
                        RichText::new("Undo (Ctrl+Z) restores the track afterwards.")
                            .size(11.5)
                            .color(theme::FAINT),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if widgets::tool_button(ui, "Cancel", "Keep the track").clicked() {
                            close = true;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .button(RichText::new("Delete").size(12.0).color(theme::WARNING))
                                .clicked()
                            {
                                self.remove_track(track_id);
                                close = true;
                            }
                        });
                    });
                });
            if close || !open {
                self.confirm_delete = None;
            }
        }

        if self.help_open {
            let mut open = self.help_open;
            let viewport = context.viewport_rect();
            let help_max_height = (viewport.height() * 0.70).max(220.0);
            let help_window_size = egui::vec2(560.0, help_max_height + 54.0);
            let help_pos = viewport.center() - help_window_size * 0.5;
            egui::Window::new("Controls & gestures")
                .open(&mut open)
                .frame(theme::window_frame())
                .collapsible(false)
                .default_pos(help_pos)
                .default_size(help_window_size)
                .show(context, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("help_sections_scroll")
                        .max_height(help_max_height)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for &(title, lines) in HELP_SECTIONS {
                                ui.label(theme::section_text(title));
                                for &line in lines {
                                    ui.label(RichText::new(line).size(12.0).color(theme::MUTED));
                                }
                                ui.add_space(6.0);
                            }
                        });
                });
            if !open {
                self.help_open = false;
            }
        }

        if self.status_details_open {
            let mut open = self.status_details_open;
            egui::Window::new("Status")
                .open(&mut open)
                .frame(theme::window_frame())
                .collapsible(false)
                .show(context, |ui| {
                    ui.label(RichText::new(&self.status).size(12.5).color(theme::TEXT));
                });
            if !open {
                self.status_details_open = false;
            }
        }
    }
}

const HELP_SECTIONS: &[(&str, &[&str])] = &[
    (
        "Transport & help",
        &[
            "Space — play / pause · Home — seek to start",
            "F1 or ? — open this help",
            "Click or drag a ruler — seek",
            "Ctrl+scroll over Arrange or Piano Roll — zoom only that editor at the pointer",
            "In / Out — edit loop bounds · drag ruler loop handles — set range",
            "Position uses bar.beat.tick · four quarter-note beats per bar",
        ],
    ),
    (
        "Edit",
        &[
            "Ctrl/Cmd+Z — undo · Ctrl/Cmd+Y — redo · Ctrl/Cmd+S — save",
            "Delete / Backspace or the inspector Delete button — remove selected note",
            "Arrow keys — nudge selected note (start / pitch)",
            "Escape — all notes off",
        ],
    ),
    (
        "Tracks & dock",
        &[
            "+ Track or Ctrl/Cmd+L — open the shared instrument library",
            "Ctrl/Cmd+1…5 — Piano Roll / Instrument / Mixer / MIDI / Agents",
            "Drag the dock splitter — resize · chevron — collapse / expand",
            "Drag the track-header splitter — resize the header column",
            "Double-click an arrange lane — add a note at the snap grid",
        ],
    ),
    (
        "Audition",
        &[
            "Z S X D C V G B H N J M — lower octave",
            "Q W E R T Y U I — upper octave",
            "Piano-roll keys are clickable; K-octave stepper sets the computer-key octave",
            "Click a note — audition · drag across pitches — retrigger",
            "Up/Down nudge or velocity-lane gesture — audition",
        ],
    ),
    (
        "Arrange",
        &[
            "Drag a note — move (start + pitch)",
            "Right edge or Alt-drag — resize duration",
            "Right-click a note or select it and press Delete — remove",
        ],
    ),
    (
        "Piano roll",
        &[
            "+ Note — add at the playhead · double-click the grid — add at any pitch",
            "Selected-note Pitch / Start / Length fields — drag or type precise values",
            "Click — select + audition · drag — move + pitch audition",
            "Right edge or Alt-drag — resize · right-click or Delete button — remove",
            "Velocity lane — click/drag to set velocity + audition",
            "Scroll bars — keys and ruler stay frozen",
        ],
    ),
    (
        "Instrument & mixer",
        &[
            "+ Track / Library — browse factory and project custom instruments",
            "Save as / Update / Rename / Delete — manage reusable project custom presets",
            "Loading a preset preserves notes, track identity, mixer settings, and Track Effects",
            "Additive instruments expose six harmonic levels (H1–H6), ADSR, stereo spread, and Output",
            "Double-click a parameter value — reset it · Reset preset restores the loaded snapshot",
            "Reset effects — restore drive, delay and reverb defaults in one undoable step",
            "Click a mixer strip name — select its track · Master applies to all tracks",
            "Track meters — live post-fader L/R · click to reset peak and clip",
            "Click the master meter or peak readout — reset peak and clip indication",
        ],
    ),
    (
        "Coding agents",
        &[
            "Agents tab — choose an existing workspace, then Launch to open a new CLI terminal",
            "Antigravity, Codex, Claude Code, OpenCode, Cline, and Vibe use fixed allowlisted commands",
            "Refresh — rerun version detection · Docs / Install — open official instructions",
            "The agent can edit its workspace; Cadence never reads or stores its credentials",
        ],
    ),
];

// ---------------------------------------------------------------------------
// Value formatting (units for parameter readouts)
// ---------------------------------------------------------------------------

fn fmt_ms_s(value: f64) -> String {
    if value < 1.0 {
        format!("{:.0} ms", value * 1000.0)
    } else {
        format!("{value:.2} s")
    }
}

fn fmt_hz(value: f64) -> String {
    if value >= 1000.0 {
        format!("{:.2} kHz", value / 1000.0)
    } else {
        format!("{value:.0} Hz")
    }
}

fn fmt_pct(value: f64) -> String {
    format!("{:.0} %", value * 100.0)
}

fn fmt_db(value: f64) -> String {
    theme::format_db(value as f32)
}

fn fmt_cents(value: f64) -> String {
    format!("{value:.1} ct")
}

fn fmt_voices(value: f64) -> String {
    format!("{value:.0}")
}

fn fmt_ratio(value: f64) -> String {
    format!("{value:.2}")
}

fn fmt_beats(value: f64) -> String {
    format!("{value:.2} bt")
}

// ---------------------------------------------------------------------------
// Rack layout helpers (identity header badges, section headers, sound grid)
// ---------------------------------------------------------------------------

/// Small uppercase pill for the identity header's source and EDITED badges.
fn header_badge(ui: &mut egui::Ui, text: &str, fg: Color32, bg: Color32) -> egui::Response {
    egui::Frame::new()
        .fill(bg)
        .corner_radius(theme::CORNER)
        .inner_margin(Margin::symmetric(7, 3))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .size(9.5)
                    .strong()
                    .variation("wght", 600.0)
                    .extra_letter_spacing(1.0)
                    .color(fg),
            );
        })
        .response
}

/// Numbered rack section header ("01 SOUND"): accent index, uppercase
/// title, an optional right-aligned action and a hairline rule. Shared by
/// the sound region and the output/effects region so both read as peers.
/// This is a short auto-height row, not a full-height region.
fn rack_section_header(
    ui: &mut egui::Ui,
    index: &str,
    title: &str,
    right: impl FnOnce(&mut egui::Ui),
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(
            RichText::new(index)
                .family(egui::FontFamily::Monospace)
                .size(11.0)
                .strong()
                .variation("wght", 600.0)
                .color(theme::ACCENT),
        );
        ui.label(
            RichText::new(title.to_uppercase())
                .size(11.5)
                .strong()
                .variation("wght", 600.0)
                .extra_letter_spacing(1.2)
                .color(theme::TEXT),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
    widgets::hsep(ui);
    ui.add_space(8.0);
}

/// Synthesis modules for the active kind, in at most two balanced columns.
/// Single-module kinds (Pluck, Drums) get one full-width column instead of
/// stretching into a mostly empty two-column row. The instrument Output
/// module is deliberately NOT rendered here — it lives in the output &
/// effects region for all five kinds.
fn show_sound_modules(
    ui: &mut egui::Ui,
    kind: &mut InstrumentKind,
    defaults: &Instrument,
    width: f32,
    txn: &mut TxnFlags,
) {
    let two_col = width >= RACK_2COL_W;
    match kind {
        InstrumentKind::Synth(params) => {
            let d = synth_defaults(defaults, params);
            if two_col {
                ui.columns(2, |cols| {
                    module_synth_oscillator(&mut cols[0], params, &d, txn);
                    module_synth_filter(&mut cols[0], params, &d, txn);
                    module_adsr(
                        &mut cols[1],
                        &mut params.attack,
                        &mut params.decay,
                        &mut params.sustain,
                        &mut params.release,
                        (d.attack, d.decay, d.sustain, d.release),
                        0.001..=5.0,
                        txn,
                    );
                    module_synth_voice(&mut cols[1], params, &d, txn);
                });
            } else {
                module_synth_oscillator(ui, params, &d, txn);
                module_synth_filter(ui, params, &d, txn);
                module_adsr(
                    ui,
                    &mut params.attack,
                    &mut params.decay,
                    &mut params.sustain,
                    &mut params.release,
                    (d.attack, d.decay, d.sustain, d.release),
                    0.001..=5.0,
                    txn,
                );
                module_synth_voice(ui, params, &d, txn);
            }
        }
        InstrumentKind::Fm(params) => {
            let d = fm_defaults(defaults, params);
            if two_col {
                ui.columns(2, |cols| {
                    module_fm_modulator(&mut cols[0], params, &d, txn);
                    module_adsr(
                        &mut cols[1],
                        &mut params.attack,
                        &mut params.decay,
                        &mut params.sustain,
                        &mut params.release,
                        (d.attack, d.decay, d.sustain, d.release),
                        0.001..=8.0,
                        txn,
                    );
                });
            } else {
                module_fm_modulator(ui, params, &d, txn);
                module_adsr(
                    ui,
                    &mut params.attack,
                    &mut params.decay,
                    &mut params.sustain,
                    &mut params.release,
                    (d.attack, d.decay, d.sustain, d.release),
                    0.001..=8.0,
                    txn,
                );
            }
        }
        InstrumentKind::Pluck(params) => {
            let d = pluck_defaults(defaults, params);
            module_pluck_string(ui, params, &d, txn);
        }
        InstrumentKind::Drums(params) => {
            let d = drum_defaults(defaults, params);
            module_drums(ui, params, &d, txn);
        }
        InstrumentKind::Additive(params) => {
            let d = additive_defaults(defaults, params);
            if two_col {
                ui.columns(2, |cols| {
                    module_additive_harmonics(&mut cols[0], params, &d, txn);
                    module_adsr(
                        &mut cols[1],
                        &mut params.attack,
                        &mut params.decay,
                        &mut params.sustain,
                        &mut params.release,
                        (d.attack, d.decay, d.sustain, d.release),
                        0.001..=8.0,
                        txn,
                    );
                    module_additive_voice(&mut cols[1], params, &d, txn);
                });
            } else {
                module_additive_harmonics(ui, params, &d, txn);
                module_adsr(
                    ui,
                    &mut params.attack,
                    &mut params.decay,
                    &mut params.sustain,
                    &mut params.release,
                    (d.attack, d.decay, d.sustain, d.release),
                    0.001..=8.0,
                    txn,
                );
                module_additive_voice(ui, params, &d, txn);
            }
        }
    }
}

/// Output volume of the active kind plus its loaded-snapshot default, so
/// the rack renders the single Output module once in the output & effects
/// region instead of inside every kind-specific column match.
fn output_volume<'a>(kind: &'a mut InstrumentKind, defaults: &Instrument) -> (&'a mut f32, f32) {
    let default = match (&defaults.kind, &*kind) {
        (InstrumentKind::Synth(d), InstrumentKind::Synth(_)) => d.volume,
        (InstrumentKind::Fm(d), InstrumentKind::Fm(_)) => d.volume,
        (InstrumentKind::Pluck(d), InstrumentKind::Pluck(_)) => d.volume,
        (InstrumentKind::Drums(d), InstrumentKind::Drums(_)) => d.volume,
        (InstrumentKind::Additive(d), InstrumentKind::Additive(_)) => d.volume,
        _ => kind_volume(kind),
    };
    (kind_volume_mut(kind), default)
}

fn kind_volume(kind: &InstrumentKind) -> f32 {
    match kind {
        InstrumentKind::Synth(p) => p.volume,
        InstrumentKind::Fm(p) => p.volume,
        InstrumentKind::Pluck(p) => p.volume,
        InstrumentKind::Drums(p) => p.volume,
        InstrumentKind::Additive(p) => p.volume,
    }
}

fn kind_volume_mut(kind: &mut InstrumentKind) -> &mut f32 {
    match kind {
        InstrumentKind::Synth(p) => &mut p.volume,
        InstrumentKind::Fm(p) => &mut p.volume,
        InstrumentKind::Pluck(p) => &mut p.volume,
        InstrumentKind::Drums(p) => &mut p.volume,
        InstrumentKind::Additive(p) => &mut p.volume,
    }
}

// ---------------------------------------------------------------------------
// Instrument parameter modules
// ---------------------------------------------------------------------------

fn synth_defaults(defaults: &Instrument, current: &SynthParams) -> SynthParams {
    match &defaults.kind {
        InstrumentKind::Synth(params) => params.clone(),
        _ => current.clone(),
    }
}

fn fm_defaults(defaults: &Instrument, current: &FmParams) -> FmParams {
    match &defaults.kind {
        InstrumentKind::Fm(params) => params.clone(),
        _ => current.clone(),
    }
}

fn pluck_defaults(defaults: &Instrument, current: &PluckParams) -> PluckParams {
    match &defaults.kind {
        InstrumentKind::Pluck(params) => params.clone(),
        _ => current.clone(),
    }
}

fn drum_defaults(defaults: &Instrument, current: &DrumParams) -> DrumParams {
    match &defaults.kind {
        InstrumentKind::Drums(params) => params.clone(),
        _ => current.clone(),
    }
}

fn additive_defaults(defaults: &Instrument, current: &AdditiveParams) -> AdditiveParams {
    match &defaults.kind {
        InstrumentKind::Additive(params) => params.clone(),
        _ => current.clone(),
    }
}

/// Module card with an integrated 30 px header band: the title sits inside
/// the card above a hairline, so each module reads as one raised unit
/// instead of a floating label over a separate card.
fn module_card(ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    theme::card_frame()
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let header_w = ui.available_width();
            ui.allocate_ui_with_layout(
                egui::vec2(header_w, 30.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    let rect = ui.max_rect();
                    // Top corners match the card radius; the card's own
                    // hairline stroke frames the band.
                    ui.painter().rect_filled(
                        rect,
                        egui::CornerRadius {
                            nw: 8,
                            ne: 8,
                            sw: 0,
                            se: 0,
                        },
                        theme::mix(theme::BG_RAISED, theme::BG_PANEL, 0.5),
                    );
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new(title.to_uppercase())
                            .size(11.0)
                            .strong()
                            .variation("wght", 600.0)
                            .extra_letter_spacing(1.0)
                            .color(theme::MUTED),
                    );
                    // Consume the full band so the card cannot shrink the
                    // header row to the label height.
                    widgets::fill(ui);
                },
            );
            widgets::hsep(ui);
            egui::Frame::new()
                .inner_margin(Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;
                    body(ui);
                });
        });
}

fn module_synth_oscillator(
    ui: &mut egui::Ui,
    params: &mut SynthParams,
    defaults: &SynthParams,
    txn: &mut TxnFlags,
) {
    module_card(ui, "Oscillator", |ui| {
        widgets::waveform_preview(ui, params.waveform, 54.0);
        ui.add_space(4.0);
        let before = params.waveform;
        widgets::combo_row(
            ui,
            "Waveform",
            "synth_waveform",
            params.waveform.label(),
            |ui| {
                for waveform in Waveform::ALL {
                    ui.selectable_value(&mut params.waveform, waveform, waveform.label());
                }
            },
        );
        if params.waveform != before {
            txn.discrete = true;
        }
        txn.absorb(widgets::param_row(
            ui,
            "Unison",
            &mut params.unison,
            1..=7,
            false,
            defaults.unison,
            fmt_voices,
        ));
        txn.absorb(widgets::param_row(
            ui,
            "Detune",
            &mut params.detune,
            0.0..=50.0,
            false,
            defaults.detune,
            fmt_cents,
        ));
        txn.absorb(widgets::param_row(
            ui,
            "Stereo spread",
            &mut params.stereo_spread,
            0.0..=1.0,
            false,
            defaults.stereo_spread,
            fmt_pct,
        ));
    });
    ui.add_space(10.0);
}

fn module_synth_filter(
    ui: &mut egui::Ui,
    params: &mut SynthParams,
    defaults: &SynthParams,
    txn: &mut TxnFlags,
) {
    module_card(ui, "Filter", |ui| {
        let before = params.filter_mode;
        widgets::combo_row(
            ui,
            "Mode",
            "synth_filter_mode",
            params.filter_mode.label(),
            |ui| {
                for mode in FilterMode::ALL {
                    ui.selectable_value(&mut params.filter_mode, mode, mode.label());
                }
            },
        );
        if params.filter_mode != before {
            txn.discrete = true;
        }
        txn.absorb(widgets::param_row(
            ui,
            "Cutoff",
            &mut params.cutoff,
            40.0..=12_000.0,
            true,
            defaults.cutoff,
            fmt_hz,
        ));
        txn.absorb(widgets::param_row(
            ui,
            "Resonance",
            &mut params.resonance,
            0.0..=1.0,
            false,
            defaults.resonance,
            fmt_pct,
        ));
        txn.absorb(widgets::param_row(
            ui,
            "Envelope amt",
            &mut params.filter_env,
            0.0..=4.0,
            false,
            defaults.filter_env,
            fmt_ratio,
        ));
    });
    ui.add_space(10.0);
}

#[allow(clippy::too_many_arguments)]
fn module_adsr(
    ui: &mut egui::Ui,
    attack: &mut f32,
    decay: &mut f32,
    sustain: &mut f32,
    release: &mut f32,
    defaults: (f32, f32, f32, f32),
    decay_range: RangeInclusive<f32>,
    txn: &mut TxnFlags,
) {
    module_card(ui, "Envelope", |ui| {
        widgets::envelope_preview(ui, *attack, *decay, *sustain, *release, 68.0);
        ui.add_space(4.0);
        txn.absorb(widgets::param_row(
            ui,
            "Attack",
            attack,
            0.001..=4.0,
            true,
            defaults.0,
            fmt_ms_s,
        ));
        txn.absorb(widgets::param_row(
            ui,
            "Decay",
            decay,
            decay_range,
            true,
            defaults.1,
            fmt_ms_s,
        ));
        txn.absorb(widgets::param_row(
            ui,
            "Sustain",
            sustain,
            0.0..=1.0,
            false,
            defaults.2,
            fmt_pct,
        ));
        txn.absorb(widgets::param_row(
            ui,
            "Release",
            release,
            0.005..=8.0,
            true,
            defaults.3,
            fmt_ms_s,
        ));
    });
    ui.add_space(10.0);
}

fn module_synth_voice(
    ui: &mut egui::Ui,
    params: &mut SynthParams,
    defaults: &SynthParams,
    txn: &mut TxnFlags,
) {
    module_card(ui, "Voice", |ui| {
        txn.absorb(widgets::param_row(
            ui,
            "Sub level",
            &mut params.sub_level,
            0.0..=1.0,
            false,
            defaults.sub_level,
            fmt_pct,
        ));
        txn.absorb(widgets::param_row(
            ui,
            "Drive",
            &mut params.drive,
            0.0..=1.0,
            false,
            defaults.drive,
            fmt_pct,
        ));
    });
    ui.add_space(10.0);
}

fn module_fm_modulator(
    ui: &mut egui::Ui,
    params: &mut FmParams,
    defaults: &FmParams,
    txn: &mut TxnFlags,
) {
    module_card(ui, "Modulator", |ui| {
        txn.absorb(widgets::param_row(
            ui,
            "Ratio",
            &mut params.ratio,
            0.1..=16.0,
            true,
            defaults.ratio,
            fmt_ratio,
        ));
        txn.absorb(widgets::param_row(
            ui,
            "Index",
            &mut params.index,
            0.0..=12.0,
            false,
            defaults.index,
            fmt_ratio,
        ));
        txn.absorb(widgets::param_row(
            ui,
            "Index decay",
            &mut params.index_decay,
            0.01..=6.0,
            true,
            defaults.index_decay,
            fmt_ms_s,
        ));
        txn.absorb(widgets::param_row(
            ui,
            "Feedback",
            &mut params.feedback,
            0.0..=0.8,
            false,
            defaults.feedback,
            fmt_pct,
        ));
        txn.absorb(widgets::param_row(
            ui,
            "Tine transient",
            &mut params.tine,
            0.0..=1.0,
            false,
            defaults.tine,
            fmt_pct,
        ));
    });
    ui.add_space(10.0);
}

fn module_pluck_string(
    ui: &mut egui::Ui,
    params: &mut PluckParams,
    defaults: &PluckParams,
    txn: &mut TxnFlags,
) {
    module_card(ui, "String", |ui| {
        txn.absorb(widgets::param_row(
            ui,
            "Decay",
            &mut params.decay,
            0.05..=12.0,
            true,
            defaults.decay,
            fmt_ms_s,
        ));
        txn.absorb(widgets::param_row(
            ui,
            "Damping",
            &mut params.damping,
            0.0..=0.85,
            false,
            defaults.damping,
            fmt_pct,
        ));
        txn.absorb(widgets::param_row(
            ui,
            "Brightness",
            &mut params.brightness,
            0.03..=0.98,
            false,
            defaults.brightness,
            fmt_pct,
        ));
    });
    ui.add_space(10.0);
}

fn module_drums(
    ui: &mut egui::Ui,
    params: &mut DrumParams,
    defaults: &DrumParams,
    txn: &mut TxnFlags,
) {
    module_card(ui, "Kit", |ui| {
        ui.label(
            RichText::new(
                "Pitches: 36 kick · 38 snare · 39 clap · 42/46 hats · 45/47/50 toms · 37 rim · 56 cowbell · 49 crash",
            )
            .size(11.5)
            .color(theme::FAINT),
        );
        txn.absorb(widgets::param_row(
            ui,
            "Tone",
            &mut params.tone,
            0.0..=1.0,
            false,
            defaults.tone,
            fmt_pct,
        ));
        txn.absorb(widgets::param_row(
            ui,
            "Decay mult",
            &mut params.decay,
            0.1..=4.0,
            true,
            defaults.decay,
            fmt_ratio,
        ));
    });
    ui.add_space(10.0);
}

fn module_additive_harmonics(
    ui: &mut egui::Ui,
    params: &mut AdditiveParams,
    defaults: &AdditiveParams,
    txn: &mut TxnFlags,
) {
    module_card(ui, "Harmonics", |ui| {
        ui.label(
            RichText::new("Six partials · H1 is the fundamental · higher partials add brightness")
                .size(11.5)
                .color(theme::FAINT),
        );
        for index in 0..params.harmonics.len() {
            let label = format!("H{}", index + 1);
            txn.absorb(widgets::param_row(
                ui,
                &label,
                &mut params.harmonics[index],
                0.0..=1.0,
                false,
                defaults.harmonics[index],
                fmt_pct,
            ));
        }
    });
    ui.add_space(10.0);
}

fn module_additive_voice(
    ui: &mut egui::Ui,
    params: &mut AdditiveParams,
    defaults: &AdditiveParams,
    txn: &mut TxnFlags,
) {
    module_card(ui, "Voice", |ui| {
        txn.absorb(widgets::param_row(
            ui,
            "Stereo spread",
            &mut params.stereo_spread,
            0.0..=1.0,
            false,
            defaults.stereo_spread,
            fmt_pct,
        ));
    });
    ui.add_space(10.0);
}

fn module_output(ui: &mut egui::Ui, volume: &mut f32, default: f32, txn: &mut TxnFlags) {
    module_card(ui, "Output", |ui| {
        txn.absorb(widgets::param_row(
            ui,
            "Volume",
            volume,
            0.0..=1.5,
            false,
            default,
            fmt_db,
        ));
    });
    ui.add_space(10.0);
}

fn module_effect_drive(
    ui: &mut egui::Ui,
    effects: &mut TrackEffects,
    defaults: &TrackEffects,
    txn: &mut TxnFlags,
) {
    module_card(ui, "Drive", |ui| {
        txn.absorb(widgets::param_row(
            ui,
            "Drive",
            &mut effects.drive,
            0.0..=1.0,
            false,
            defaults.drive,
            fmt_pct,
        ));
    });
    ui.add_space(10.0);
}

fn module_effect_delay(
    ui: &mut egui::Ui,
    effects: &mut TrackEffects,
    defaults: &TrackEffects,
    txn: &mut TxnFlags,
) {
    module_card(ui, "Delay", |ui| {
        txn.absorb(widgets::param_row(
            ui,
            "Time",
            &mut effects.delay_beats,
            0.03..=4.0,
            true,
            defaults.delay_beats,
            fmt_beats,
        ));
        txn.absorb(widgets::param_row(
            ui,
            "Mix",
            &mut effects.delay_mix,
            0.0..=1.0,
            false,
            defaults.delay_mix,
            fmt_pct,
        ));
        txn.absorb(widgets::param_row(
            ui,
            "Feedback",
            &mut effects.feedback,
            0.0..=0.92,
            false,
            defaults.feedback,
            fmt_pct,
        ));
    });
    ui.add_space(10.0);
}

fn module_effect_reverb(
    ui: &mut egui::Ui,
    effects: &mut TrackEffects,
    defaults: &TrackEffects,
    txn: &mut TxnFlags,
) {
    module_card(ui, "Reverb", |ui| {
        txn.absorb(widgets::param_row(
            ui,
            "Mix",
            &mut effects.reverb_mix,
            0.0..=1.0,
            false,
            defaults.reverb_mix,
            fmt_pct,
        ));
        txn.absorb(widgets::param_row(
            ui,
            "Size",
            &mut effects.reverb_size,
            0.0..=1.0,
            false,
            defaults.reverb_size,
            fmt_pct,
        ));
    });
    ui.add_space(10.0);
}

// ---------------------------------------------------------------------------
// Mixer meter helpers
// ---------------------------------------------------------------------------

/// Content width for one mixer strip. Small sessions flex to use the dock;
/// dense sessions clamp at the minimum so horizontal scrolling remains useful.
fn mixer_strip_width(strips_w: f32, track_count: usize) -> f32 {
    let count = track_count.max(1);
    let gaps = 8.0 * count.saturating_sub(1) as f32;
    // Reserve the vertical scrollbar/gutter as well as card chrome. Without
    // this, a compact four-track session clips the last strip by a few pixels.
    ((strips_w - 12.0 - 4.0 - 12.0 - gaps - 12.0 * count as f32) / count as f32)
        .clamp(MIN_STRIP_CONTENT_W, MAX_STRIP_CONTENT_W)
}

/// Vertical space the strip chrome needs around the fader: card margins and
/// hairline, color bar, name/instrument labels (measured from the real
/// fonts), the fader's value readout, pan control, mute/solo row, delay and
/// reverb controls, and the item spacing between the eight stacked rows —
/// plus a small safety margin so an exactly-fitting dock never flickers a
/// scroll bar.
fn mixer_strip_fixed_height(ui: &egui::Ui) -> f32 {
    let painter = ui.painter();
    let name_h = painter
        .layout_no_wrap(
            String::from("Track"),
            FontId::proportional(12.0),
            theme::TEXT,
        )
        .size()
        .y;
    let instrument_h = painter
        .layout_no_wrap(
            String::from("Instrument"),
            FontId::proportional(10.5),
            theme::FAINT,
        )
        .size()
        .y;
    14.0 // card inner margin (6+6) + hairline stroke (1+1)
        + 4.0 // color bar
        + name_h
        + instrument_h
        + 18.0 // fader value readout below the slider
        + 38.0 // pan control
        + 24.0 // mute/solo row
        + 38.0 // delay control
        + 38.0 // reverb control
        + 6.0 * 7.0 // item spacing between the eight stacked rows
        + 6.0 // safety margin
}

/// Adaptive dBFS scale beside the master meter. Label positions come from
/// [`widgets::meter_fraction`] so the scale always matches the meter's
/// −60…0 dBFS mapping; shorter meters drop labels so values never collide.
fn paint_meter_scale(ui: &mut egui::Ui, meter_h: f32) {
    let width = ui.available_width().max(20.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, meter_h), Sense::hover());
    // Match the meter widget's 2 px inner inset so labels align with its
    // segments and peak line.
    let scale = rect.shrink2(egui::vec2(0.0, 2.0));
    let painter = ui.painter();
    let labels: &[f32] = if meter_h < 100.0 {
        &[0.0, -12.0, -48.0]
    } else if meter_h < 140.0 {
        &[0.0, -6.0, -12.0, -48.0]
    } else {
        &[0.0, -6.0, -12.0, -24.0, -48.0]
    };
    for &db in labels {
        let gain = 10.0_f32.powf(db / 20.0);
        let fraction = widgets::meter_fraction(gain);
        let y = scale.bottom() - fraction * scale.height();
        painter.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.left() + 3.0, y)],
            Stroke::new(1.0, theme::FAINT),
        );
        painter.text(
            Pos2::new(rect.left() + 5.0, y),
            Align2::LEFT_CENTER,
            format!("{db:+.0}"),
            FontId::monospace(9.0),
            theme::FAINT,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixer_strips_fill_small_sessions_and_clamp_dense_ones() {
        assert_eq!(mixer_strip_width(1_296.0, 4), 299.0);
        assert_eq!(mixer_strip_width(936.0, 4), 209.0);
        assert_eq!(mixer_strip_width(936.0, 8), MIN_STRIP_CONTENT_W);
        assert!(mixer_strip_width(1_296.0, 1) <= MAX_STRIP_CONTENT_W);
    }
}
