//! Piano roll editor: frozen key column and ruler, independently scrolling
//! note grid, contextual note inspector, and a velocity lane. All original
//! gestures are preserved (double-click add, drag move, right-edge resize,
//! right-click delete, snap, octave controls) with expanded hit rectangles and an Alt-drag
//! resize alternative for very short notes.

use super::widgets;
use super::*;
use crate::theme;
use cadence_core::{Note, NoteId, Track, TrackId, is_black_key, note_name};
use cadence_dsp::LiveEvent;
use eframe::egui::{
    self, Align, Align2, Color32, CursorIcon, FontId, Layout, Pos2, Rect, RichText, Sense, Shape,
    Stroke, StrokeKind, Vec2,
};
use std::collections::BTreeSet;

/// Contextual inspector strip between the note grid and velocity lane.
const PIANO_CONTEXT_H: f32 = 32.0;
/// Below this width the roll controls move into a labeled overflow menu.
const PIANO_COMPACT_W: f32 = 1180.0;

impl CadenceApp {
    pub(crate) fn show_piano_roll(&mut self, ui: &mut egui::Ui) {
        let Some(track_id) = self.selected_track_id() else {
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(if self.project.tracks.is_empty() {
                        "No tracks yet — use + Track in Arrange to create one"
                    } else {
                        "Select a track to open its piano roll"
                    })
                    .size(12.5)
                    .color(theme::FAINT),
                );
            });
            return;
        };
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.spacing_mut().item_spacing.x = 0.0;

            // Editor header (fixed 36 px): track context and reachable controls.
            // The selected-note inspector lives in the contextual strip below,
            // so narrow docks do not have to squeeze it beside these controls.
            let width = ui.available_width();
            let compact = width < PIANO_COMPACT_W;
            let context_h = if compact { 28.0 } else { PIANO_CONTEXT_H };
            let velocity_h = if compact { 48.0 } else { VELOCITY_LANE_H };
            widgets::region(
                ui,
                "roll_header",
                egui::vec2(width, 36.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    let rect = ui.max_rect();
                    ui.painter().rect_filled(rect, 0.0, theme::BG_PANEL);
                    ui.painter()
                        .line_segment([rect.left_bottom(), rect.right_bottom()], theme::HAIRLINE);
                    ui.spacing_mut().item_spacing.x = 10.0;
                    ui.add_space(12.0);

                    let track = self.project.track(track_id).unwrap().clone();
                    let (chip, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), Sense::hover());
                    ui.painter()
                        .rect_filled(chip, 2.0, theme::track_color(track.color));
                    if compact {
                        // Keep the instrument metadata available without
                        // letting it compete with the compact controls menu.
                        ui.label(
                            RichText::new(&track.name)
                                .size(12.5)
                                .strong()
                                .variation("wght", 600.0)
                                .color(theme::TEXT),
                        )
                        .on_hover_text(track.instrument.name.clone());
                    } else {
                        ui.label(
                            RichText::new(&track.name)
                                .size(12.5)
                                .strong()
                                .variation("wght", 600.0)
                                .color(theme::TEXT),
                        );
                        ui.label(
                            RichText::new(&track.instrument.name)
                                .size(11.5)
                                .color(theme::FAINT),
                        );
                    }
                    widgets::vsep(ui);
                    self.show_roll_header_controls(ui, track_id, compact);
                    widgets::fill(ui);
                },
            );

            // A dedicated action row keeps selection and navigation visible
            // instead of burying them among octave/snap/zoom controls.
            let selected_ids = self.selected_note_ids();
            let selection_count = selected_ids.len();
            let track_selection_count = selected_ids
                .iter()
                .filter(|(selected_track, _)| *selected_track == track_id)
                .count();
            let other_selection_count = selection_count - track_selection_count;
            let selection_text = match (track_selection_count, other_selection_count) {
                (0, 0) => "No selection".to_string(),
                (1, 0) => "1 note selected".to_string(),
                (count, 0) => format!("{count} notes selected"),
                (here, other) => format!("{here} here · {other} other track{}", if other == 1 { "" } else { "s" }),
            };
            widgets::region(
                ui,
                "roll_action_bar",
                egui::vec2(width, 28.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    let rect = ui.max_rect();
                    ui.painter().rect_filled(rect, 0.0, theme::BG_PANEL);
                    ui.painter()
                        .line_segment([rect.left_bottom(), rect.right_bottom()], theme::HAIRLINE);
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let controls_w = if compact { 238.0 } else { 250.0 };
                    let copy_w = (width - controls_w).max(0.0);
                    widgets::region(
                        ui,
                        "roll_action_copy",
                        egui::vec2(copy_w, 28.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = if compact { 5.0 } else { 8.0 };
                            ui.add_space(12.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&selection_text)
                                        .size(11.5)
                                        .strong()
                                        .variation("wght", 600.0)
                                        .color(if selection_count > 0 {
                                            theme::SELECT
                                        } else {
                                            theme::FAINT
                                        }),
                                )
                                .truncate(),
                            );
                            let hint = if compact {
                                "Drag empty: select · double-click: add"
                            } else {
                                "Click: audition · drag: move · empty drag: box select · double-click: add"
                            };
                            if copy_w > 260.0 {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(hint).size(11.0).color(theme::FAINT),
                                    )
                                    .truncate(),
                                );
                            }
                            widgets::fill(ui);
                        },
                    );
                    widgets::region(
                        ui,
                        "roll_action_controls",
                        egui::vec2(controls_w, 28.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = if compact { 5.0 } else { 8.0 };
                            if selection_count > 0
                                && widgets::small_button(
                                    ui,
                                    "Clear",
                                    "Clear all selected notes across tracks",
                                )
                                .clicked()
                            {
                                self.clear_note_selection();
                                self.status = "Selection cleared".into();
                            }
                            if widgets::small_button(
                                ui,
                                "Reveal",
                                "Scroll the selected note into the center of the Piano Roll",
                            )
                            .clicked()
                            {
                                self.reveal_selected_in_roll(track_id);
                            }
                            let follow = widgets::toggle(
                                ui,
                                self.roll_follow_playhead,
                                "Roll follow",
                                theme::SELECT,
                                22.0,
                                82.0,
                                "Follow the playhead in this Piano Roll only · explicit reveals pause it",
                            );
                            if follow.clicked() {
                                self.roll_follow_playhead = !self.roll_follow_playhead;
                            }
                            widgets::fill(ui);
                        },
                    );
                    widgets::fill(ui);
                },
            );

            // Main row: frozen keys | ruler + grid + context + velocity lane.
            ui.push_id("roll_main_row", |ui| {
                // `horizontal_top` (not `horizontal`) so the columns keep the
                // full dock height — `horizontal` clamps max_rect to 24 px.
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let col_h = ui.available_height();
                    let view_w = (ui.available_width() - ROLL_KEY_W).max(40.0);
                    let view_h = (col_h - RULER_H - context_h - velocity_h).max(40.0);
                    let rows = ROLL_ROWS as f32;
                    let top_pitch = f32::from(self.roll_low) + rows - 1.0;
                    if self.roll_follow_playhead
                        && self.transport.is_playing()
                        && self.roll_reveal_note.is_none()
                    {
                        let content_w = self.arrange_beats() as f32 * self.roll_pixels_per_beat;
                        let target_x =
                            self.transport.position() as f32 * self.roll_pixels_per_beat - view_w * 0.35;
                        self.roll_scroll.x = target_x.clamp(0.0, (content_w - view_w).max(0.0));
                    }
                    let mut reveal_applied = false;
                    if let Some((reveal_track, reveal_note)) = self.roll_reveal_note
                        && reveal_track == track_id
                    {
                        let reveal = self
                            .project
                            .note(reveal_track, reveal_note)
                            .map(|note| (note.pitch, note.start, note.duration));
                        if let Some((pitch, start, duration)) = reveal {
                            let row = (top_pitch - f32::from(pitch)).clamp(0.0, rows - 1.0);
                            let content_h = rows * ROLL_ROW_H;
                            let target_y = row * ROLL_ROW_H + ROLL_ROW_H * 0.5 - view_h * 0.5;
                            self.roll_scroll.y = target_y.clamp(0.0, (content_h - view_h).max(0.0));
                            let center_beat = start + duration * 0.5;
                            let content_w = self.arrange_beats() as f32 * self.roll_pixels_per_beat;
                            let target_x = center_beat as f32 * self.roll_pixels_per_beat - view_w * 0.5;
                            self.roll_scroll.x = target_x.clamp(0.0, (content_w - view_w).max(0.0));
                        }
                        self.roll_center_track = Some(track_id);
                        self.roll_reveal_note = None;
                        reveal_applied = true;
                    }
                    // Center the keyboard on the track's average note pitch
                    // (middle C when empty) the first time the roll opens for
                    // a track. A timeline reveal above takes precedence and
                    // runs again for repeated clicks on the same track.
                    if !reveal_applied && self.roll_center_track != Some(track_id) {
                        self.roll_center_track = Some(track_id);
                        let pitches: Vec<f32> = self
                            .project
                            .track(track_id)
                            .map(|t| t.notes.iter().map(|n| f32::from(n.pitch)).collect())
                            .unwrap_or_default();
                        let avg = if pitches.is_empty() {
                            60.0
                        } else {
                            pitches.iter().sum::<f32>() / pitches.len() as f32
                        };
                        let row = (top_pitch - avg).clamp(0.0, rows - 1.0);
                        let content_h = rows * ROLL_ROW_H;
                        let target = row * ROLL_ROW_H + ROLL_ROW_H * 0.5 - view_h * 0.5;
                        self.roll_scroll.y = target.clamp(0.0, (content_h - view_h).max(0.0));
                    }
                    widgets::region(
                        ui,
                        "roll_keys_column",
                        egui::vec2(ROLL_KEY_W, col_h),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            self.show_roll_corner(ui, RULER_H, "", "roll_corner_top");
                            let keys_h = (col_h - RULER_H - context_h - velocity_h).max(40.0);
                            let width = ui.available_width();
                            widgets::region(
                                ui,
                                "roll_keys_region",
                                egui::vec2(width, keys_h),
                                Layout::top_down(Align::LEFT),
                                |ui| {
                                    self.show_roll_keys(ui, track_id);
                                    widgets::fill(ui);
                                },
                            );
                            self.show_roll_corner(ui, context_h, "Note", "roll_corner_context");
                            self.show_roll_velocity_corner(ui, velocity_h);
                            widgets::fill(ui);
                        },
                    );
                    let right_w = ui.available_width();
                    let right_h = ui.available_height();
                    widgets::region(
                        ui,
                        "roll_right_column",
                        egui::vec2(right_w, right_h),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            // Ctrl+scroll zooms the ruler, grid, and velocity
                            // lane together while preserving the pointer's beat.
                            let beats = self.arrange_beats();
                            apply_timeline_zoom(
                                ui,
                                &mut self.roll_pixels_per_beat,
                                &mut self.roll_scroll.x,
                                beats,
                            );
                            self.show_roll_ruler(ui);
                            let grid_h = (right_h - RULER_H - context_h - velocity_h).max(40.0);
                            let width = ui.available_width();
                            widgets::region(
                                ui,
                                "roll_grid_region",
                                egui::vec2(width, grid_h),
                                Layout::top_down(Align::LEFT),
                                |ui| {
                                    self.show_roll_grid(ui, track_id);
                                    widgets::fill(ui);
                                },
                            );
                            self.show_roll_context_strip(ui, track_id, compact);
                            let width = ui.available_width();
                            widgets::region(
                                ui,
                                "roll_velocity_region",
                                egui::vec2(width, velocity_h),
                                Layout::top_down(Align::LEFT),
                                |ui| {
                                    self.show_velocity_lane(ui, track_id, velocity_h);
                                    widgets::fill(ui);
                                },
                            );
                            widgets::fill(ui);
                        },
                    );
                    widgets::fill(ui);
                });
            });
            widgets::fill(ui);
        });
    }

    /// Roll controls stay in the header at normal widths. At compact widths
    /// the same controls are collected in a labeled menu rather than clipped
    /// or dropped from the editor.
    fn show_roll_header_controls(&mut self, ui: &mut egui::Ui, track_id: TrackId, compact: bool) {
        if compact {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(8.0);
                // Creation is a primary action, so it stays visible instead
                // of disappearing into the secondary settings menu.
                if widgets::tool_button(
                    ui,
                    "+ Note",
                    "Add a snap-length note at the playhead, audition it, and reveal it",
                )
                .clicked()
                {
                    self.add_note_at_playhead(track_id);
                }
                ui.menu_button(RichText::new("Roll controls").size(11.5), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(theme::section_text("Selection"));
                    if widgets::tool_button(
                        ui,
                        "Reveal selected note",
                        "Center the selected note in the Piano Roll",
                    )
                    .clicked()
                    {
                        self.reveal_selected_in_roll(track_id);
                    }
                    let follow = widgets::toggle(
                        ui,
                        self.roll_follow_playhead,
                        "Roll follow",
                        theme::SELECT,
                        26.0,
                        140.0,
                        "Follow the playhead in this Piano Roll only · explicit reveals pause it",
                    );
                    if follow.clicked() {
                        self.roll_follow_playhead = !self.roll_follow_playhead;
                    }
                    if !self.selected_note_ids().is_empty()
                        && widgets::tool_button(ui, "Clear selection", "Clear selected notes")
                            .clicked()
                    {
                        self.clear_note_selection();
                        self.status = "Selection cleared".into();
                    }
                    ui.separator();
                    ui.label(theme::section_text("Snap"));
                    egui::ComboBox::from_id_salt("piano_roll_snap")
                        .selected_text(snap_label(self.snap))
                        .width(74.0)
                        .show_ui(ui, |ui| {
                            for (value, label) in SNAP_VALUES {
                                ui.selectable_value(&mut self.snap, value, label);
                            }
                        });
                    ui.separator();

                    ui.label(theme::section_text("Roll"));
                    ui.horizontal(|ui| {
                        if widgets::small_button(ui, "−", "Scroll keyboard down an octave")
                            .clicked()
                        {
                            self.roll_low = self.roll_low.saturating_sub(12);
                        }
                        ui.label(theme::readout_text(
                            note_name(self.roll_low),
                            11.5,
                            theme::TEXT,
                        ))
                        .on_hover_text("Lowest visible note");
                        if widgets::small_button(ui, "+", "Scroll keyboard up an octave").clicked()
                        {
                            self.roll_low = self.roll_low.saturating_add(12).min(79);
                        }
                    });
                    ui.separator();

                    ui.label(theme::section_text("Keys"));
                    ui.horizontal(|ui| {
                        if widgets::small_button(ui, "−", "Computer-keyboard octave down").clicked()
                        {
                            self.keyboard_octave = self.keyboard_octave.saturating_sub(1);
                            self.release_live_keys();
                        }
                        ui.label(theme::readout_text(
                            format!("K{}", self.keyboard_octave),
                            11.5,
                            theme::TEXT,
                        ))
                        .on_hover_text("Computer-keyboard octave");
                        if widgets::small_button(ui, "+", "Computer-keyboard octave up").clicked() {
                            self.keyboard_octave = (self.keyboard_octave + 1).min(9);
                            self.release_live_keys();
                        }
                    });
                    ui.separator();

                    ui.label(theme::section_text("Zoom"));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().slider_width = 120.0;
                        widgets::slider(
                            ui,
                            "roll_zoom_slider_compact",
                            &mut self.roll_pixels_per_beat,
                            MIN_PIXELS_PER_BEAT..=MAX_PIXELS_PER_BEAT,
                            120.0,
                        )
                        .on_hover_text("Ctrl+scroll over the Piano Roll to zoom at the pointer");
                        ui.label(theme::readout_text(
                            format!("{:.0}", self.roll_pixels_per_beat),
                            11.0,
                            theme::MUTED,
                        ));
                    });
                });
            });
            return;
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(8.0);
            ui.label(theme::readout_text(
                format!("{:.0}", self.roll_pixels_per_beat),
                11.0,
                theme::MUTED,
            ));
            ui.spacing_mut().slider_width = 80.0;
            widgets::slider(
                ui,
                "roll_zoom_slider",
                &mut self.roll_pixels_per_beat,
                MIN_PIXELS_PER_BEAT..=MAX_PIXELS_PER_BEAT,
                80.0,
            )
            .on_hover_text("Ctrl+scroll over the Piano Roll to zoom at the pointer");
            ui.label(theme::section_text("Zoom"));
            widgets::vsep(ui);
            if widgets::small_button(ui, "+", "Computer-keyboard octave up").clicked() {
                self.keyboard_octave = (self.keyboard_octave + 1).min(9);
                self.release_live_keys();
            }
            ui.label(theme::readout_text(
                format!("K{}", self.keyboard_octave),
                11.5,
                theme::TEXT,
            ))
            .on_hover_text("Computer-keyboard octave");
            if widgets::small_button(ui, "−", "Computer-keyboard octave down").clicked() {
                self.keyboard_octave = self.keyboard_octave.saturating_sub(1);
                self.release_live_keys();
            }
            ui.label(theme::section_text("Keys"));
            widgets::vsep(ui);
            if widgets::small_button(ui, "+", "Scroll keyboard up an octave").clicked() {
                self.roll_low = self.roll_low.saturating_add(12).min(79);
            }
            ui.label(theme::readout_text(
                note_name(self.roll_low),
                11.5,
                theme::TEXT,
            ))
            .on_hover_text("Lowest visible note");
            if widgets::small_button(ui, "−", "Scroll keyboard down an octave").clicked() {
                self.roll_low = self.roll_low.saturating_sub(12);
            }
            ui.label(theme::section_text("Roll"));
            widgets::vsep(ui);
            egui::ComboBox::from_id_salt("piano_roll_snap")
                .selected_text(snap_label(self.snap))
                .width(74.0)
                .show_ui(ui, |ui| {
                    for (value, label) in SNAP_VALUES {
                        ui.selectable_value(&mut self.snap, value, label);
                    }
                });
            ui.label(theme::section_text("Snap"));
            widgets::vsep(ui);
            if widgets::tool_button(
                ui,
                "+ Note",
                "Add a snap-length note at the playhead, audition it, and reveal it",
            )
            .clicked()
            {
                self.add_note_at_playhead(track_id);
            }
        });
    }

    /// Selected-note editors and the retained velocity slider live directly
    /// above the lane they describe. The empty state keeps the strip's height
    /// stable so the frozen key column and the grid never drift apart.
    fn show_roll_context_strip(&mut self, ui: &mut egui::Ui, track_id: TrackId, compact: bool) {
        let width = ui.available_width();
        let height = if compact { 28.0 } else { PIANO_CONTEXT_H };
        let selected = match self.selected_note {
            Some((sel_track, sel_note)) if sel_track == track_id => self
                .project
                .note(sel_track, sel_note)
                .copied()
                .map(|note| (sel_track, sel_note, note)),
            _ => None,
        };
        let low = self.roll_low;
        let selection_count = self.selected_note_ids().len();
        widgets::region(
            ui,
            "roll_context_strip",
            egui::vec2(width, height),
            Layout::left_to_right(Align::Center),
            |ui| {
                let rect = ui.max_rect();
                ui.painter().rect_filled(rect, 0.0, theme::BG_PANEL);
                ui.painter()
                    .line_segment([rect.left_top(), rect.right_top()], theme::HAIRLINE);
                ui.painter().line_segment(
                    [rect.left_bottom(), rect.right_bottom()],
                    Stroke::new(1.0, theme::LINE_STRONG),
                );
                ui.spacing_mut().item_spacing.x = if compact { 5.0 } else { 8.0 };

                if let Some((sel_track, sel_note, note)) = selected {
                    let control_h = if compact { 24.0 } else { 26.0 };
                    let flags = |response: &egui::Response| TxnFlags {
                        changed: response.changed(),
                        drag_started: response.drag_started(),
                        drag_stopped: response.drag_stopped(),
                        ..TxnFlags::default()
                    };
                    if !compact {
                        let selection_label = if selection_count > 1 {
                            format!("{selection_count} selected · primary")
                        } else {
                            "Selected".to_string()
                        };
                        ui.label(theme::section_text(&selection_label))
                            .on_hover_text(if selection_count > 1 {
                                "Fields edit the primary note; group drag and Delete apply to the whole selection"
                            } else {
                                "Selected note"
                            });
                        ui.label(theme::section_text("Pitch"));
                    } else if selection_count > 1 {
                        ui.label(theme::section_text("Primary")).on_hover_text(
                            "These fields edit the primary note; group drag and Delete apply to the whole selection",
                        );
                    }
                    ui.push_id("selected_pitch", |ui| {
                        let mut pitch = i32::from(note.pitch);
                        let mut drag = egui::DragValue::new(&mut pitch)
                            .range(0..=127)
                            .speed(1.0)
                            .min_size(egui::vec2(if compact { 88.0 } else { 64.0 }, control_h));
                        if compact {
                            drag = drag.prefix("Pitch ");
                        }
                        let response = ui.add(drag);
                        let mut txn = flags(&response);
                        if pitch != i32::from(note.pitch) {
                            txn.changed = true;
                            self.txn_commit(&txn);
                            let new_pitch = pitch.clamp(0, 127) as u8;
                            if let Some(edit) = self.project.note_mut(sel_track, sel_note) {
                                edit.pitch = new_pitch;
                            }
                            self.audition_note(sel_track, new_pitch, note.velocity);
                            self.status =
                                format!("Pitch {} — Ctrl+Z to undo", note_name(new_pitch));
                        }
                        response.on_hover_text("Pitch — drag or type a MIDI note number");
                    });
                    ui.label(theme::readout_text(
                        note_name(note.pitch),
                        11.5,
                        theme::TEXT,
                    ))
                    .on_hover_text("Pitch name");
                    if !compact {
                        ui.label(theme::section_text("Start"));
                    }
                    ui.push_id("selected_start", |ui| {
                        let mut start = note.start;
                        let mut drag = egui::DragValue::new(&mut start)
                            .range(0.0..=1024.0)
                            .speed(0.05)
                            .min_decimals(2)
                            .max_decimals(2)
                            .suffix(" bt")
                            .min_size(egui::vec2(if compact { 128.0 } else { 96.0 }, control_h));
                        if compact {
                            drag = drag.prefix("Start ");
                        }
                        let response = ui.add(drag);
                        let mut txn = flags(&response);
                        if start != note.start {
                            txn.changed = true;
                            self.txn_commit(&txn);
                            if let Some(edit) = self.project.note_mut(sel_track, sel_note) {
                                edit.start = start.max(0.0);
                            }
                            self.status = format!("Start {:.2} beats — Ctrl+Z to undo", start);
                        }
                        response.on_hover_text("Start in quarter-note beats — drag or type");
                    });
                    if !compact {
                        ui.label(theme::section_text("Length"));
                    }
                    ui.push_id("selected_duration", |ui| {
                        let mut duration = note.duration;
                        let mut drag = egui::DragValue::new(&mut duration)
                            .range(0.0625..=1024.0)
                            .speed(0.05)
                            .min_decimals(2)
                            .max_decimals(2)
                            .suffix(" bt")
                            .min_size(egui::vec2(if compact { 116.0 } else { 96.0 }, control_h));
                        if compact {
                            drag = drag.prefix("Len ");
                        }
                        let response = ui.add(drag);
                        let mut txn = flags(&response);
                        if duration != note.duration {
                            txn.changed = true;
                            self.txn_commit(&txn);
                            if let Some(edit) = self.project.note_mut(sel_track, sel_note) {
                                edit.duration = duration.max(0.0625);
                            }
                            self.status = format!("Length {:.2} beats — Ctrl+Z to undo", duration);
                        }
                        response.on_hover_text(
                            "Length in quarter-note beats — drag/type or use the note's right edge",
                        );
                    });
                    ui.label(theme::readout_text(
                        format!("{:.0}%", note.velocity * 100.0),
                        12.0,
                        theme::MUTED,
                    ))
                    .on_hover_text("Velocity");
                    // This is a roll-range check, not a claim about the
                    // current scroll viewport.
                    if note.pitch < low || note.pitch >= low.saturating_add(ROLL_ROWS as u8) {
                        ui.label(
                            RichText::new("outside roll range")
                                .size(11.0)
                                .strong()
                                .variation("wght", 600.0)
                                .color(theme::WARNING),
                        )
                        .on_hover_text("Selected note is outside the configured roll pitch range");
                    }
                    widgets::vsep(ui);
                    // Retained velocity slider (alternative to the lane), with
                    // the original gesture-level undo transaction intact.
                    let mut velocity = note.velocity;
                    ui.label(theme::section_text("Velocity"));
                    ui.spacing_mut().slider_width = if compact { 64.0 } else { 90.0 };
                    let velocity_response = widgets::slider(
                        ui,
                        "roll_velocity_slider",
                        &mut velocity,
                        0.01..=1.0,
                        if compact { 64.0 } else { 90.0 },
                    );
                    let mut txn = flags(&velocity_response);
                    if velocity != note.velocity {
                        txn.changed = true;
                        self.txn_commit(&txn);
                        if let Some(edit) = self.project.note_mut(sel_track, sel_note) {
                            edit.velocity = velocity;
                        }
                        self.status = format!("Velocity {:.0}% — Ctrl+Z to undo", velocity * 100.0);
                    }
                    widgets::vsep(ui);
                    let delete_label = if selection_count > 1 {
                        format!("Delete {selection_count}")
                    } else {
                        "Delete".to_string()
                    };
                    if widgets::small_button(
                        ui,
                        &delete_label,
                        if selection_count > 1 {
                            "Delete every selected note across tracks (Delete / Backspace)"
                        } else {
                            "Delete selected note (Delete / Backspace)"
                        },
                    )
                    .clicked()
                    {
                        self.delete_selected_notes();
                    }
                } else {
                    ui.label(
                        RichText::new(if compact {
                            "Double-click grid to add · select a note to edit"
                        } else {
                            "Double-click grid to add a note · select one to edit pitch, start, length and velocity"
                        })
                        .size(11.0)
                        .color(theme::FAINT),
                    );
                }
                widgets::fill(ui);
            },
        );
    }

    fn show_roll_corner(
        &mut self,
        ui: &mut egui::Ui,
        height: f32,
        label: &str,
        salt: &'static str,
    ) {
        let width = ui.available_width();
        widgets::region(
            ui,
            salt,
            egui::vec2(width, height),
            Layout::left_to_right(Align::Center),
            |ui| {
                let rect = ui.max_rect();
                ui.painter().rect_filled(rect, 0.0, theme::BG_PANEL);
                ui.painter()
                    .line_segment([rect.left_bottom(), rect.right_bottom()], theme::HAIRLINE);
                ui.painter().line_segment(
                    [rect.right_top(), rect.right_bottom()],
                    Stroke::new(1.0, theme::LINE_STRONG),
                );
                if !label.is_empty() {
                    ui.label(theme::section_text(label));
                }
                widgets::fill(ui);
            },
        );
    }

    /// Frozen velocity scale. Percent labels live here rather than on top of
    /// scrolling stems, so they remain readable and never obscure a chord.
    fn show_roll_velocity_corner(&mut self, ui: &mut egui::Ui, height: f32) {
        let width = ui.available_width();
        widgets::region(
            ui,
            "roll_corner_vel",
            egui::vec2(width, height),
            Layout::left_to_right(Align::Center),
            |ui| {
                let rect = ui.max_rect();
                let painter = ui.painter();
                painter.rect_filled(rect, 0.0, theme::BG_PANEL);
                painter.line_segment([rect.left_bottom(), rect.right_bottom()], theme::HAIRLINE);
                painter.line_segment(
                    [rect.right_top(), rect.right_bottom()],
                    Stroke::new(1.0, theme::LINE_STRONG),
                );
                painter.text(
                    rect.left_top() + Vec2::new(6.0, 3.0),
                    Align2::LEFT_TOP,
                    "VEL",
                    FontId::monospace(9.0),
                    theme::FAINT,
                );
                let base_y = rect.bottom() - 4.0;
                let max_h = height - 10.0;
                for (fraction, label) in [(0.0, "0%"), (0.5, "50%"), (1.0, "100%")] {
                    let y =
                        (base_y - fraction * max_h).clamp(rect.top() + 6.0, rect.bottom() - 6.0);
                    painter.text(
                        Pos2::new(rect.right() - 6.0, y),
                        Align2::RIGHT_CENTER,
                        label,
                        FontId::monospace(9.0),
                        theme::FAINT,
                    );
                }
                widgets::fill(ui);
            },
        );
    }

    fn show_roll_keys(&mut self, ui: &mut egui::Ui, track_id: TrackId) {
        let low = self.roll_low;
        let height = ROLL_ROWS as f32 * ROLL_ROW_H;
        let scroll_y = self.roll_scroll.y;
        let out = egui::ScrollArea::vertical()
            .id_salt("roll_keys_scroll")
            // The grid owns the visible vertical bar; keys remain a frozen,
            // synchronized follower rather than a second scroll control.
            .scroll_bar_visibility(egui::containers::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .vertical_scroll_offset(scroll_y)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(ROLL_KEY_W, height), Sense::click_and_drag());
                let painter = ui.painter();
                painter.rect_filled(rect, 0.0, theme::BG_INSET);
                let pointer = response.interact_pointer_pos();
                let pointer_down = ui.input(|input| input.pointer.primary_down());
                let mut hover_pitch = None;
                for row in 0..ROLL_ROWS {
                    let pitch = low + (ROLL_ROWS - 1 - row) as u8;
                    let y = rect.top() + row as f32 * ROLL_ROW_H;
                    let key_rect = Rect::from_min_max(
                        Pos2::new(rect.left(), y),
                        Pos2::new(rect.right(), y + ROLL_ROW_H),
                    );
                    let black = is_black_key(pitch);
                    // Hit testing deliberately remains the full row, including
                    // the empty left portion of a black-key row.
                    let hovered = pointer.is_some_and(|pos| key_rect.contains(pos));
                    if hovered {
                        hover_pitch = Some(pitch);
                    }
                    let pressed = self.audition_key == Some(pitch);
                    let base = if black {
                        Color32::from_rgb(24, 27, 33)
                    } else {
                        Color32::from_rgb(56, 62, 74)
                    };
                    let fill = if pressed {
                        theme::ACCENT
                    } else if hovered {
                        theme::mix(base, theme::BG_HOVER, 0.55)
                    } else {
                        base
                    };
                    // Natural keys occupy the full 72 px column. Black keys
                    // are narrower and flush with the grid-facing right edge.
                    let key_shape = if black {
                        let black_w = ROLL_KEY_W * 0.62;
                        Rect::from_min_max(
                            Pos2::new(rect.right() - black_w, y),
                            Pos2::new(rect.right(), y + ROLL_ROW_H),
                        )
                    } else {
                        key_rect
                    };
                    if black {
                        painter.rect_filled(key_rect, 0.0, theme::BG_INSET);
                    }
                    let radius = if black { 2.0 } else { 0.0 };
                    painter.rect_filled(key_shape, radius, fill);
                    let border = if pressed {
                        Stroke::new(1.0, theme::ACCENT_BRIGHT)
                    } else if hovered {
                        Stroke::new(1.0, theme::LINE_STRONG)
                    } else {
                        theme::HAIRLINE
                    };
                    painter.rect_stroke(key_shape, radius, border, StrokeKind::Inside);
                    let is_c = pitch.is_multiple_of(12);
                    let separator = if is_c {
                        Stroke::new(1.0, theme::GRID_BAR)
                    } else {
                        theme::HAIRLINE
                    };
                    painter
                        .line_segment([key_rect.left_bottom(), key_rect.right_bottom()], separator);
                    let color = if pressed {
                        theme::ACCENT_INK
                    } else if hovered || black || is_c {
                        theme::TEXT
                    } else {
                        theme::MUTED
                    };
                    painter.text(
                        key_shape.left_center() + Vec2::new(5.0, 0.0),
                        Align2::LEFT_CENTER,
                        note_name(pitch),
                        if is_c {
                            theme::semibold_font(12.0)
                        } else {
                            FontId::monospace(11.5)
                        },
                        color,
                    );
                }
                painter.line_segment(
                    [rect.right_top(), rect.right_bottom()],
                    Stroke::new(1.0, theme::LINE_STRONG),
                );

                // Click/drag audition with pressed feedback.
                if pointer_down {
                    if let Some(pitch) = hover_pitch
                        && self.audition_key != Some(pitch)
                    {
                        if let Some(old) = self.audition_key.take() {
                            let _ = self.live_tx.send(LiveEvent::NoteOff {
                                track_id,
                                pitch: old,
                            });
                        }
                        let _ = self.live_tx.send(LiveEvent::NoteOn {
                            track_id,
                            pitch,
                            velocity: 0.8,
                        });
                        self.audition_key = Some(pitch);
                    }
                } else if let Some(old) = self.audition_key.take() {
                    let _ = self.live_tx.send(LiveEvent::NoteOff {
                        track_id,
                        pitch: old,
                    });
                }
                if hover_pitch.is_some() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
            });
        self.roll_scroll.y = out.state.clamped_offset().y;
    }

    fn show_roll_ruler(&mut self, ui: &mut egui::Ui) {
        let ppb = self.roll_pixels_per_beat;
        let beats = self.arrange_beats();
        let width = beats as f32 * ppb;
        let scroll_x = self.roll_scroll.x;
        let out = egui::ScrollArea::horizontal()
            .id_salt("roll_ruler_scroll")
            .horizontal_scroll_offset(scroll_x)
            // Shrink vertically to the ruler content so the grid and
            // velocity lane below keep their height (see arrange ruler).
            .auto_shrink([false, true])
            .scroll_bar_visibility(egui::containers::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(width, RULER_H), Sense::click_and_drag());
                let painter = ui.painter();
                painter.rect_filled(rect, 0.0, theme::BG_PANEL);
                painter.line_segment([rect.left_bottom(), rect.right_bottom()], theme::HAIRLINE);
                for beat in 0..=beats as usize {
                    let x = rect.left() + beat as f32 * ppb;
                    if beat % 4 == 0 {
                        painter.line_segment(
                            [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
                            Stroke::new(1.0, theme::GRID_BAR),
                        );
                        painter.text(
                            Pos2::new(x + 4.0, rect.top() + 4.0),
                            Align2::LEFT_TOP,
                            format!("{}", beat / 4 + 1),
                            FontId::monospace(12.0),
                            theme::TEXT,
                        );
                    } else {
                        painter.line_segment(
                            [
                                Pos2::new(x, rect.bottom() - 5.0),
                                Pos2::new(x, rect.bottom()),
                            ],
                            Stroke::new(1.0, theme::GRID_BEAT),
                        );
                        if ppb >= 80.0 {
                            painter.text(
                                Pos2::new(x + 4.0, rect.top() + 15.0),
                                Align2::LEFT_TOP,
                                format!("{}", beat % 4 + 1),
                                FontId::monospace(9.5),
                                theme::FAINT,
                            );
                        }
                    }
                }
                if self.project.loop_enabled {
                    let lx0 = rect.left() + self.project.loop_start as f32 * ppb;
                    let lx1 = rect.left() + self.project.loop_end as f32 * ppb;
                    painter.rect_filled(
                        Rect::from_min_max(
                            Pos2::new(lx0, rect.top() + 2.0),
                            Pos2::new(lx1, rect.top() + 8.0),
                        ),
                        2.0,
                        theme::ACCENT_FILL,
                    );
                }
                let px = rect.left() + self.transport.position() as f32 * ppb;
                paint_roll_playhead(painter, rect, px);
                painter.add(Shape::convex_polygon(
                    vec![
                        Pos2::new(px - 5.0, rect.top()),
                        Pos2::new(px + 5.0, rect.top()),
                        Pos2::new(px, rect.top() + 7.0),
                    ],
                    theme::PLAYHEAD,
                    Stroke::new(1.0, theme::BG_INSET),
                ));
                // Click/drag seeks.
                if (response.clicked() || response.dragged())
                    && let Some(pos) = response.interact_pointer_pos()
                {
                    let beat = ((pos.x - rect.left()) / ppb).max(0.0) as f64;
                    self.request_transport_action(PendingTransport::Seek(beat));
                }
            });
        self.roll_scroll.x = out.state.clamped_offset().x;
    }

    fn show_roll_grid(&mut self, ui: &mut egui::Ui, track_id: TrackId) {
        let track = self.project.track(track_id).unwrap().clone();
        let ppb = self.roll_pixels_per_beat;
        let beats = self.arrange_beats();
        let low = self.roll_low;
        let snap = self.snap;
        let content = egui::vec2(beats as f32 * ppb, ROLL_ROWS as f32 * ROLL_ROW_H);
        let scroll = self.roll_scroll;
        let mut focused = false;
        let out = egui::ScrollArea::both()
            .id_salt("roll_grid_scroll")
            .vertical_scroll_offset(scroll.y)
            .horizontal_scroll_offset(scroll.x)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let (rect, response) = ui.allocate_exact_size(content, Sense::click_and_drag());
                focused = response.has_focus();
                let painter = ui.painter();
                painter.rect_filled(rect, 0.0, theme::BG_APP);

                // Quiet alternating bands plus darker black-key rows keep the
                // 20 px rows legible without competing with the notes.
                for row in 0..ROLL_ROWS {
                    let pitch = low + (ROLL_ROWS - 1 - row) as u8;
                    let y = rect.top() + row as f32 * ROLL_ROW_H;
                    let row_rect = Rect::from_min_max(
                        Pos2::new(rect.left(), y),
                        Pos2::new(rect.right(), y + ROLL_ROW_H),
                    );
                    if row % 2 == 1 {
                        painter.rect_filled(row_rect, 0.0, theme::GRID_ROW);
                    }
                    if is_black_key(pitch) {
                        painter.rect_filled(row_rect, 0.0, Color32::from_black_alpha(28));
                    }
                    // C rows are octave boundaries and get a stronger rule.
                    let separator = if pitch.is_multiple_of(12) {
                        Stroke::new(1.25, theme::GRID_BAR)
                    } else {
                        Stroke::new(0.75, theme::LINE)
                    };
                    painter
                        .line_segment([row_rect.left_bottom(), row_rect.right_bottom()], separator);
                }

                // Shared snap, beat, and bar references keep the roll aligned
                // with the other time-based editors. Loop paint follows so its
                // faint boundaries are not overwritten by bar lines.
                widgets::paint_time_grid(painter, rect, beats, ppb, snap);

                if self.project.loop_enabled {
                    let lx0 = rect.left() + self.project.loop_start as f32 * ppb;
                    let lx1 = rect.left() + self.project.loop_end as f32 * ppb;
                    painter.rect_filled(
                        Rect::from_min_max(
                            Pos2::new(lx0, rect.top()),
                            Pos2::new(lx1, rect.bottom()),
                        ),
                        0.0,
                        theme::LOOP_FILL,
                    );
                    painter.line_segment(
                        [Pos2::new(lx0, rect.top()), Pos2::new(lx0, rect.bottom())],
                        Stroke::new(2.0, theme::ACCENT),
                    );
                    painter.line_segment(
                        [Pos2::new(lx1, rect.top()), Pos2::new(lx1, rect.bottom())],
                        Stroke::new(2.0, theme::ACCENT),
                    );
                }

                // Notes keep a constant track identity color; velocity is
                // represented in the lane rather than encoded into this fill.
                for note in &track.notes {
                    let Some(note_rect) = roll_note_rect(rect, low, note, ppb) else {
                        continue;
                    };
                    let selected = self.note_is_selected(track.id, note.id);
                    let label = (note_rect.width() > 26.0).then(|| note_name(note.pitch));
                    widgets::paint_note(
                        painter,
                        note_rect,
                        theme::track_color(track.color),
                        selected,
                        label.as_deref(),
                        12.0,
                    );
                }

                let px = rect.left() + self.transport.position() as f32 * ppb;
                paint_roll_playhead(painter, rect, px);

                if let Some(marquee) = self.box_select {
                    let marquee_rect = roll_rect_from_points(marquee.origin, marquee.current);
                    painter.rect_filled(marquee_rect, 2.0, theme::SELECT_FILL_SOFT);
                    painter.rect_stroke(
                        marquee_rect,
                        2.0,
                        Stroke::new(1.5, theme::SELECT),
                        StrokeKind::Inside,
                    );
                    let count = self.selected_notes.len();
                    if count > 0 && marquee_rect.width() > 72.0 && marquee_rect.height() > 24.0 {
                        painter.text(
                            marquee_rect.left_top() + Vec2::new(6.0, 5.0),
                            Align2::LEFT_TOP,
                            format!("{count} selected"),
                            FontId::monospace(11.0),
                            theme::SELECT,
                        );
                    }
                }

                if track.notes.is_empty() {
                    let visible = rect.intersect(ui.clip_rect());
                    if visible.width() > 240.0 && visible.height() > 72.0 {
                        let center = visible.center();
                        painter.text(
                            center - Vec2::new(0.0, 10.0),
                            Align2::CENTER_CENTER,
                            "Double-click to add · drag empty space to box-select",
                            FontId::proportional(14.0),
                            theme::MUTED,
                        );
                        painter.text(
                            center + Vec2::new(0.0, 12.0),
                            Align2::CENTER_CENTER,
                            "or use + Note at the playhead · Delete removes a selection",
                            FontId::proportional(11.5),
                            theme::FAINT,
                        );
                    }
                }

                // ---- Interactions (all original gestures preserved) ----
                let pointer = response.interact_pointer_pos();
                let alt = ui.input(|input| input.modifiers.alt);
                let mut response = response;
                if let Some(pos) = pointer
                    && let Some((note, zone)) = roll_hit(&track, rect, low, ppb, pos, alt)
                {
                    ui.ctx().set_cursor_icon(match zone {
                        HitZone::Resize => CursorIcon::ResizeHorizontal,
                        HitZone::Body => CursorIcon::Grab,
                    });
                    let tip = format!(
                        "{} · start {:.2} · len {:.2} · vel {:.0}%\nDrag: move · right edge/Alt-drag: resize · Delete: remove\nDrag empty grid: box select",
                        note_name(note.pitch),
                        note.start,
                        note.duration,
                        note.velocity * 100.0
                    );
                    response = response.on_hover_ui_at_pointer(|ui| {
                        ui.label(RichText::new(tip).size(12.0));
                    });
                }

                if response.secondary_clicked()
                    && let Some(pos) = pointer
                    && let Some((note, _)) = roll_hit(&track, rect, low, ppb, pos, false)
                {
                    self.delete_note(track.id, note.id);
                }

                if response.drag_started()
                    && let Some(pos) = ui.input(|input| input.pointer.press_origin())
                {
                    if let Some((note, zone)) = roll_hit(&track, rect, low, ppb, pos, alt) {
                            self.box_select = None;
                            let selected_ids = self.selected_note_ids();
                            let group = if zone == HitZone::Body
                                && selected_ids.len() > 1
                                && selected_ids.contains(&(track.id, note.id))
                            {
                                selected_ids
                                    .into_iter()
                                    .filter(|(group_track, _)| *group_track == track.id)
                                    .filter_map(|(group_track, group_note)| {
                                        self.project
                                            .note(group_track, group_note)
                                            .copied()
                                            .map(|original| (group_track, group_note, original))
                                    })
                                    .collect()
                            } else {
                                self.select_note(track.id, note.id);
                                vec![(track.id, note.id, note)]
                            };
                            self.selected_track = Some(track.id);
                            self.selected_note = Some((track.id, note.id));
                            self.roll_audition_pitch = Some(note.pitch);
                            self.audition_note(track.id, note.pitch, note.velocity);
                            self.checkpoint();
                            self.note_drag = Some(NoteDrag {
                                track_id: track.id,
                                note_id: note.id,
                                origin: pos,
                                original: note,
                                mode: match zone {
                                    HitZone::Body => DragMode::Move,
                                    HitZone::Resize => DragMode::Resize,
                                },
                                group: (zone == HitZone::Body).then_some(group),
                            });
                        } else {
                            self.clear_note_selection();
                            self.box_select = Some(BoxSelect {
                                origin: pos,
                                current: pos,
                            });
                        }
                }
                if response.dragged() && let Some(pos) = pointer {
                    if let Some(drag) = self.note_drag.clone() {
                        let delta = (pos.x - drag.origin.x) as f64 / f64::from(ppb);
                        let delta = snap_round(delta, snap);
                        let previous_audition_pitch = self.roll_audition_pitch;
                        let mut pitch_audition = None;
                        match drag.mode {
                            DragMode::Move => {
                                let rows = ((pos.y - drag.origin.y) / ROLL_ROW_H).round() as i32;
                                if let Some(group) = drag.group.clone() {
                                    for (group_track, group_note, original) in group {
                                        if let Some(note) =
                                            self.project.note_mut(group_track, group_note)
                                        {
                                            note.start = snap_round(
                                                original.start + delta,
                                                snap,
                                            )
                                            .max(0.0);
                                            note.pitch = (i32::from(original.pitch) - rows)
                                                .clamp(0, 127) as u8;
                                        }
                                    }
                                } else if let Some(note) =
                                    self.project.note_mut(drag.track_id, drag.note_id)
                                {
                                    note.start =
                                        snap_round(drag.original.start + delta, snap).max(0.0);
                                    note.pitch =
                                        (i32::from(drag.original.pitch) - rows).clamp(0, 127) as u8;
                                }
                                let new_pitch =
                                    (i32::from(drag.original.pitch) - rows).clamp(0, 127) as u8;
                                if previous_audition_pitch != Some(new_pitch) {
                                    let velocity = self
                                        .project
                                        .note(drag.track_id, drag.note_id)
                                        .map(|note| note.velocity)
                                        .unwrap_or(drag.original.velocity);
                                    pitch_audition = Some((new_pitch, velocity));
                                }
                            }
                            DragMode::Resize => {
                                if let Some(note) =
                                    self.project.note_mut(drag.track_id, drag.note_id)
                                {
                                    note.duration = snap_round(
                                        drag.original.duration + delta,
                                        snap,
                                    )
                                    .max(snap)
                                    .max(0.0625);
                                }
                            }
                        }
                        if let Some((pitch, velocity)) = pitch_audition {
                            self.roll_audition_pitch = Some(pitch);
                            self.audition_note(drag.track_id, pitch, velocity);
                        }
                    } else if let Some(mut marquee) = self.box_select {
                        marquee.current = pos;
                        let selection = roll_notes_in_rect(
                            &track,
                            rect,
                            low,
                            ppb,
                            roll_rect_from_points(marquee.origin, marquee.current),
                        );
                        self.select_notes(selection);
                        self.box_select = Some(marquee);
                    }
                }
                if response.drag_stopped() {
                    self.note_drag = None;
                    self.roll_audition_pitch = None;
                    if self.box_select.take().is_some() {
                        let count = self.selected_notes.len();
                        self.status = if count == 0 {
                            "Box selection empty — double-click to add a note".into()
                        } else {
                            format!(
                                "{} note{} selected — drag to move · Delete to remove",
                                count,
                                if count == 1 { "" } else { "s" }
                            )
                        };
                    }
                }

                if response.double_clicked() {
                    if let Some(pos) = pointer
                        && roll_drawn_hit(&track, rect, low, ppb, pos).is_none()
                        && let Some(pitch) = roll_pitch_at(rect, low, pos)
                    {
                        let beat = ((pos.x - rect.left()) / ppb).max(0.0) as f64;
                        let start = snap_floor(beat, snap);
                        if let Some(note_id) =
                            self.add_note(track.id, start, snap.max(0.0625), pitch, 0.8)
                        {
                            self.request_roll_reveal(track.id, note_id);
                            self.audition_note(track.id, pitch, 0.8);
                        }
                    }
                } else if response.clicked()
                    && let Some(pos) = pointer
                {
                    if let Some((note, _)) = roll_hit(&track, rect, low, ppb, pos, false) {
                        self.select_note(track.id, note.id);
                        self.audition_note(track.id, note.pitch, note.velocity);
                    } else {
                        self.clear_note_selection();
                    }
                    response.request_focus();
                }

                // Live, local feedback makes pitch/time edits understandable
                // without requiring the user to look at the status bar.
                if let Some(drag) = self.note_drag.clone()
                    && drag.track_id == track.id
                    && let Some(note) = self.project.note(drag.track_id, drag.note_id)
                    && let Some(pointer) = pointer
                {
                    let text = format!(
                        "{} · start {:.2} · len {:.2}{}",
                        note_name(note.pitch),
                        note.start,
                        note.duration,
                        if self.selected_notes.len() > 1 {
                            " · primary"
                        } else {
                            ""
                        }
                    );
                    let font = FontId::monospace(11.5);
                    let galley = painter.layout_no_wrap(text.clone(), font.clone(), theme::TEXT);
                    let size = galley.size() + Vec2::new(12.0, 8.0);
                    let x = (pointer.x + 14.0)
                        .clamp(rect.left() + 4.0, (rect.right() - size.x - 4.0).max(rect.left() + 4.0));
                    let y = (pointer.y + 14.0)
                        .clamp(rect.top() + 4.0, (rect.bottom() - size.y - 4.0).max(rect.top() + 4.0));
                    let bubble = Rect::from_min_size(Pos2::new(x, y), size);
                    painter.rect_filled(bubble, 4.0, theme::BG_INSET);
                    painter.rect_stroke(
                        bubble,
                        4.0,
                        Stroke::new(1.0, theme::SELECT),
                        StrokeKind::Inside,
                    );
                    painter.text(
                        bubble.left_top() + Vec2::new(6.0, 4.0),
                        Align2::LEFT_TOP,
                        text,
                        font,
                        theme::TEXT,
                    );
                }
            });
        let offset = out.state.clamped_offset();
        self.roll_scroll.x = offset.x;
        self.roll_scroll.y = offset.y;
        if focused {
            ui.painter().rect_stroke(
                out.inner_rect,
                0.0,
                Stroke::new(2.0, theme::SELECT),
                StrokeKind::Inside,
            );
        }
    }

    fn show_velocity_lane(&mut self, ui: &mut egui::Ui, track_id: TrackId, lane_h: f32) {
        let track = self.project.track(track_id).unwrap().clone();
        let ppb = self.roll_pixels_per_beat;
        let beats = self.arrange_beats();
        let width = beats as f32 * ppb;
        let scroll_x = self.roll_scroll.x;
        let selected_note = match self.selected_note {
            Some((sel_track, sel_note)) if sel_track == track_id => {
                self.project.note(sel_track, sel_note).copied()
            }
            _ => None,
        };
        let out = egui::ScrollArea::horizontal()
            .id_salt("roll_velocity_scroll")
            .horizontal_scroll_offset(scroll_x)
            .scroll_bar_visibility(egui::containers::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(width, lane_h), Sense::click_and_drag());
                // Content geometry stays unchanged; this is only for painted
                // labels that should remain readable during horizontal scroll.
                let visible = rect.intersect(ui.clip_rect());
                let painter = ui.painter();
                painter.rect_filled(rect, 0.0, theme::BG_INSET);
                painter.line_segment([rect.left_top(), rect.right_top()], theme::HAIRLINE);
                let base_y = rect.bottom() - 4.0;
                let max_h = lane_h - 10.0;

                // Bar and beat references stay below the loop paint and bars.
                widgets::paint_time_grid(painter, rect, beats, ppb, 1.0);

                if self.project.loop_enabled {
                    let lx0 = rect.left() + self.project.loop_start as f32 * ppb;
                    let lx1 = rect.left() + self.project.loop_end as f32 * ppb;
                    painter.rect_filled(
                        Rect::from_min_max(
                            Pos2::new(lx0, rect.top()),
                            Pos2::new(lx1, rect.bottom()),
                        ),
                        0.0,
                        theme::LOOP_FILL,
                    );
                    painter.line_segment(
                        [Pos2::new(lx0, rect.top()), Pos2::new(lx0, rect.bottom())],
                        Stroke::new(2.0, theme::ACCENT),
                    );
                    painter.line_segment(
                        [Pos2::new(lx1, rect.top()), Pos2::new(lx1, rect.bottom())],
                        Stroke::new(2.0, theme::ACCENT),
                    );
                }

                // Velocity references use the same geometry as the bars and
                // never alter the lane's click/drag hit rectangles.
                let guides = [(0.0_f32, "0%"), (0.5_f32, "50%"), (1.0_f32, "100%")];
                for &(fraction, _) in &guides {
                    let y = base_y - fraction * max_h;
                    painter.line_segment(
                        [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
                        Stroke::new(
                            1.0,
                            if fraction == 0.5 {
                                theme::GRID_SUB
                            } else {
                                theme::GRID_BEAT
                            },
                        ),
                    );
                }
                let track_color = theme::track_color(track.color);
                let quiet_color = theme::mix(track_color, theme::BG_INSET, 0.48);
                for note in &track.notes {
                    // Onset stems leave the note's duration visible in the
                    // grid and give simultaneous chord tones separate lanes.
                    let bar = velocity_note_rect(rect, &track, note, ppb, base_y, max_h);
                    let selected = self.note_is_selected(track.id, note.id);
                    painter.rect_filled(bar, 2.0, if selected { track_color } else { quiet_color });
                    if selected {
                        painter.rect_stroke(
                            bar,
                            2.0,
                            Stroke::new(1.5, theme::SELECT),
                            StrokeKind::Inside,
                        );
                    }
                }
                let px = rect.left() + self.transport.position() as f32 * ppb;
                paint_roll_playhead(painter, rect, px);

                // Numeric context for the selected velocity, painted rather
                // than widget-based so it cannot steal lane gestures.
                if let Some(note) = selected_note {
                    let text = format!("{} · {:.0}%", note_name(note.pitch), note.velocity * 100.0);
                    let font = FontId::monospace(10.0);
                    let galley = painter.layout_no_wrap(text.clone(), font.clone(), theme::TEXT);
                    let label_x =
                        (visible.right() - galley.size().x - 12.0).max(visible.left() + 4.0);
                    let label_rect = Rect::from_min_size(
                        Pos2::new(label_x, rect.top() + 3.0),
                        galley.size() + Vec2::new(8.0, 4.0),
                    );
                    painter.rect_filled(label_rect, 2.0, Color32::from_black_alpha(170));
                    painter.text(
                        label_rect.left_top() + Vec2::new(4.0, 2.0),
                        Align2::LEFT_TOP,
                        text,
                        font,
                        theme::TEXT,
                    );
                }

                let pointer = response.interact_pointer_pos();
                let selected_ids = self.selected_note_ids();
                let hit_note = |pos: Pos2| -> Option<Note> {
                    let mut best: Option<(f32, bool, usize, Note)> = None;
                    for (index, note) in track.notes.iter().enumerate() {
                        let drawn = velocity_note_rect(rect, &track, note, ppb, base_y, max_h);
                        let hit = Rect::from_min_max(
                            Pos2::new(drawn.left() - 4.0, rect.top()),
                            Pos2::new(drawn.right() + 4.0, rect.bottom()),
                        );
                        if !hit.contains(pos) {
                            continue;
                        }
                        let distance = (pos.x - drawn.center().x).abs();
                        let selected = selected_ids.contains(&(track.id, note.id));
                        let better = best.as_ref().is_none_or(
                            |(best_distance, best_selected, best_index, _)| {
                                distance < *best_distance
                                    || (distance == *best_distance
                                        && ((selected && !*best_selected)
                                            || (selected == *best_selected && index > *best_index)))
                            },
                        );
                        if better {
                            best = Some((distance, selected, index, *note));
                        }
                    }
                    best.map(|(_, _, _, note)| note)
                };
                if response.drag_started()
                    && let Some(pos) = ui.input(|input| input.pointer.press_origin())
                    && let Some(note) = hit_note(pos)
                {
                    self.select_note(track.id, note.id);
                    self.velocity_drag = Some((track.id, note.id));
                    self.checkpoint();
                    let velocity = ((base_y - pos.y) / max_h).clamp(0.01, 1.0);
                    if let Some(edit) = self.project.note_mut(track.id, note.id) {
                        edit.velocity = velocity;
                    }
                    self.audition_note(track.id, note.pitch, velocity);
                }
                if response.dragged()
                    && let (Some((tid, nid)), Some(pos)) = (self.velocity_drag, pointer)
                {
                    let velocity = ((base_y - pos.y) / max_h).clamp(0.01, 1.0);
                    if let Some(edit) = self.project.note_mut(tid, nid) {
                        edit.velocity = velocity;
                    }
                }
                if response.drag_stopped() {
                    self.velocity_drag = None;
                }
                if response.clicked()
                    && let Some(pos) = pointer
                    && let Some(note) = hit_note(pos)
                {
                    self.select_note(track.id, note.id);
                    self.audition_note(track.id, note.pitch, note.velocity);
                }
            });
        self.roll_scroll.x = out.state.clamped_offset().x;
    }
}

// ---------------------------------------------------------------------------
// Piano-roll geometry and shared paint routines
// ---------------------------------------------------------------------------

/// Velocity is an onset property, not a duration bar. Simultaneous notes get
/// adjacent stems so a chord remains individually visible and editable.
fn velocity_note_rect(
    rect: Rect,
    track: &Track,
    note: &Note,
    ppb: f32,
    base_y: f32,
    max_h: f32,
) -> Rect {
    let mut chord_index = 0_usize;
    let mut chord_len = 0_usize;
    for candidate in &track.notes {
        if (candidate.start - note.start).abs() <= 0.000_001 {
            if candidate.id == note.id {
                chord_index = chord_len;
            }
            chord_len += 1;
        }
    }
    let stem_w = (ppb * 0.08).clamp(3.0, 7.0);
    let spacing = stem_w + 2.0;
    let offset = (chord_index as f32 - (chord_len.max(1) as f32 - 1.0) * 0.5) * spacing;
    let x = rect.left() + note.start as f32 * ppb + offset;
    let h = (note.velocity * max_h).max(2.0);
    Rect::from_min_max(
        Pos2::new(x - stem_w * 0.5, base_y - h),
        Pos2::new(x + stem_w * 0.5, base_y),
    )
}

/// Bright transport position with a dark keyline so it remains readable over
/// both note fills and the grid.
fn paint_roll_playhead(painter: &egui::Painter, rect: Rect, x: f32) {
    let endpoints = [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())];
    painter.line_segment(endpoints, Stroke::new(4.0, theme::BG_INSET));
    painter.line_segment(endpoints, Stroke::new(2.0, theme::PLAYHEAD));
}

fn roll_note_rect(grid: Rect, low: u8, note: &Note, ppb: f32) -> Option<Rect> {
    if note.pitch < low || note.pitch >= low.saturating_add(ROLL_ROWS as u8) {
        return None;
    }
    let row = usize::from(low.saturating_add(ROLL_ROWS as u8 - 1) - note.pitch);
    let y = grid.top() + row as f32 * ROLL_ROW_H;
    Some(Rect::from_min_size(
        Pos2::new(grid.left() + note.start as f32 * ppb, y + 2.0),
        Vec2::new((note.duration as f32 * ppb).max(4.0), ROLL_ROW_H - 4.0),
    ))
}

fn roll_rect_from_points(a: Pos2, b: Pos2) -> Rect {
    Rect::from_min_max(
        Pos2::new(a.x.min(b.x), a.y.min(b.y)),
        Pos2::new(a.x.max(b.x), a.y.max(b.y)),
    )
}

/// Select notes by their drawn geometry, not by the expanded hit targets.
/// This keeps dense chords and short notes predictable during a marquee drag.
fn roll_notes_in_rect(
    track: &Track,
    grid: Rect,
    low: u8,
    ppb: f32,
    selection: Rect,
) -> BTreeSet<(TrackId, NoteId)> {
    track
        .notes
        .iter()
        .filter(|note| {
            roll_note_rect(grid, low, note, ppb)
                .is_some_and(|note_rect| note_rect.intersects(selection))
        })
        .map(|note| (track.id, note.id))
        .collect()
}

/// Hit test notes by nearest drawn geometry. Editing uses an expanded target
/// (at least 24 px wide, full row height), while creation can request the
/// unexpanded form so a dense short note never blocks empty-space double-click.
/// Later paint order wins an exact tie; actual drawn rectangles beat expanded-
/// only targets before distance is considered.
fn roll_hit_impl(
    track: &Track,
    grid: Rect,
    low: u8,
    ppb: f32,
    pointer: Pos2,
    alt: bool,
    expanded: bool,
) -> Option<(Note, HitZone)> {
    let mut best: Option<(f32, usize, Note, HitZone)> = None;
    for (index, note) in track.notes.iter().enumerate() {
        let Some(drawn) = roll_note_rect(grid, low, note, ppb) else {
            continue;
        };
        let hit = if expanded {
            let expand_x = ((24.0 - drawn.width()) / 2.0).max(0.0);
            Rect::from_min_max(
                Pos2::new(drawn.left() - expand_x, drawn.top() - 2.0),
                Pos2::new(drawn.right() + expand_x, drawn.top() - 2.0 + ROLL_ROW_H),
            )
        } else {
            drawn
        };
        if !hit.contains(pointer) {
            continue;
        }
        let center = drawn.center();
        let distance = (pointer.x - center.x).powi(2) + (pointer.y - center.y).powi(2);
        let distance = if drawn.contains(pointer) {
            distance
        } else {
            distance + 1_000_000.0
        };
        let edge = !alt && drawn.width() >= 16.0 && pointer.x >= drawn.right() - 6.0;
        let zone = if alt || edge {
            HitZone::Resize
        } else {
            HitZone::Body
        };
        let better = best
            .as_ref()
            .is_none_or(|(best_distance, best_index, _, _)| {
                distance < *best_distance || (distance == *best_distance && index > *best_index)
            });
        if better {
            best = Some((distance, index, *note, zone));
        }
    }
    best.map(|(_, _, note, zone)| (note, zone))
}

fn roll_hit(
    track: &Track,
    grid: Rect,
    low: u8,
    ppb: f32,
    pointer: Pos2,
    alt: bool,
) -> Option<(Note, HitZone)> {
    roll_hit_impl(track, grid, low, ppb, pointer, alt, true)
}

fn roll_drawn_hit(track: &Track, grid: Rect, low: u8, ppb: f32, pointer: Pos2) -> Option<Note> {
    roll_hit_impl(track, grid, low, ppb, pointer, false, false).map(|(note, _)| note)
}

fn roll_pitch_at(grid: Rect, low: u8, pointer: Pos2) -> Option<u8> {
    if pointer.y < grid.top() || pointer.y >= grid.bottom() {
        return None;
    }
    let row = ((pointer.y - grid.top()) / ROLL_ROW_H).floor() as usize;
    if row >= ROLL_ROWS {
        return None;
    }
    Some(low + (ROLL_ROWS - 1 - row) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roll_marquee_normalizes_reverse_drag_and_uses_drawn_geometry() {
        let track = Track {
            id: 7,
            notes: vec![
                Note {
                    id: 1,
                    start: 1.0,
                    duration: 1.0,
                    pitch: 60,
                    velocity: 0.8,
                },
                Note {
                    id: 2,
                    start: 2.0,
                    duration: 1.0,
                    pitch: 62,
                    velocity: 0.8,
                },
                Note {
                    id: 3,
                    start: 1.0,
                    duration: 1.0,
                    pitch: 10,
                    velocity: 0.8,
                },
            ],
            ..Track::default()
        };
        let grid = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(1_000.0, 1_000.0));
        let first = roll_note_rect(grid, 36, &track.notes[0], 110.0).unwrap();
        let second = roll_note_rect(grid, 36, &track.notes[1], 110.0).unwrap();
        let selection = roll_rect_from_points(
            Pos2::new(second.right() + 20.0, first.bottom() + 20.0),
            Pos2::new(first.left() - 20.0, second.top() - 20.0),
        );
        let selected = roll_notes_in_rect(&track, grid, 36, 110.0, selection);
        assert_eq!(selected.len(), 2);
        assert!(selected.contains(&(7, 1)));
        assert!(selected.contains(&(7, 2)));
        assert!(!selected.contains(&(7, 3)));
    }

    #[test]
    fn dense_short_notes_use_nearest_geometry_and_do_not_block_creation() {
        let track = Track {
            id: 7,
            notes: vec![
                Note {
                    id: 1,
                    start: 0.0,
                    duration: 0.0625,
                    pitch: 60,
                    velocity: 0.8,
                },
                Note {
                    id: 2,
                    start: 0.0625,
                    duration: 0.0625,
                    pitch: 60,
                    velocity: 0.8,
                },
            ],
            ..Track::default()
        };
        let grid = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(500.0, 1_000.0));
        let ppb = 45.0;
        let first = roll_note_rect(grid, 36, &track.notes[0], ppb).unwrap();
        let second = roll_note_rect(grid, 36, &track.notes[1], ppb).unwrap();
        assert!((second.left() - first.left() - 2.8125).abs() < 1e-4);

        // This point is inside both drawn rectangles; the second note's
        // center is nearer, so reverse iteration must not steal the hit.
        let overlap_x = (first.right().min(second.right()) + first.left().max(second.left())) / 2.0;
        let pointer = Pos2::new(overlap_x, first.center().y);
        let (hit, _) = roll_hit(&track, grid, 36, ppb, pointer, false).unwrap();
        assert_eq!(hit.id, 2);

        // Expanded editing targets may overlap empty space, but double-click
        // creation looks only at actual drawn geometry.
        let expanded_only = Pos2::new(first.left() - 5.0, first.center().y);
        assert!(roll_drawn_hit(&track, grid, 36, ppb, expanded_only).is_none());
        assert!(roll_hit(&track, grid, 36, ppb, expanded_only, false).is_some());
    }

    #[test]
    fn velocity_chord_tones_have_separate_onset_stems() {
        let track = Track {
            id: 7,
            notes: vec![
                Note {
                    id: 1,
                    start: 2.0,
                    duration: 0.0625,
                    pitch: 60,
                    velocity: 0.4,
                },
                Note {
                    id: 2,
                    start: 2.0,
                    duration: 1.0,
                    pitch: 64,
                    velocity: 0.7,
                },
                Note {
                    id: 3,
                    start: 2.0,
                    duration: 4.0,
                    pitch: 67,
                    velocity: 1.0,
                },
            ],
            ..Track::default()
        };
        let lane = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(500.0, 56.0));
        let rects: Vec<Rect> = track
            .notes
            .iter()
            .map(|note| velocity_note_rect(lane, &track, note, 45.0, 52.0, 46.0))
            .collect();
        for pair in rects.windows(2) {
            assert!(pair[0].right() < pair[1].left(), "chord stems overlap");
        }
        assert!((rects[0].width() - rects[1].width()).abs() < 1e-4);
        assert!((rects[1].width() - rects[2].width()).abs() < 1e-4);
    }
}
