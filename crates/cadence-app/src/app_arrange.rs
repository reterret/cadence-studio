//! Arrange workspace: toolbar, frozen ruler, track headers pixel-aligned
//! with lanes, and the editor dock strip. Headers and lanes share one
//! vertical scroll offset and one row height so they stay aligned.

use super::widgets;
use super::*;
use crate::theme;
use cadence_core::{Note, NoteId, Project, Track, TrackId, note_name};
use eframe::egui::{
    self, Align, Align2, Color32, CursorIcon, FontId, Layout, Pos2, Rect, RichText, Sense, Shape,
    Stroke, StrokeKind, Vec2,
};
use std::collections::BTreeSet;

impl CadenceApp {
    pub(crate) fn show_arrange(&mut self, ui: &mut egui::Ui) {
        let row_h = self.track_row_height(ui.ctx());
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.spacing_mut().item_spacing.x = 0.0;

            // Toolbar (fixed 38 px).
            let width = ui.available_width();
            widgets::region(
                ui,
                "arrange_toolbar",
                egui::vec2(width, TOOLBAR_H),
                Layout::left_to_right(Align::Center),
                |ui| {
                    let rect = ui.max_rect();
                    ui.painter().rect_filled(rect, 0.0, theme::BG_PANEL);
                    ui.painter()
                        .line_segment([rect.left_bottom(), rect.right_bottom()], theme::HAIRLINE);
                    ui.spacing_mut().item_spacing.x = 10.0;
                    ui.add_space(12.0);
                    ui.label(theme::panel_title("Arrange"));
                    widgets::vsep(ui);
                    // Short contextual hint; the full gesture reference stays
                    // one hover away instead of permanently filling the bar.
                    let hint = if self.selected_note.is_some() {
                        "Drag to move · Alt-drag to resize · Delete to remove"
                    } else {
                        "Double-click to add · drag empty space to box-select"
                    };
                    ui.label(RichText::new(hint).size(11.5).color(theme::FAINT)).on_hover_text(
                        "Double-click lane: add · drag: move · right edge or Alt-drag: resize · right-click: delete · ruler: seek / loop handles",
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(12.0);
                        ui.label(theme::readout_text(
                            format!("{:.0}", self.arrange_pixels_per_beat),
                            11.0,
                            theme::MUTED,
                        ))
                        .on_hover_text("Horizontal zoom — pixels per beat");
                        ui.spacing_mut().slider_width = 90.0;
                        widgets::slider(
                            ui,
                            "arrange_zoom_slider",
                            &mut self.arrange_pixels_per_beat,
                            MIN_PIXELS_PER_BEAT..=MAX_PIXELS_PER_BEAT,
                            90.0,
                        )
                        .on_hover_text(
                            "Horizontal zoom · Ctrl+scroll over the timeline to zoom at the pointer",
                        );
                        ui.label(theme::section_text("Zoom"));
                        widgets::vsep(ui);
                        ui.label(theme::readout_text("C2–C6", 11.0, theme::FAINT))
                            .on_hover_text("Arrangement pitch range (MIDI 36–84); lines mark C notes");
                        widgets::vsep(ui);
                        egui::ComboBox::from_id_salt("arrange_snap")
                            .selected_text(snap_label(self.snap))
                            .width(74.0)
                            .show_ui(ui, |ui| {
                                for (value, label) in SNAP_VALUES {
                                    ui.selectable_value(&mut self.snap, value, label);
                                }
                            });
                        ui.label(theme::section_text("Snap"));
                    });
                    widgets::fill(ui);
                },
            );

            // Main row: headers | splitter | ruler + lanes.
            ui.push_id("arrange_main_row", |ui| {
                // NOTE: `Ui::horizontal` clamps the child max_rect to
                // `interact_size.y` (24 px); `horizontal_top` keeps the full
                // available height so columns/scroll areas size correctly.
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let col_h = ui.available_height();
                    let header_w = self.header_width;
                    widgets::region(
                        ui,
                        "arrange_headers_column",
                        egui::vec2(header_w, col_h),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            self.show_track_corner(ui);
                            self.show_track_headers(ui, row_h);
                            widgets::fill(ui);
                        },
                    );
                    widgets::vsplitter(ui, &mut self.header_width, 208.0, 320.0);
                    let right_w = ui.available_width();
                    let right_h = ui.available_height();
                    widgets::region(
                        ui,
                        "arrange_right_column",
                        egui::vec2(right_w, right_h),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            if self.project.tracks.is_empty() {
                                ui.vertical_centered(|ui| {
                                    ui.label(
                                        RichText::new(
                                            "No tracks yet — use + Track above the track headers to create one.",
                                        )
                                        .size(12.5)
                                        .color(theme::FAINT),
                                    );
                                });
                            } else {
                                // One zoom path for the ruler and lanes: Ctrl+scroll
                                // forward zooms in, backward zooms out, anchored at
                                // the pointer. Plain wheel scrolling is untouched.
                                let beats = self.arrange_beats();
                                apply_timeline_zoom(
                                    ui,
                                    &mut self.arrange_pixels_per_beat,
                                    &mut self.arrange_scroll.x,
                                    beats,
                                );
                                self.show_arrange_ruler(ui);
                                self.show_arrange_lanes(ui, row_h);
                            }
                            widgets::fill(ui);
                        },
                    );
                });
            });
            widgets::fill(ui);
        });
    }

    fn show_track_corner(&mut self, ui: &mut egui::Ui) {
        let width = ui.available_width();
        widgets::region(
            ui,
            "track_corner",
            egui::vec2(width, RULER_H),
            Layout::left_to_right(Align::Center),
            |ui| {
                let rect = ui.max_rect();
                ui.painter().rect_filled(rect, 0.0, theme::BG_PANEL);
                ui.painter()
                    .line_segment([rect.left_bottom(), rect.right_bottom()], theme::HAIRLINE);
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.add_space(12.0);
                ui.label(theme::section_text("Tracks"));
                ui.label(theme::readout_text(
                    format!("{}", self.project.tracks.len()),
                    11.0,
                    theme::FAINT,
                ));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(8.0);
                    if widgets::tool_button(
                        ui,
                        "+ Track",
                        "Open the instrument library (Ctrl/Cmd+L) and add a factory or custom instrument",
                    )
                    .clicked()
                    {
                        self.open_library(LibraryMode::AddTrack);
                    }
                });
                widgets::fill(ui);
            },
        );
    }

    fn show_track_headers(&mut self, ui: &mut egui::Ui, row_h: f32) {
        let scroll = self.arrange_scroll.y;
        let out = egui::ScrollArea::vertical()
            .id_salt("track_headers_scroll")
            // The lanes own the single visible vertical bar; this frozen
            // follower keeps the same offset without a duplicate control.
            .scroll_bar_visibility(egui::containers::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .vertical_scroll_offset(scroll)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let mut remove = None;
                let mut confirm = None;
                for index in 0..self.project.tracks.len() {
                    let track = self.project.tracks[index].clone();
                    if self.show_track_header_row(ui, &track, index, row_h) == HeaderAction::Remove
                    {
                        if track.notes.is_empty() {
                            remove = Some(track.id);
                        } else {
                            confirm = Some(track.id);
                        }
                    }
                }
                if let Some(id) = remove {
                    self.remove_track(id);
                }
                if let Some(id) = confirm {
                    self.confirm_delete = Some(id);
                }
            });
        self.arrange_scroll.y = out.state.clamped_offset().y;

        // End-of-tracks band below the last header row, mirroring the lanes
        // band. Painted outside the scroll content so both columns keep
        // identical content heights and stay pixel-aligned while scrolling.
        // This column never scrolls horizontally, so it carries the label.
        if !self.project.tracks.is_empty() {
            let view = out.inner_rect;
            let content_bottom = (view.top() + out.content_size.y - out.state.unclamped_offset().y)
                .clamp(view.top(), view.bottom());
            if content_bottom < view.bottom() - 1.0 {
                let band =
                    Rect::from_min_max(Pos2::new(view.left(), content_bottom), view.right_bottom());
                let painter = ui.painter();
                painter.rect_filled(band, 0.0, theme::GRID_ROW);
                if band.height() >= 20.0 {
                    painter.text(
                        Pos2::new(band.left() + 10.0, band.top() + 11.0),
                        Align2::LEFT_CENTER,
                        "End of tracks",
                        FontId::proportional(11.0),
                        theme::FAINT,
                    );
                }
            }
        }
    }

    /// One fixed-height track header row, pixel-aligned with its arrange
    /// lane. Wrapped in a per-track ID scope so repeated rows never clash.
    fn show_track_header_row(
        &mut self,
        ui: &mut egui::Ui,
        track: &Track,
        index: usize,
        row_h: f32,
    ) -> HeaderAction {
        ui.push_id(("track_header", track.id), |ui| {
            self.show_track_header_row_inner(ui, track, index, row_h)
        })
        .inner
    }

    /// The row allocates first (click selects the whole row), paints, then
    /// hosts its controls in a child UI so inner widgets keep priority.
    fn show_track_header_row_inner(
        &mut self,
        ui: &mut egui::Ui,
        track: &Track,
        index: usize,
        row_h: f32,
    ) -> HeaderAction {
        let track_id = track.id;
        let selected = self.selected_track == Some(track_id);
        let color = theme::track_color(track.color);
        let meter_state = self
            .track_meters
            .get(&track_id)
            .copied()
            .unwrap_or_default();
        let meter_clipped = meter_state
            .channels
            .iter()
            .any(|channel| channel.clip_latched);
        let width = ui.available_width();
        let (row_rect, row_response) =
            ui.allocate_exact_size(egui::vec2(width, row_h), Sense::click());

        let painter = ui.painter();
        let base_color = if index.is_multiple_of(2) {
            theme::BG_PANEL
        } else {
            theme::BG_APP
        };
        let base = theme::tint(base_color, color, if selected { 0.08 } else { 0.045 });
        painter.rect_filled(row_rect, 0.0, base);
        if selected {
            // Quiet selection: subtle tint plus the color strip below — no
            // heavy bright rectangle around the whole row.
            painter.rect_filled(row_rect, 0.0, theme::SELECT_FILL_SOFT);
        } else if row_response.hovered() {
            painter.rect_filled(row_rect, 0.0, Color32::from_white_alpha(6));
        }
        painter.line_segment(
            [row_rect.left_bottom(), row_rect.right_bottom()],
            theme::HAIRLINE,
        );
        let strip = Rect::from_min_max(
            row_rect.left_top(),
            Pos2::new(row_rect.left() + 4.0, row_rect.bottom()),
        );
        painter.rect_filled(
            strip,
            0.0,
            if selected {
                color
            } else {
                color.gamma_multiply(0.55)
            },
        );

        // Row budgets (including 1 px item spacing) never overflow the row:
        // compact 2+20+1+14+1+24+2 = 64, regular 4+20+1+15+1+26+4 = 71 <= 72.
        // M/S and volume controls get 24 px on 64 px rows, 26 px on 72 px rows.
        let compact = row_h < 68.0;
        let pad_v = if compact { 2.0 } else { 4.0 };
        let name_h = 20.0;
        let inst_h = if compact { 14.0 } else { 15.0 };
        let ctrl_h = if compact { 24.0 } else { 26.0 };
        let content_rect = Rect::from_min_max(
            Pos2::new(row_rect.left() + 10.0, row_rect.top() + pad_v),
            Pos2::new(row_rect.right() - 6.0, row_rect.bottom() - pad_v),
        );
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(content_rect)
                .layout(Layout::top_down(Align::LEFT)),
        );
        child.spacing_mut().item_spacing.y = 1.0;

        let mut action = HeaderAction::None;

        // Name row: editable name + delete.
        let name_w = child.available_width();
        widgets::region(
            &mut child,
            "hdr_name",
            egui::vec2(name_w, name_h),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                // Frameless at rest: transparent well and no resting border,
                // while egui's widget-state styling still paints the hover
                // (strong hairline) and focus (selection color) strokes.
                // Scoped to this region's child Ui (clone-on-write style).
                ui.visuals_mut().text_edit_bg_color = Some(Color32::TRANSPARENT);
                ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
                // Fit the 20 px name row instead of the 28 px default floor,
                // with tight padding so the name reads like a DAW label.
                // Bundled 600-weight Inter keeps the name crisp at 13 px.
                ui.spacing_mut().interact_size.y = name_h;
                ui.spacing_mut().button_padding = egui::vec2(4.0, 0.0);
                let mut name = track.name.clone();
                let name_response = ui.add(
                    egui::TextEdit::singleline(&mut name)
                        .desired_width((ui.available_width() - 22.0).max(40.0))
                        .font(theme::semibold_font(13.0))
                        .align(Align2::LEFT_CENTER)
                        .hint_text("Track name"),
                );
                let mut txn = TxnFlags {
                    drag_started: name_response.gained_focus(),
                    drag_stopped: name_response.lost_focus(),
                    changed: name_response.changed(),
                    ..TxnFlags::default()
                };
                if name_response.clicked() {
                    self.selected_track = Some(track_id);
                    self.clear_note_selection();
                }
                if name != track.name {
                    txn.changed = true;
                    self.txn_commit(&txn);
                    self.project.track_mut(track_id).unwrap().name = name;
                }
                if widgets::close_button(ui, "Delete track").clicked() {
                    action = HeaderAction::Remove;
                }
                widgets::fill(ui);
            },
        );

        // Instrument metadata and a compact live stereo meter share one row;
        // the meter never changes the fixed header/lane geometry.
        let inst_w = child.available_width();
        widgets::region(
            &mut child,
            "hdr_inst",
            egui::vec2(inst_w, inst_h),
            Layout::left_to_right(Align::Center),
            |ui| {
                let meter_w = 42.0;
                let label_w = (inst_w - meter_w - 6.0).max(40.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(label_w, inst_h),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        let response = ui.add(
                            egui::Label::new(
                                RichText::new(&track.instrument.name)
                                    .size(12.0)
                                    .color(theme::FAINT),
                            )
                            .truncate()
                            .sense(Sense::click()),
                        );
                        if response.clicked() {
                            self.selected_track = Some(track_id);
                            self.clear_note_selection();
                        }
                    },
                );
                let left = meter_state.channels[0];
                let right = meter_state.channels[1];
                let meter_response = widgets::stereo_meter(
                    ui,
                    left.display,
                    left.peak,
                    right.display,
                    right.peak,
                    egui::vec2(meter_w, inst_h),
                    meter_clipped,
                );
                if meter_response.clicked() {
                    self.reset_track_meter_peak(track_id);
                }
                meter_response.on_hover_text(format!(
                    "{} L / {} R · peaks {} / {}\nLive post-fader stereo · click to reset peaks and clip",
                    theme::format_db(left.display),
                    theme::format_db(right.display),
                    theme::format_db(left.peak),
                    theme::format_db(right.peak),
                ));
                widgets::fill(ui);
            },
        );

        // Controls row: M / S / volume / dB readout.
        let ctrl_w = child.available_width();
        widgets::region(
            &mut child,
            "hdr_ctrl",
            egui::vec2(ctrl_w, ctrl_h),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;

                let mut mute = track.mute;
                if widgets::toggle(ui, mute, "M", theme::MUTE, ctrl_h, 26.0, "Mute track").clicked()
                {
                    mute = !mute;
                    self.selected_track = Some(track_id);
                }
                if mute != track.mute {
                    let txn = TxnFlags {
                        discrete: true,
                        ..TxnFlags::default()
                    };
                    self.txn_commit(&txn);
                    self.project.track_mut(track_id).unwrap().mute = mute;
                }

                let mut solo = track.solo;
                if widgets::toggle(ui, solo, "S", theme::SOLO, ctrl_h, 26.0, "Solo track").clicked()
                {
                    solo = !solo;
                    self.selected_track = Some(track_id);
                }
                if solo != track.solo {
                    let txn = TxnFlags {
                        discrete: true,
                        ..TxnFlags::default()
                    };
                    self.txn_commit(&txn);
                    self.project.track_mut(track_id).unwrap().solo = solo;
                }

                // Fixed-width dB readout (below) so the slider never shifts.
                let value_w = 56.0;
                let slider_w = (ui.available_width() - value_w - 4.0).max(30.0);
                let mut volume = track.volume;
                let mut txn = TxnFlags::default();
                widgets::region(
                    ui,
                    "hdr_vol",
                    egui::vec2(slider_w, ctrl_h),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.spacing_mut().slider_width = slider_w;
                        ui.spacing_mut().interact_size.y = ctrl_h;
                        let response = widgets::slider(
                            ui,
                            "hdr_volume_slider",
                            &mut volume,
                            0.0..=1.5,
                            slider_w,
                        );
                        txn.changed = response.changed();
                        txn.drag_started = response.drag_started();
                        txn.drag_stopped = response.drag_stopped();
                        if response.clicked() {
                            self.selected_track = Some(track_id);
                        }
                        widgets::fill(ui);
                    },
                );
                if volume != track.volume {
                    txn.changed = true;
                    self.txn_commit(&txn);
                    self.project.track_mut(track_id).unwrap().volume = volume;
                }
                // Fixed 11 px dB readout in its own exact-width ID scope.
                widgets::region(
                    ui,
                    "hdr_db",
                    egui::vec2(value_w, ctrl_h),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        ui.label(theme::readout_text(
                            theme::format_db(volume),
                            11.0,
                            theme::MUTED,
                        ))
                        .on_hover_text("Track volume");
                    },
                );
                widgets::fill(ui);
            },
        );

        // Row click selects the whole row (inner controls keep priority).
        if row_response.clicked() {
            self.selected_track = Some(track_id);
            self.clear_note_selection();
        }

        action
    }

    fn show_arrange_ruler(&mut self, ui: &mut egui::Ui) {
        let ppb = self.arrange_pixels_per_beat;
        let beats = self.arrange_beats();
        let width = beats as f32 * ppb;
        let scroll_x = self.arrange_scroll.x;
        let snap = self.snap;
        let out = egui::ScrollArea::horizontal()
            .id_salt("arrange_ruler_scroll")
            .horizontal_scroll_offset(scroll_x)
            // Fill the width but shrink vertically to the 28 px ruler
            // content. With [false, false] the disabled axis fills the whole
            // column height and starves the lanes below (they collapse to
            // min_scrolled_size at the bottom).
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
                            FontId::monospace(11.0),
                            theme::MUTED,
                        );
                    } else {
                        painter.line_segment(
                            [
                                Pos2::new(x, rect.bottom() - 5.0),
                                Pos2::new(x, rect.bottom()),
                            ],
                            Stroke::new(1.0, theme::GRID_BEAT),
                        );
                    }
                }

                let loop_enabled = self.project.loop_enabled;
                let lx0 = rect.left() + self.project.loop_start as f32 * ppb;
                let lx1 = rect.left() + self.project.loop_end as f32 * ppb;
                if loop_enabled {
                    let bracket = Rect::from_min_max(
                        Pos2::new(lx0, rect.top() + 2.0),
                        Pos2::new(lx1, rect.top() + 9.0),
                    );
                    painter.rect_filled(bracket, 2.0, theme::ACCENT_FILL);
                    painter.line_segment(
                        [
                            Pos2::new(lx0, rect.top() + 2.0),
                            Pos2::new(lx0, rect.bottom()),
                        ],
                        Stroke::new(2.0, theme::ACCENT),
                    );
                    painter.line_segment(
                        [
                            Pos2::new(lx1, rect.top() + 2.0),
                            Pos2::new(lx1, rect.bottom()),
                        ],
                        Stroke::new(2.0, theme::ACCENT),
                    );
                    painter.rect_filled(
                        Rect::from_center_size(
                            Pos2::new(lx0, rect.top() + 5.5),
                            egui::vec2(7.0, 9.0),
                        ),
                        2.0,
                        theme::ACCENT,
                    );
                    painter.rect_filled(
                        Rect::from_center_size(
                            Pos2::new(lx1, rect.top() + 5.5),
                            egui::vec2(7.0, 9.0),
                        ),
                        2.0,
                        theme::ACCENT,
                    );
                }

                let px = rect.left() + self.transport.position() as f32 * ppb;
                painter.line_segment(
                    [Pos2::new(px, rect.top()), Pos2::new(px, rect.bottom())],
                    Stroke::new(2.0, theme::PLAYHEAD),
                );
                painter.add(Shape::convex_polygon(
                    vec![
                        Pos2::new(px - 5.0, rect.top()),
                        Pos2::new(px + 5.0, rect.top()),
                        Pos2::new(px, rect.top() + 7.0),
                    ],
                    theme::PLAYHEAD,
                    Stroke::NONE,
                ));

                // Interactions: click/drag seeks; loop handles drag the range.
                // A take keeps the loop range captured at Record start, so its
                // handles are explicitly inert until the take has finished.
                let recording = self.midi_take_active();
                let pointer = response.interact_pointer_pos();
                let near_loop_handle = |pos: Pos2| {
                    loop_enabled && ((pos.x - lx0).abs() <= 5.0 || (pos.x - lx1).abs() <= 5.0)
                };
                if let Some(pos) = pointer
                    && near_loop_handle(pos)
                {
                    ui.ctx().set_cursor_icon(if recording {
                        CursorIcon::NotAllowed
                    } else {
                        CursorIcon::ResizeHorizontal
                    });
                }
                let mut txn = TxnFlags {
                    drag_started: response.drag_started() && !recording,
                    drag_stopped: response.drag_stopped() && !recording,
                    ..TxnFlags::default()
                };
                if response.drag_started()
                    && let Some(pos) = pointer
                {
                    if near_loop_handle(pos) && recording {
                        self.loop_drag = None;
                        self.loop_drag_blocked = true;
                        self.status = "Stop the MIDI take before editing the loop range".into();
                    } else {
                        self.loop_drag_blocked = false;
                        if loop_enabled && (pos.x - lx0).abs() <= 5.0 {
                            self.loop_drag = Some(LoopEdge::Start);
                        } else if loop_enabled && (pos.x - lx1).abs() <= 5.0 {
                            self.loop_drag = Some(LoopEdge::End);
                        } else {
                            self.loop_drag = None;
                        }
                    }
                }
                let mut pending_loop: Option<(LoopEdge, f64)> = None;
                if response.dragged()
                    && let Some(pos) = pointer
                {
                    let beat = ((pos.x - rect.left()) / ppb).max(0.0) as f64;
                    if !self.loop_drag_blocked {
                        match self.loop_drag {
                            Some(LoopEdge::Start) if !recording => {
                                let clamped =
                                    snap_round(beat, snap).clamp(0.0, self.project.loop_end - 0.25);
                                if clamped != self.project.loop_start {
                                    pending_loop = Some((LoopEdge::Start, clamped));
                                }
                            }
                            Some(LoopEdge::End) if !recording => {
                                let clamped =
                                    snap_round(beat, snap).max(self.project.loop_start + 0.25);
                                if clamped != self.project.loop_end {
                                    pending_loop = Some((LoopEdge::End, clamped));
                                }
                            }
                            Some(_) => {}
                            None => self.request_transport_action(PendingTransport::Seek(beat)),
                        }
                    }
                }
                if pending_loop.is_some() {
                    txn.changed = true;
                }
                self.txn_commit(&txn);
                if !recording && let Some((edge, value)) = pending_loop {
                    match edge {
                        LoopEdge::Start => self.project.loop_start = value,
                        LoopEdge::End => self.project.loop_end = value,
                    }
                }
                if response.drag_stopped() {
                    self.loop_drag = None;
                    self.loop_drag_blocked = false;
                }
                if response.clicked()
                    && let Some(pos) = pointer
                {
                    if near_loop_handle(pos) {
                        if recording {
                            self.status = "Stop the MIDI take before editing the loop range".into();
                        }
                    } else {
                        let beat = ((pos.x - rect.left()) / ppb).max(0.0) as f64;
                        self.request_transport_action(PendingTransport::Seek(beat));
                    }
                }
            });
        self.arrange_scroll.x = out.state.clamped_offset().x;
    }

    fn show_arrange_lanes(&mut self, ui: &mut egui::Ui, row_h: f32) {
        let ppb = self.arrange_pixels_per_beat;
        let beats = self.arrange_beats();
        let tracks_len = self.project.tracks.len();
        let content = egui::vec2(beats as f32 * ppb, (tracks_len as f32 * row_h).max(row_h));
        let scroll = self.arrange_scroll;
        let snap = self.snap;
        let mut focused = false;
        let out = egui::ScrollArea::both()
            .id_salt("arrange_lanes_scroll")
            .vertical_scroll_offset(scroll.y)
            .horizontal_scroll_offset(scroll.x)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let (rect, response) = ui.allocate_exact_size(content, Sense::click_and_drag());
                focused = response.has_focus();
                let painter = ui.painter();
                painter.rect_filled(rect, 0.0, theme::BG_APP);

                // Lane bands (matching the header rows) + pitch guides.
                for (index, track) in self.project.tracks.iter().enumerate() {
                    let lane_top = rect.top() + index as f32 * row_h;
                    let lane = Rect::from_min_max(
                        Pos2::new(rect.left(), lane_top),
                        Pos2::new(rect.right(), lane_top + row_h),
                    );
                    let base_color = if index % 2 == 0 {
                        theme::BG_PANEL
                    } else {
                        theme::BG_APP
                    };
                    let selected = self.selected_track == Some(track.id);
                    let base = theme::tint(
                        base_color,
                        theme::track_color(track.color),
                        if selected { 0.08 } else { 0.045 },
                    );
                    painter.rect_filled(lane, 0.0, base);
                    if self.selected_track == Some(track.id) {
                        painter.rect_filled(lane, 0.0, theme::SELECT_FILL_SOFT);
                    }
                    let rail = Rect::from_min_max(
                        lane.left_top(),
                        Pos2::new(lane.left() + 3.0, lane.bottom()),
                    );
                    painter.rect_filled(
                        rail,
                        0.0,
                        theme::track_color(track.color)
                            .gamma_multiply(if selected { 0.90 } else { 0.50 }),
                    );
                    painter
                        .line_segment([lane.left_bottom(), lane.right_bottom()], theme::HAIRLINE);
                }

                // Loop region: faint fill under the grid; the 2 px boundaries
                // are painted over the grid below.
                let loop_x = if self.project.loop_enabled {
                    Some((
                        rect.left() + self.project.loop_start as f32 * ppb,
                        rect.left() + self.project.loop_end as f32 * ppb,
                    ))
                } else {
                    None
                };
                if let Some((lx0, lx1)) = loop_x {
                    painter.rect_filled(
                        Rect::from_min_max(
                            Pos2::new(lx0, rect.top()),
                            Pos2::new(lx1, rect.bottom()),
                        ),
                        0.0,
                        theme::LOOP_FILL,
                    );
                }

                // Vertical grid: snap subdivisions, beats, bars.
                widgets::paint_time_grid(painter, rect, beats, ppb, snap);

                // Match the ruler and Piano Roll loop boundaries.
                if let Some((lx0, lx1)) = loop_x {
                    let edge = Stroke::new(2.0, theme::ACCENT);
                    painter.line_segment(
                        [Pos2::new(lx0, rect.top()), Pos2::new(lx0, rect.bottom())],
                        edge,
                    );
                    painter.line_segment(
                        [Pos2::new(lx1, rect.top()), Pos2::new(lx1, rect.bottom())],
                        edge,
                    );
                }

                // Notes: constant track color (velocity belongs to the
                // velocity lane), shared note painting, 11 px pitch labels.
                // Pitches outside Arrange's 36–84 overview get an explicit
                // warning marker rather than masquerading as an edge note.
                for (index, track) in self.project.tracks.iter().enumerate() {
                    let fill = theme::track_color(track.color);
                    for note in &track.notes {
                        let note_rect = arrange_note_display_rect(rect, index, note, ppb, row_h);
                        let selected = self.note_is_selected(track.id, note.id);
                        if !(36..=84).contains(&note.pitch) {
                            painter.rect_filled(
                                note_rect,
                                2.0,
                                if selected { theme::SELECT } else { theme::WARNING },
                            );
                            painter.text(
                                note_rect.center(),
                                Align2::CENTER_CENTER,
                                "!",
                                FontId::proportional(10.0),
                                theme::BG_INSET,
                            );
                            continue;
                        }
                        let label = note_name(note.pitch);
                        widgets::paint_note(
                            painter,
                            note_rect,
                            fill,
                            selected,
                            Some(label.as_str()),
                            11.0,
                        );
                    }
                }

                // Horizontal pitch guides sit above note paint so dense
                // chords cannot erase the grid. Vertical beat/bar lines stay
                // below notes, where they should not cut through labels.
                for index in 0..self.project.tracks.len() {
                    let lane_top = rect.top() + index as f32 * row_h;
                    let lane_left = rect.left();
                    let lane_right = rect.right();
                    for pitch in [36u8, 48, 60, 72, 84] {
                        let y = arrange_pitch_y(lane_top, row_h, pitch);
                        painter.line_segment(
                            [Pos2::new(lane_left, y), Pos2::new(lane_right, y)],
                            Stroke::new(1.0, theme::GRID_SUB),
                        );
                    }
                }

                // Playhead: 2 px amber over a dark keyline so it stays
                // readable across notes, loop fill, and grid lines.
                let px = rect.left() + self.transport.position() as f32 * ppb;
                painter.line_segment(
                    [Pos2::new(px, rect.top()), Pos2::new(px, rect.bottom())],
                    Stroke::new(4.0, theme::BG_INSET),
                );
                painter.line_segment(
                    [Pos2::new(px, rect.top()), Pos2::new(px, rect.bottom())],
                    Stroke::new(2.0, theme::PLAYHEAD),
                );

                // Marquee feedback is painted from the previous frame's
                // pointer position; interaction below advances it.
                if let Some(marquee) = self.box_select {
                    let marquee_rect = rect_from_points(marquee.origin, marquee.current);
                    painter.rect_filled(marquee_rect, 2.0, theme::SELECT_FILL_SOFT);
                    painter.rect_stroke(
                        marquee_rect,
                        2.0,
                        Stroke::new(1.5, theme::SELECT),
                        StrokeKind::Inside,
                    );
                }

                // ---- Interactions ----
                let pointer = response.interact_pointer_pos();
                let alt = ui.input(|input| input.modifiers.alt);
                let mut response = response;
                if let Some(pos) = pointer
                    && let Some((_, track_id, note_id, zone)) =
                        arrange_hit(&self.project, rect, ppb, row_h, pos, alt)
                {
                    ui.ctx().set_cursor_icon(match zone {
                        HitZone::Resize => CursorIcon::ResizeHorizontal,
                        HitZone::Body => CursorIcon::Grab,
                    });
                    if let Some(note) = self.project.note(track_id, note_id) {
                        let tip = format!(
                            "{} · start {:.2} · len {:.2} · vel {:.0}%{}",
                            note_name(note.pitch),
                            note.start,
                            note.duration,
                            note.velocity * 100.0,
                            if (36..=84).contains(&note.pitch) {
                                ""
                            } else {
                                "\nOutside Arrange's 36–84 overview · click to reveal its real pitch in Piano Roll"
                            }
                        );
                        response = response.on_hover_ui_at_pointer(|ui| {
                            ui.label(RichText::new(tip).size(12.0));
                        });
                    }
                }

                if response.drag_started()
                    && let Some(pos) = ui.input(|input| input.pointer.press_origin())
                {
                    if let Some((_, track_id, note_id, zone)) =
                        arrange_hit(&self.project, rect, ppb, row_h, pos, alt)
                    {
                        self.box_select = None;
                        let selected_ids = self.selected_note_ids();
                        let note = self.project.note(track_id, note_id).copied();
                        if let Some(note) = note {
                            let group = if zone == HitZone::Body
                                && selected_ids.len() > 1
                                && selected_ids.contains(&(track_id, note_id))
                            {
                                let mut items = Vec::new();
                                for (group_track, group_note) in selected_ids {
                                    if let Some(original) =
                                        self.project.note(group_track, group_note).copied()
                                    {
                                        items.push((group_track, group_note, original));
                                    }
                                }
                                items
                            } else {
                                self.select_note(track_id, note_id);
                                vec![(track_id, note_id, note)]
                            };
                            self.selected_track = Some(track_id);
                            self.selected_note = Some((track_id, note_id));
                            self.checkpoint();
                            self.note_drag = Some(NoteDrag {
                                track_id,
                                note_id,
                                origin: pos,
                                original: note,
                                mode: match zone {
                                    HitZone::Body => DragMode::Move,
                                    HitZone::Resize => DragMode::Resize,
                                },
                                group: (zone == HitZone::Body).then_some(group),
                            });
                        }
                    } else {
                        self.clear_note_selection();
                        self.box_select = Some(BoxSelect {
                            origin: pos,
                            current: pos,
                        });
                    }
                }
                if response.dragged()
                    && let Some(pos) = pointer
                {
                    if let Some(drag) = self.note_drag.clone() {
                        let delta = (pos.x - drag.origin.x) as f64 / f64::from(ppb);
                        let delta = snap_round(delta, snap);
                        match drag.mode {
                            DragMode::Move => {
                                let primary_track_index = self
                                    .project
                                    .tracks
                                    .iter()
                                    .position(|track| track.id == drag.track_id)
                                    .unwrap_or(0);
                                let primary_pitch = arrange_drag_pitch(
                                    rect.top() + primary_track_index as f32 * row_h,
                                    row_h,
                                    drag.origin.y,
                                    drag.original.pitch,
                                    pos.y,
                                );
                                let pitch_delta =
                                    i32::from(primary_pitch) - i32::from(drag.original.pitch);
                                if let Some(group) = drag.group.clone() {
                                    for (track_id, note_id, original) in group {
                                        if let Some(note) = self.project.note_mut(track_id, note_id)
                                        {
                                            note.start =
                                                snap_round(original.start + delta, snap).max(0.0);
                                            note.pitch = (i32::from(original.pitch) + pitch_delta)
                                                .clamp(36, 84)
                                                as u8;
                                        }
                                    }
                                } else if let Some(note) =
                                    self.project.note_mut(drag.track_id, drag.note_id)
                                {
                                    note.start =
                                        snap_round(drag.original.start + delta, snap).max(0.0);
                                    note.pitch = primary_pitch;
                                }
                            }
                            DragMode::Resize => {
                                if let Some(note) =
                                    self.project.note_mut(drag.track_id, drag.note_id)
                                {
                                    note.duration =
                                        snap_round(drag.original.duration + delta, snap)
                                            .max(snap)
                                            .max(0.0625);
                                }
                            }
                        }
                    } else if let Some(mut marquee) = self.box_select {
                        marquee.current = pos;
                        let selection = arrange_notes_in_rect(
                            &self.project,
                            rect,
                            ppb,
                            row_h,
                            rect_from_points(marquee.origin, marquee.current),
                        );
                        self.select_notes(selection);
                        self.box_select = Some(marquee);
                    }
                }
                if response.drag_stopped() {
                    self.note_drag = None;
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
                        && !arrange_drawn_hit(&self.project, rect, ppb, row_h, pos)
                    {
                        let track_index = ((pos.y - rect.top()) / row_h).floor().max(0.0) as usize;
                        if let Some(track) = self.project.tracks.get(track_index) {
                            let track_id = track.id;
                            let start =
                                snap_floor(((pos.x - rect.left()) / ppb).max(0.0) as f64, snap);
                            let pitch = arrange_pitch_at(rect, track_index, row_h, pos);
                            let _ = self.add_note(track_id, start, snap.max(0.0625), pitch, 0.8);
                        }
                    }
                } else if response.clicked()
                    && let Some(pos) = pointer
                {
                    if let Some((_, track_id, note_id, _)) =
                        arrange_hit(&self.project, rect, ppb, row_h, pos, false)
                    {
                        self.reveal_note_in_roll(track_id, note_id);
                    } else {
                        let track_index = ((pos.y - rect.top()) / row_h).floor().max(0.0) as usize;
                        self.selected_track =
                            self.project.tracks.get(track_index).map(|track| track.id);
                        self.clear_note_selection();
                    }
                    response.request_focus();
                }

                if response.secondary_clicked()
                    && let Some(pos) = pointer
                    && let Some((_, track_id, note_id, _)) =
                        arrange_hit(&self.project, rect, ppb, row_h, pos, false)
                {
                    self.delete_note(track_id, note_id);
                }
            });
        let offset = out.state.clamped_offset();
        self.arrange_scroll.x = offset.x;
        self.arrange_scroll.y = offset.y;

        // Intentional end-of-tracks terminator: fill the space below the
        // last lane with a quiet band instead of an undirected blank area.
        // Painted outside the scroll content (like the matching header band)
        // so both scroll areas keep identical content heights and stay
        // pixel-aligned; inner_rect excludes the scroll bars.
        let view = out.inner_rect;
        let content_bottom = (view.top() + out.content_size.y - out.state.unclamped_offset().y)
            .clamp(view.top(), view.bottom());
        if content_bottom < view.bottom() - 1.0 {
            let band =
                Rect::from_min_max(Pos2::new(view.left(), content_bottom), view.right_bottom());
            ui.painter().rect_filled(band, 0.0, theme::GRID_ROW);
        }

        if focused {
            ui.painter().rect_stroke(
                out.inner_rect,
                0.0,
                Stroke::new(2.0, theme::SELECT),
                StrokeKind::Inside,
            );
        }
    }

    // -----------------------------------------------------------------
    // Dock: tab strip + focused editor
    // -----------------------------------------------------------------

    pub(crate) fn show_dock(&mut self, ui: &mut egui::Ui) {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            self.show_dock_strip(ui, false);
            widgets::hsep(ui);
            // Each editor gets its own ID scope so switching tabs never
            // reuses a persistent widget ID with a different widget.
            let scope = self.dock_tab.scope();
            ui.push_id(scope, |ui| match self.dock_tab {
                DockTab::PianoRoll => self.show_piano_roll(ui),
                DockTab::Instrument => self.show_instrument(ui),
                DockTab::Mixer => self.show_mixer(ui),
                DockTab::Midi => self.show_midi(ui),
                DockTab::Agents => self.show_agents(ui),
            });
            // Consume the full dock height: allocate_ui_with_layout-based
            // children only reserve what they use, which used to leave a
            // dead blank region below the dock.
            widgets::fill(ui);
        });
    }

    pub(crate) fn show_dock_strip(&mut self, ui: &mut egui::Ui, collapsed: bool) {
        let width = ui.available_width();
        widgets::region(
            ui,
            "dock_strip",
            egui::vec2(width, DOCK_TAB_H),
            Layout::left_to_right(Align::Center),
            |ui| {
                let rect = ui.max_rect();
                ui.painter().rect_filled(rect, 0.0, theme::BG_PANEL);
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.add_space(10.0);
                let tabs = DockTab::ALL.map(|tab| tab.label());
                let current = DockTab::ALL
                    .iter()
                    .position(|tab| *tab == self.dock_tab)
                    .unwrap_or(0);
                if let Some(index) = widgets::tab_strip(ui, &tabs, current) {
                    self.dock_tab = DockTab::ALL[index];
                    self.note_drag = None;
                    self.box_select = None;
                    self.roll_reveal_note = None;
                    self.midi_scroll = 0.0;
                    self.dock_open = true;
                    if self.dock_tab == DockTab::Agents {
                        self.dock_height = self.dock_height.max(300.0);
                    }
                }
                // Keep navigation explicit: Focus expands the active editor;
                // Arrange restores the previous split layout and scroll state.
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(10.0);
                    if widgets::small_button(
                        ui,
                        if self.dock_focus {
                            "Split view"
                        } else {
                            "Focus"
                        },
                        if self.dock_focus {
                            "Return to the persistent Arrange workspace"
                        } else {
                            "Expand this editor to the full workspace"
                        },
                    )
                    .clicked()
                    {
                        self.dock_focus = !self.dock_focus;
                        self.dock_open = true;
                    }
                    if widgets::chevron_button(
                        ui,
                        collapsed,
                        if collapsed {
                            "Show editor dock"
                        } else {
                            "Hide editor dock"
                        },
                    )
                    .clicked()
                    {
                        self.dock_open = collapsed;
                        if !collapsed {
                            self.dock_focus = false;
                        }
                    }
                    if width >= 900.0 {
                        widgets::vsep(ui);
                        ui.label(theme::readout_text("Ctrl/Cmd+1–5", 10.0, theme::FAINT))
                            .on_hover_text("Switch dock panels: 1 Piano Roll · 2 Instrument · 3 Mixer · 4 MIDI · 5 Agents");
                    }
                });
                widgets::fill(ui);
            },
        );
    }
}

// ---------------------------------------------------------------------------
// Arrangement geometry (pitch range MIDI 36–84 mapped into each lane)
//
// Pitch slots are centered: `arrange_pitch_y` returns the y of a pitch's
// center line, note rects are centered on it, and the C-note guides are
// drawn at the same y so they run through note centers. The pointer mapping
// inverts the same function, and move drags preserve the grab offset within
// the note so horizontal-only movement cannot jump pitch.
// ---------------------------------------------------------------------------

/// Vertical padding between a lane edge and the nearest pitch center line.
/// Keeps a full note height inside the lane at the extreme pitches 36/84.
const ARRANGE_PITCH_PAD: f32 = 8.0;
const ARRANGE_NOTE_MIN_H: f32 = 3.0;
const ARRANGE_NOTE_MAX_H: f32 = 6.0;

/// Keep notes proportional to the compressed pitch slots. At the default
/// 64 px lane height this is 3 px: chord tones three semitones apart no
/// longer overlap into a solid block that hides the horizontal grid.
fn arrange_note_height(row_h: f32) -> f32 {
    let pitch_step = (row_h - 2.0 * ARRANGE_PITCH_PAD).max(1.0) / 48.0;
    (pitch_step * 3.0).clamp(ARRANGE_NOTE_MIN_H, ARRANGE_NOTE_MAX_H)
}

/// Y of a pitch's center line inside an arrangement lane.
fn arrange_pitch_y(lane_top: f32, row_h: f32, pitch: u8) -> f32 {
    let position = (84 - i32::from(pitch)).clamp(0, 48) as f32 / 48.0;
    lane_top + ARRANGE_PITCH_PAD + position * (row_h - 2.0 * ARRANGE_PITCH_PAD)
}

/// Inverse of [`arrange_pitch_y`]: the pitch whose center line is nearest.
fn arrange_pitch_at_y(lane_top: f32, row_h: f32, y: f32) -> u8 {
    let span = (row_h - 2.0 * ARRANGE_PITCH_PAD).max(1.0);
    let position = ((y - lane_top - ARRANGE_PITCH_PAD) / span).clamp(0.0, 1.0);
    (84.0 - position * 48.0).round().clamp(36.0, 84.0) as u8
}

/// Pitch for a move drag: the pointer y adjusted by the grab offset kept
/// from the press origin, so the note follows its grab point and a
/// horizontal-only drag can never jump pitch.
fn arrange_drag_pitch(
    lane_top: f32,
    row_h: f32,
    origin_y: f32,
    original_pitch: u8,
    pointer_y: f32,
) -> u8 {
    let grab_offset = origin_y - arrange_pitch_y(lane_top, row_h, original_pitch);
    arrange_pitch_at_y(lane_top, row_h, pointer_y - grab_offset)
}

fn arrange_note_rect(grid: Rect, track_index: usize, note: &Note, ppb: f32, row_h: f32) -> Rect {
    let lane_top = grid.top() + track_index as f32 * row_h;
    let center_y = arrange_pitch_y(lane_top, row_h, note.pitch);
    let note_h = arrange_note_height(row_h);
    Rect::from_min_size(
        Pos2::new(
            grid.left() + note.start as f32 * ppb,
            center_y - note_h / 2.0,
        ),
        Vec2::new((note.duration as f32 * ppb).max(4.0), note_h),
    )
}

/// Display geometry keeps off-range notes visible as a marker at the nearest
/// lane edge. The marker remains clickable so Arrange → Piano Roll reveal can
/// show the note's actual pitch instead of silently clamping it.
fn arrange_note_display_rect(
    grid: Rect,
    track_index: usize,
    note: &Note,
    ppb: f32,
    row_h: f32,
) -> Rect {
    let drawn = arrange_note_rect(grid, track_index, note, ppb, row_h);
    if (36..=84).contains(&note.pitch) {
        return drawn;
    }
    let lane_top = grid.top() + track_index as f32 * row_h;
    let y = if note.pitch > 84 {
        lane_top + 6.0
    } else {
        lane_top + row_h - 6.0
    };
    Rect::from_center_size(Pos2::new(drawn.center().x, y), egui::vec2(10.0, 10.0))
}

fn arrange_hit(
    project: &Project,
    grid: Rect,
    ppb: f32,
    row_h: f32,
    pointer: Pos2,
    alt: bool,
) -> Option<(usize, TrackId, NoteId, HitZone)> {
    let mut best: Option<(f32, usize, usize, TrackId, NoteId, HitZone)> = None;
    for (track_index, track) in project.tracks.iter().enumerate() {
        for (note_index, note) in track.notes.iter().enumerate() {
            let drawn = arrange_note_display_rect(grid, track_index, note, ppb, row_h);
            // Expanded hit rectangle: at least 12x16 px so short notes stay grabbable.
            let expand = egui::vec2(
                ((12.0 - drawn.width()) / 2.0).max(0.0),
                ((16.0 - drawn.height()) / 2.0).max(0.0),
            );
            let hit = drawn.expand2(expand);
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
            let edge = !alt && drawn.width() >= 14.0 && pointer.x >= drawn.right() - 6.0;
            let zone = if alt || edge {
                HitZone::Resize
            } else {
                HitZone::Body
            };
            let better =
                best.as_ref()
                    .is_none_or(|(best_distance, best_track, best_note, _, _, _)| {
                        distance < *best_distance
                            || (distance == *best_distance
                                && (track_index, note_index) > (*best_track, *best_note))
                    });
            if better {
                best = Some((distance, track_index, note_index, track.id, note.id, zone));
            }
        }
    }
    best.map(|(_, track_index, _, track_id, note_id, zone)| (track_index, track_id, note_id, zone))
}

fn arrange_drawn_hit(project: &Project, grid: Rect, ppb: f32, row_h: f32, pointer: Pos2) -> bool {
    project
        .tracks
        .iter()
        .enumerate()
        .any(|(track_index, track)| {
            track.notes.iter().any(|note| {
                arrange_note_display_rect(grid, track_index, note, ppb, row_h).contains(pointer)
            })
        })
}

fn arrange_pitch_at(grid: Rect, track_index: usize, row_h: f32, pointer: Pos2) -> u8 {
    let lane_top = grid.top() + track_index as f32 * row_h;
    arrange_pitch_at_y(lane_top, row_h, pointer.y)
}

fn rect_from_points(a: Pos2, b: Pos2) -> Rect {
    Rect::from_min_max(
        Pos2::new(a.x.min(b.x), a.y.min(b.y)),
        Pos2::new(a.x.max(b.x), a.y.max(b.y)),
    )
}

/// Notes whose drawn rectangles intersect the marquee. Selection is based on
/// geometry, not expanded hit targets, so dense lanes do not select neighbors
/// accidentally. Reverse drags are normalized by rect_from_points.
fn arrange_notes_in_rect(
    project: &Project,
    grid: Rect,
    ppb: f32,
    row_h: f32,
    selection: Rect,
) -> BTreeSet<(TrackId, NoteId)> {
    let mut selected = BTreeSet::new();
    for (track_index, track) in project.tracks.iter().enumerate() {
        for note in &track.notes {
            if arrange_note_display_rect(grid, track_index, note, ppb, row_h).intersects(selection)
            {
                selected.insert((track.id, note.id));
            }
        }
    }
    selected
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadence_core::InstrumentPreset;

    const LANE_TOP: f32 = 100.0;
    const ROW_HEIGHTS: [f32; 2] = [64.0, 72.0];

    #[test]
    fn pitch_center_lines_roundtrip_through_pointer_mapping() {
        for row_h in ROW_HEIGHTS {
            for pitch in 36u8..=84 {
                let y = arrange_pitch_y(LANE_TOP, row_h, pitch);
                assert_eq!(
                    arrange_pitch_at_y(LANE_TOP, row_h, y),
                    pitch,
                    "row_h {row_h} pitch {pitch}"
                );
            }
        }
    }

    #[test]
    fn note_rects_are_centered_on_pitch_lines_and_inside_the_lane() {
        let grid = Rect::from_min_size(Pos2::new(0.0, LANE_TOP), egui::vec2(4000.0, 1000.0));
        for row_h in ROW_HEIGHTS {
            for pitch in [36u8, 48, 60, 72, 84] {
                let note = Note::new(4.0, 2.0, pitch, 0.8);
                let rect = arrange_note_rect(grid, 0, &note, 110.0, row_h);
                let center = arrange_pitch_y(LANE_TOP, row_h, pitch);
                assert!(
                    (rect.center().y - center).abs() < 1e-4,
                    "row_h {row_h} pitch {pitch}: note not centered on its pitch line"
                );
                assert!(rect.top() >= LANE_TOP, "pitch {pitch}: note above lane");
                assert!(
                    rect.bottom() <= LANE_TOP + row_h,
                    "row_h {row_h} pitch {pitch}: note below lane"
                );
            }
        }
    }

    #[test]
    fn horizontal_only_drag_never_jumps_pitch() {
        for row_h in ROW_HEIGHTS {
            for pitch in [36u8, 48, 60, 72, 84] {
                let center = arrange_pitch_y(LANE_TOP, row_h, pitch);
                // Grab anywhere inside the expanded note hit body; the
                // pointer then moves horizontally only (same y).
                for grab_dy in [-6.0_f32, -3.0, 0.0, 3.0, 6.0] {
                    let origin_y = center + grab_dy;
                    assert_eq!(
                        arrange_drag_pitch(LANE_TOP, row_h, origin_y, pitch, origin_y),
                        pitch,
                        "row_h {row_h} pitch {pitch} grab dy {grab_dy}"
                    );
                }
            }
        }
    }

    #[test]
    fn drag_follows_vertical_movement_by_one_slot() {
        for row_h in ROW_HEIGHTS {
            let slot_px = (row_h - 2.0 * ARRANGE_PITCH_PAD) / 48.0;
            let center = arrange_pitch_y(LANE_TOP, row_h, 60);
            // Grabbed at the note center: one slot down lowers the pitch by
            // one semitone, one slot up raises it.
            assert_eq!(
                arrange_drag_pitch(LANE_TOP, row_h, center, 60, center + slot_px),
                59,
                "row_h {row_h}"
            );
            assert_eq!(
                arrange_drag_pitch(LANE_TOP, row_h, center, 60, center - slot_px),
                61,
                "row_h {row_h}"
            );
        }
    }

    #[test]
    fn pitch_lines_are_monotonic_with_higher_pitches_above() {
        for row_h in ROW_HEIGHTS {
            let mut previous = f32::INFINITY;
            for pitch in 36u8..=84 {
                let y = arrange_pitch_y(LANE_TOP, row_h, pitch);
                assert!(
                    y < previous,
                    "pitch {pitch} should sit above the previous one"
                );
                previous = y;
            }
            // Extreme pitch centers stay inside the lane.
            assert!(arrange_pitch_y(LANE_TOP, row_h, 84) > LANE_TOP);
            assert!(arrange_pitch_y(LANE_TOP, row_h, 36) < LANE_TOP + row_h);
        }
    }

    #[test]
    fn note_height_keeps_demo_chord_tones_separate() {
        let grid = Rect::from_min_size(Pos2::new(0.0, LANE_TOP), egui::vec2(1000.0, 200.0));
        for row_h in ROW_HEIGHTS {
            let rects: Vec<Rect> = [48u8, 52, 55, 59]
                .into_iter()
                .map(|pitch| {
                    arrange_note_rect(grid, 0, &Note::new(0.0, 1.0, pitch, 0.8), 10.0, row_h)
                })
                .collect();
            for pair in rects.windows(2) {
                // Pitches are ordered low to high, so the higher note's
                // bottom must not cross the lower note's top.
                assert!(
                    pair[1].bottom() <= pair[0].top() + 1e-4,
                    "row_h {row_h}: chord notes overlap and hide the grid"
                );
            }
            assert!(arrange_note_height(row_h) >= ARRANGE_NOTE_MIN_H);
            assert!(arrange_note_height(row_h) <= ARRANGE_NOTE_MAX_H);
        }
    }

    #[test]
    fn marquee_selection_normalizes_reverse_drag_and_spans_tracks() {
        let mut project = Project::new("selection test");
        let first = project.add_track(InstrumentPreset::AnalogPad.instrument());
        let second = project.add_track(InstrumentPreset::VelvetKeys.instrument());
        let first_note = project.add_note(first, 1.0, 1.0, 60, 0.8).unwrap();
        let second_note = project.add_note(second, 2.0, 1.0, 60, 0.8).unwrap();
        let outside_note = project.add_note(first, 8.0, 1.0, 60, 0.8).unwrap();
        let grid = Rect::from_min_size(Pos2::new(0.0, LANE_TOP), egui::vec2(200.0, 200.0));
        let ppb = 10.0;
        let row_h = 64.0;
        let first_rect = arrange_note_rect(
            grid,
            0,
            project.note(first, first_note).unwrap(),
            ppb,
            row_h,
        );
        let second_rect = arrange_note_rect(
            grid,
            1,
            project.note(second, second_note).unwrap(),
            ppb,
            row_h,
        );
        // Bottom-right to top-left is a reverse marquee drag.
        let selection = rect_from_points(
            Pos2::new(second_rect.right() + 2.0, second_rect.bottom() + 2.0),
            Pos2::new(first_rect.left() - 2.0, first_rect.top() - 2.0),
        );
        let selected = arrange_notes_in_rect(&project, grid, ppb, row_h, selection);
        assert!(selected.contains(&(first, first_note)));
        assert!(selected.contains(&(second, second_note)));
        assert!(!selected.contains(&(first, outside_note)));
        assert_eq!(selected.len(), 2);
    }

    #[test]
    fn off_range_notes_have_explicit_edge_markers() {
        let grid = Rect::from_min_size(Pos2::new(0.0, LANE_TOP), egui::vec2(1_000.0, 200.0));
        let high = Note::new(1.0, 1.0, 100, 0.8);
        let low = Note::new(1.0, 1.0, 20, 0.8);
        let high_rect = arrange_note_display_rect(grid, 0, &high, 110.0, 64.0);
        let low_rect = arrange_note_display_rect(grid, 0, &low, 110.0, 64.0);
        assert_eq!(high_rect.size(), egui::vec2(10.0, 10.0));
        assert_eq!(low_rect.size(), egui::vec2(10.0, 10.0));
        assert!(high_rect.center().y < LANE_TOP + 10.0);
        assert!(low_rect.center().y > LANE_TOP + 64.0 - 10.0);
    }
}
