//! Shared factory/custom instrument browser and project-local preset dialogs.
//!
//! Browser selection is a candidate only: nothing in the project changes until
//! the user explicitly chooses Load or Add track. Custom definitions live in
//! the Project so they participate in save/load and undo, while every track
//! keeps an embedded instrument copy for independent playback.

use super::widgets;
use super::*;
use crate::theme;
use cadence_core::{
    AdditiveParams, DrumParams, FilterMode, FmParams, InstrumentKind, PluckParams, SynthParams,
    Waveform,
};
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Layout, Margin, Pos2, RichText, Sense, Stroke, StrokeKind,
};
use std::ops::RangeInclusive;

#[derive(Clone)]
struct LibraryItem {
    entry: LibraryEntry,
    instrument: Instrument,
    category: String,
    description: String,
}

impl CustomFamily {
    const ALL: [Self; 5] = [
        Self::Synth,
        Self::Fm,
        Self::Pluck,
        Self::Drums,
        Self::Additive,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Synth => "Subtractive synth",
            Self::Fm => "FM synthesis",
            Self::Pluck => "Physical model",
            Self::Drums => "Drum synthesis",
            Self::Additive => "Additive synth",
        }
    }

    fn from_instrument(instrument: &Instrument) -> Self {
        match &instrument.kind {
            InstrumentKind::Synth(_) => Self::Synth,
            InstrumentKind::Fm(_) => Self::Fm,
            InstrumentKind::Pluck(_) => Self::Pluck,
            InstrumentKind::Drums(_) => Self::Drums,
            InstrumentKind::Additive(_) => Self::Additive,
        }
    }

    fn template(self) -> InstrumentPreset {
        match self {
            Self::Synth => InstrumentPreset::AnalogPad,
            Self::Fm => InstrumentPreset::VelvetKeys,
            Self::Pluck => InstrumentPreset::PluckedString,
            Self::Drums => InstrumentPreset::StudioDrums,
            Self::Additive => InstrumentPreset::TonewheelOrgan,
        }
    }
}

impl CadenceApp {
    pub(crate) fn open_library(&mut self, mode: LibraryMode) {
        self.library_mode = mode;
        self.library_open = true;
        self.library_delete = None;
        self.library_query.clear();
        self.library_filter = LibraryFilter::All;
        let current_source = match mode {
            LibraryMode::EditTrack(track_id) => self.project.track(track_id).and_then(|track| {
                track.instrument_source.clone().or_else(|| {
                    InstrumentPreset::ALL
                        .iter()
                        .copied()
                        .find(|preset| {
                            let factory = preset.instrument();
                            track.instrument_base.as_ref() == Some(&factory)
                                || (track.instrument_base.is_none() && track.instrument == factory)
                        })
                        .map(Self::factory_source)
                })
            }),
            LibraryMode::AddTrack => None,
        };
        self.library_entry = current_source
            .as_deref()
            .and_then(|source| {
                Self::source_factory(Some(source))
                    .map(LibraryEntry::Factory)
                    .or_else(|| Self::source_custom(Some(source)).map(LibraryEntry::Custom))
            })
            .or(Some(LibraryEntry::Factory(InstrumentPreset::AnalogPad)));
    }

    fn unique_preset_name(&self, base: &str) -> String {
        let base = if base.trim().is_empty() {
            "Custom Instrument"
        } else {
            base.trim()
        };
        let name_taken = |candidate: &str| {
            self.project
                .user_presets
                .iter()
                .any(|preset| preset.instrument.name.eq_ignore_ascii_case(candidate))
        };
        if !name_taken(base) {
            return base.to_string();
        }
        (2..1_000)
            .map(|index| format!("{base} {index}"))
            .find(|candidate| !name_taken(candidate))
            .unwrap_or_else(|| format!("{base} {}", self.project.user_presets.len() + 1))
    }

    pub(crate) fn open_custom_dialog(
        &mut self,
        mode: CustomDialogMode,
        instrument: Option<Instrument>,
    ) {
        let existing = match mode {
            CustomDialogMode::Update(id) | CustomDialogMode::Rename(id) => self
                .project
                .user_preset(id)
                .map(|preset| preset.instrument.clone()),
            _ => None,
        };
        let template = InstrumentPreset::AnalogPad;
        let snapshot = match mode {
            CustomDialogMode::New => Some(instrument.unwrap_or_else(|| template.instrument())),
            _ => instrument.or_else(|| existing.clone()),
        };
        let name = match mode {
            CustomDialogMode::New => {
                self.unique_preset_name(&format!("{} Custom", template.label()))
            }
            CustomDialogMode::SaveInstrument => {
                let base = snapshot
                    .as_ref()
                    .map(|instrument| {
                        if instrument.name.trim().is_empty() {
                            "Custom Instrument".to_string()
                        } else {
                            format!("{} Custom", instrument.name)
                        }
                    })
                    .unwrap_or_else(|| "Custom Instrument".to_string());
                self.unique_preset_name(&base)
            }
            CustomDialogMode::Update(_) | CustomDialogMode::Rename(_) => existing
                .as_ref()
                .or(snapshot.as_ref())
                .map(|instrument| instrument.name.clone())
                .unwrap_or_else(|| "Custom Instrument".to_string()),
        };
        if matches!(
            mode,
            CustomDialogMode::Update(_) | CustomDialogMode::Rename(_)
        ) && snapshot.is_none()
        {
            self.status = "That custom preset no longer exists".into();
            return;
        }
        self.custom_dialog_return_to_library = self.library_open;
        self.library_open = false;
        self.custom_dialog_mode = mode;
        self.custom_dialog_name = name;
        self.custom_dialog_family = snapshot
            .as_ref()
            .map(CustomFamily::from_instrument)
            .unwrap_or(CustomFamily::Synth);
        self.custom_dialog_template = template;
        self.custom_dialog_instrument = snapshot;
        self.custom_dialog_error = None;
        self.custom_dialog_open = true;
        self.library_delete = None;
    }

    pub(crate) fn show_library_dialogs(&mut self, context: &egui::Context) {
        if self.library_open {
            let mut open = self.library_open;
            let mut close = false;
            let viewport = context.viewport_rect();
            let size = egui::vec2(
                (viewport.width() * 0.88).clamp(720.0, 1080.0),
                (viewport.height() * 0.84).clamp(480.0, 680.0),
            );
            let position = viewport.center() - size * 0.5;
            egui::Window::new("Instrument library")
                .open(&mut open)
                .frame(theme::window_frame())
                .collapsible(false)
                .default_pos(position)
                .default_size(size)
                .min_size(egui::vec2(680.0, 440.0))
                .show(context, |ui| self.show_library_window(ui, &mut close));
            if close || !open {
                self.library_open = false;
                self.library_delete = None;
            }
        }

        if self.custom_dialog_open {
            let mut open = self.custom_dialog_open;
            let mut close = false;
            let viewport = context.viewport_rect();
            let creating = self.custom_dialog_mode == CustomDialogMode::New;
            let size = if creating {
                egui::vec2(
                    (viewport.width() * 0.82).clamp(640.0, 820.0),
                    (viewport.height() * 0.88).clamp(540.0, 680.0),
                )
            } else {
                egui::vec2(440.0, 250.0)
            };
            let position = viewport.center() - size * 0.5;
            let title = match self.custom_dialog_mode {
                CustomDialogMode::New => "Custom instrument studio",
                CustomDialogMode::SaveInstrument => "Save as custom instrument",
                CustomDialogMode::Update(_) => "Update custom instrument",
                CustomDialogMode::Rename(_) => "Rename custom instrument",
            };
            egui::Window::new(title)
                .open(&mut open)
                .frame(theme::window_frame())
                .default_pos(position)
                .default_size(size)
                .min_size(if creating {
                    egui::vec2(640.0, 540.0)
                } else {
                    size
                })
                .resizable(creating)
                .collapsible(false)
                .show(context, |ui| self.show_custom_dialog(ui, &mut close));
            if close || !open {
                self.custom_dialog_open = false;
                self.custom_dialog_error = None;
                self.custom_dialog_instrument = None;
                let return_to_library = self.custom_dialog_return_to_library;
                self.custom_dialog_return_to_library = false;
                if return_to_library {
                    self.library_open = true;
                }
            }
        }
    }

    fn library_items(&self) -> Vec<LibraryItem> {
        let mut items: Vec<LibraryItem> = InstrumentPreset::ALL
            .iter()
            .copied()
            .map(|preset| LibraryItem {
                entry: LibraryEntry::Factory(preset),
                instrument: preset.instrument(),
                category: preset.category().to_string(),
                description: preset.description().to_string(),
            })
            .collect();
        items.extend(self.project.user_presets.iter().map(|preset| LibraryItem {
            entry: LibraryEntry::Custom(preset.id),
            instrument: preset.instrument.clone(),
            category: format!("Custom · {}", preset.instrument.kind.family_label()),
            description: format!(
                "Project custom preset · {} · loaded tracks keep an independent embedded copy.",
                preset.instrument.kind.family_label()
            ),
        }));
        items
    }

    fn selected_library_item(&self) -> Option<LibraryItem> {
        let entry = self.library_entry?;
        self.library_items()
            .into_iter()
            .find(|item| item.entry == entry)
    }

    fn show_library_window(&mut self, ui: &mut egui::Ui, close: &mut bool) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let mode = self.library_mode;
        let title = match mode {
            LibraryMode::EditTrack(track_id) => self
                .project
                .track(track_id)
                .map(|track| format!("Choose a sound for “{}”", track.name))
                .unwrap_or_else(|| "Choose an instrument".to_string()),
            LibraryMode::AddTrack => "Choose an instrument for a new track".to_string(),
        };
        let subtitle = match mode {
            LibraryMode::EditTrack(_) => {
                "Select a sound, review it, then load it into this track. Notes, mixer settings, and track effects stay untouched."
            }
            LibraryMode::AddTrack => {
                "Select a sound, review it, then add it as a new track. You can shape it after creation."
            }
        };

        let all_items = self.library_items();
        let query = self.library_query.trim().to_lowercase();
        let items: Vec<LibraryItem> = all_items
            .iter()
            .filter(|item| {
                let filter_matches = match self.library_filter {
                    LibraryFilter::All => true,
                    LibraryFilter::Factory => matches!(item.entry, LibraryEntry::Factory(_)),
                    LibraryFilter::Custom => matches!(item.entry, LibraryEntry::Custom(_)),
                };
                let haystack = format!(
                    "{} {} {}",
                    item.instrument.name, item.category, item.description
                )
                .to_lowercase();
                filter_matches && (query.is_empty() || haystack.contains(&query))
            })
            .cloned()
            .collect();
        let factory_count = all_items
            .iter()
            .filter(|item| matches!(item.entry, LibraryEntry::Factory(_)))
            .count();
        let custom_count = all_items.len() - factory_count;
        if !items
            .iter()
            .any(|item| Some(item.entry) == self.library_entry)
        {
            self.library_entry = items.first().map(|item| item.entry);
        }

        theme::card_frame()
            .fill(theme::mix(theme::BG_RAISED, theme::BG_PANEL, 0.35))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                let total_w = ui.available_width();
                let action_w = 156.0;
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    ui.allocate_ui_with_layout(
                        egui::vec2((total_w - action_w - 12.0).max(220.0), 66.0),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(theme::section_text("SOUND BROWSER"));
                            ui.label(
                                RichText::new(title)
                                    .size(20.0)
                                    .strong()
                                    .variation("wght", 650.0)
                                    .color(theme::TEXT),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(subtitle).size(11.5).color(theme::FAINT),
                                )
                                .wrap(),
                            );
                        },
                    );
                    ui.allocate_ui_with_layout(
                        egui::vec2(action_w, 66.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            if widgets::action_button(
                                ui,
                                "+ New custom",
                                "Create a reusable project instrument",
                                false,
                                true,
                            )
                            .clicked()
                            {
                                self.open_custom_dialog(CustomDialogMode::New, None);
                            }
                        },
                    );
                });
            });
        ui.add_space(8.0);

        theme::card_frame()
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(theme::section_text("SEARCH"));
                    let reserve = if query.is_empty() { 390.0 } else { 450.0 };
                    let search_w = (ui.available_width() - reserve).clamp(160.0, 340.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.library_query)
                            .desired_width(search_w)
                            .hint_text("Search sounds, families, descriptions…"),
                    );
                    if !query.is_empty()
                        && widgets::small_button(ui, "Clear", "Clear the library search").clicked()
                    {
                        self.library_query.clear();
                    }
                    ui.add_space(4.0);
                    for (filter, label, count) in [
                        (LibraryFilter::All, "All".to_string(), all_items.len()),
                        (LibraryFilter::Factory, "Factory".to_string(), factory_count),
                        (LibraryFilter::Custom, "Custom".to_string(), custom_count),
                    ] {
                        let label = format!("{label} {count}");
                        if widgets::toggle(
                            ui,
                            self.library_filter == filter,
                            &label,
                            theme::SELECT,
                            26.0,
                            0.0,
                            "Filter the instrument library",
                        )
                        .clicked()
                        {
                            self.library_filter = filter;
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(theme::readout_text(
                            format!("{} shown", items.len()),
                            10.5,
                            theme::FAINT,
                        ));
                    });
                });
            });
        ui.add_space(8.0);

        let body_h = ui.available_height().max(160.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let total_w = ui.available_width();
            let list_w = if total_w < 820.0 { 300.0 } else { 340.0 };
            widgets::region(
                ui,
                "library_list_region",
                egui::vec2(list_w, body_h),
                Layout::top_down(Align::LEFT),
                |ui| {
                    ui.label(theme::section_text("SOUNDS"));
                    widgets::hsep(ui);
                    let scroll_h = (body_h - 22.0).max(80.0);
                    widgets::region(
                        ui,
                        "library_list_scroll_bounds",
                        egui::vec2(list_w, scroll_h),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("library_list_scroll")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.y = 4.0;
                                    if items.is_empty() {
                                        ui.add_space(20.0);
                                        ui.label(
                                            RichText::new("No instruments match this filter")
                                                .size(12.0)
                                                .color(theme::FAINT),
                                        );
                                    }
                                    for item in &items {
                                        ui.push_id(("library_item", item.entry), |ui| {
                                            let selected = self.library_entry == Some(item.entry);
                                            if library_item_row(ui, item, selected).clicked() {
                                                self.library_entry = Some(item.entry);
                                            }
                                        });
                                    }
                                });
                            widgets::fill(ui);
                        },
                    );
                    widgets::fill(ui);
                },
            );
            widgets::vsep(ui);

            let details_w = ui.available_width().max(280.0);
            let selected = self.selected_library_item();
            let confirming_delete = selected.as_ref().is_some_and(|item| {
                matches!(item.entry, LibraryEntry::Custom(id) if self.library_delete == Some(id))
            });
            let footer_h = if selected.is_some() {
                if confirming_delete { 144.0 } else { 112.0 }
            } else {
                0.0
            };
            widgets::region(
                ui,
                "library_details_region",
                egui::vec2(details_w, body_h),
                Layout::top_down(Align::LEFT),
                |ui| {
                    let details_h = (body_h - footer_h - 1.0).max(80.0);
                    widgets::region(
                        ui,
                        "library_details_scroll_bounds",
                        egui::vec2(details_w, details_h),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("library_details_scroll")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    egui::Frame::new()
                                        .inner_margin(Margin::symmetric(14, 12))
                                        .show(ui, |ui| {
                                            if let Some(item) = selected.as_ref() {
                                                self.show_library_details(ui, item);
                                            } else {
                                                ui.add_space(36.0);
                                                ui.vertical_centered(|ui| {
                                                    ui.label(
                                                        RichText::new("No matching sounds")
                                                            .size(16.0)
                                                            .strong()
                                                            .color(theme::TEXT),
                                                    );
                                                    ui.label(
                                                        RichText::new(
                                                            "Clear the search or choose another filter.",
                                                        )
                                                        .size(12.0)
                                                        .color(theme::FAINT),
                                                    );
                                                    ui.add_space(8.0);
                                                    if widgets::small_button(
                                                        ui,
                                                        "Reset filters",
                                                        "Show every factory and custom instrument",
                                                    )
                                                    .clicked()
                                                    {
                                                        self.library_query.clear();
                                                        self.library_filter = LibraryFilter::All;
                                                    }
                                                });
                                            }
                                        });
                                });
                            widgets::fill(ui);
                        },
                    );
                    if footer_h > 0.0 {
                        widgets::hsep(ui);
                        widgets::region(
                            ui,
                            "library_actions_region",
                            egui::vec2(details_w, footer_h),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                egui::Frame::new()
                                    .inner_margin(Margin::symmetric(14, 6))
                                    .show(ui, |ui| {
                                        ui.spacing_mut().item_spacing.y = 4.0;
                                        if let Some(item) = selected.as_ref() {
                                            self.show_library_actions(ui, item, close);
                                        }
                                    });
                                widgets::fill(ui);
                            },
                        );
                    }
                    widgets::fill(ui);
                },
            );
        });
    }

    fn show_library_details(&mut self, ui: &mut egui::Ui, item: &LibraryItem) {
        let custom_id = match item.entry {
            LibraryEntry::Custom(id) => Some(id),
            LibraryEntry::Factory(_) => None,
        };
        let accent = family_color(&item.instrument);
        ui.horizontal(|ui| {
            widgets::status_dot(ui, accent, "Instrument family");
            ui.label(theme::section_text(if custom_id.is_some() {
                "PROJECT CUSTOM"
            } else {
                "FACTORY PRESET"
            }));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(item.instrument.kind.family_label())
                        .size(10.5)
                        .strong()
                        .color(accent),
                );
            });
        });
        ui.add_space(6.0);
        ui.label(
            RichText::new(&item.instrument.name)
                .size(26.0)
                .strong()
                .variation("wght", 650.0)
                .color(theme::TEXT),
        );
        let category = if item.category == item.instrument.kind.family_label() {
            item.category.clone()
        } else {
            format!(
                "{}  ·  {}",
                item.category,
                item.instrument.kind.family_label()
            )
        };
        ui.label(RichText::new(category).size(12.5).color(accent));
        ui.add_space(12.0);
        theme::card_frame()
            .fill(theme::BG_PANEL)
            .inner_margin(Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(&item.description)
                            .size(13.0)
                            .color(theme::MUTED),
                    )
                    .wrap(),
                );
            });
        ui.add_space(10.0);
        ui.columns(2, |cols| {
            library_fact(
                &mut cols[0],
                "FAMILY",
                item.instrument.kind.family_label(),
                accent,
            );
            library_fact(
                &mut cols[1],
                "OUTPUT",
                &theme::format_db(instrument_volume(&item.instrument)),
                accent,
            );
        });
        ui.add_space(14.0);
        ui.label(theme::section_text("WHAT LOADING CHANGES"));
        widgets::hsep(ui);
        ui.add_space(6.0);
        ui.add(
            egui::Label::new(
                RichText::new("Instrument parameters only. The candidate replaces the current sound when you explicitly choose Load.")
                    .size(12.0)
                    .color(theme::MUTED),
            )
            .wrap(),
        );
        ui.add_space(6.0);
        ui.add(
            egui::Label::new(
                RichText::new("Notes, track name/color, mixer settings, and Track Effects are preserved. Undo remains available.")
                    .size(11.5)
                    .color(theme::FAINT),
            )
            .wrap(),
        );

        if let (LibraryMode::EditTrack(track_id), Some(id)) = (self.library_mode, custom_id) {
            let source = Self::custom_source(id);
            let current = self
                .project
                .track(track_id)
                .filter(|track| track.instrument_source.as_deref() == Some(source.as_str()));
            if let Some(track) = current {
                let instrument = track.instrument.clone();
                ui.add_space(10.0);
                if widgets::small_button(
                    ui,
                    "Update library preset from this track",
                    "Replace the library definition with this track's current edited sound",
                )
                .clicked()
                {
                    self.open_custom_dialog(CustomDialogMode::Update(id), Some(instrument));
                }
            }
        }
        ui.add_space(12.0);
        ui.add(
            egui::Label::new(
                RichText::new("Custom presets are stored inside this .cadence project. Press Ctrl+S to save them to disk; no external asset files are required.")
                    .size(10.5)
                    .color(theme::FAINT),
            )
            .wrap(),
        );
    }

    fn show_library_actions(&mut self, ui: &mut egui::Ui, item: &LibraryItem, close: &mut bool) {
        let custom_id = match item.entry {
            LibraryEntry::Custom(id) => Some(id),
            LibraryEntry::Factory(_) => None,
        };
        let primary = match self.library_mode {
            LibraryMode::EditTrack(_) => "Load into selected track",
            LibraryMode::AddTrack => "+ Add new track",
        };
        let action_w = ui.available_width().max(180.0);
        if widgets::action_button_width(
            ui,
            primary,
            "Commit this candidate; the previous state remains available through Undo",
            true,
            true,
            action_w,
        )
        .clicked()
        {
            self.apply_library_entry(item.entry);
            *close = true;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if widgets::small_button(
                ui,
                "Save as custom",
                "Copy this sound into the project library",
            )
            .clicked()
            {
                self.open_custom_dialog(
                    CustomDialogMode::SaveInstrument,
                    Some(item.instrument.clone()),
                );
            }
            if let Some(id) = custom_id {
                if widgets::small_button(ui, "Rename", "Rename this custom preset").clicked() {
                    self.open_custom_dialog(CustomDialogMode::Rename(id), None);
                }
                if widgets::small_button(
                    ui,
                    "Delete",
                    "Remove this preset from the project library",
                )
                .clicked()
                {
                    self.library_delete = Some(id);
                }
            }
        });

        if custom_id.is_some() && self.library_delete == custom_id {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Delete this custom preset?")
                        .size(11.5)
                        .strong()
                        .color(theme::WARNING),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button(RichText::new("Confirm delete").color(theme::WARNING))
                        .clicked()
                        && let Some(id) = custom_id
                    {
                        self.delete_custom_preset(id);
                        *close = true;
                    }
                    if widgets::small_button(ui, "Cancel", "Keep the custom preset").clicked() {
                        self.library_delete = None;
                    }
                });
            });
            ui.label(
                RichText::new("Tracks already using it keep their embedded sound. Undo restores the library entry.")
                    .size(10.5)
                    .color(theme::FAINT),
            );
        } else {
            ui.label(
                RichText::new(
                    "Ready when you are · loading preserves notes, mixer, and track effects",
                )
                .size(10.5)
                .color(theme::FAINT),
            );
        }
    }

    fn apply_library_entry(&mut self, entry: LibraryEntry) {
        self.library_entry = Some(entry);
        let Some(item) = self.selected_library_item() else {
            self.status = "That instrument is no longer available".into();
            return;
        };
        let source = match entry {
            LibraryEntry::Factory(preset) => Self::factory_source(preset),
            LibraryEntry::Custom(id) => Self::custom_source(id),
        };
        match self.library_mode {
            LibraryMode::AddTrack => {
                self.add_track_instrument(item.instrument.clone(), source, &item.instrument.name);
                let _ = self.live_tx.send(LiveEvent::AllNotesOff);
            }
            LibraryMode::EditTrack(track_id) => {
                let Some(track) = self.project.track(track_id).cloned() else {
                    self.status = "Select a track before loading an instrument".into();
                    return;
                };
                let mut next = self.project.clone();
                let Some(destination) = next.track_mut(track_id) else {
                    return;
                };
                destination.instrument = item.instrument.clone();
                destination.instrument_base = Some(item.instrument.clone());
                destination.instrument_source = Some(source);
                self.checkpoint();
                self.project = next;
                self.after_project_replace();
                self.status = format!(
                    "Loaded {} into {} — notes and mixer preserved",
                    item.instrument.name, track.name
                );
            }
        }
        self.library_entry = Some(entry);
    }

    fn show_custom_dialog(&mut self, ui: &mut egui::Ui, close: &mut bool) {
        ui.spacing_mut().item_spacing.y = 8.0;
        let mode = self.custom_dialog_mode;
        if mode == CustomDialogMode::New {
            self.show_custom_studio(ui, close);
            return;
        }
        ui.label(
            RichText::new(match mode {
                CustomDialogMode::New => {
                    "Start with a synthesis family, then shape it in the Instrument editor."
                }
                CustomDialogMode::SaveInstrument => {
                    "Save an independent copy of this sound in the project library."
                }
                CustomDialogMode::Update(_) => {
                    "Replace the library definition only. Existing tracks keep their embedded sound; load the preset again to apply it."
                }
                CustomDialogMode::Rename(_) => {
                    "Change only the library name. Existing tracks keep their embedded name and sound."
                }
            })
            .size(12.0)
            .color(theme::MUTED),
        );
        ui.horizontal(|ui| {
            ui.label(theme::section_text("Name"));
            ui.add(
                egui::TextEdit::singleline(&mut self.custom_dialog_name)
                    .desired_width(280.0)
                    .hint_text("My instrument"),
            );
        });
        if mode == CustomDialogMode::New {
            ui.horizontal(|ui| {
                ui.label(theme::section_text("Family"));
                egui::ComboBox::from_id_salt("custom_instrument_family")
                    .selected_text(self.custom_dialog_family.label())
                    .width(240.0)
                    .show_ui(ui, |ui| {
                        for family in CustomFamily::ALL {
                            ui.selectable_value(
                                &mut self.custom_dialog_family,
                                family,
                                family.label(),
                            );
                        }
                    });
            });
        }
        if let Some(error) = &self.custom_dialog_error {
            ui.label(RichText::new(error).size(11.5).color(theme::WARNING));
        }
        ui.label(
            RichText::new(
                "The preset is saved inside this project and can be reused on any track.",
            )
            .size(11.0)
            .color(theme::FAINT),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if widgets::tool_button(ui, "Cancel", "Close without changing the library").clicked() {
                *close = true;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = match mode {
                    CustomDialogMode::New => "Create preset",
                    CustomDialogMode::SaveInstrument => "Save preset",
                    CustomDialogMode::Update(_) => "Update preset",
                    CustomDialogMode::Rename(_) => "Rename preset",
                };
                if widgets::action_button(
                    ui,
                    label,
                    "Validate and save this custom preset",
                    true,
                    true,
                )
                .clicked()
                    && self.submit_custom_dialog()
                {
                    *close = true;
                }
            });
        });
    }

    fn select_custom_template(&mut self, preset: InstrumentPreset) {
        let previous_default = format!("{} Custom", self.custom_dialog_template.label());
        if self.custom_dialog_name.trim().is_empty()
            || self.custom_dialog_name.trim() == previous_default
        {
            self.custom_dialog_name =
                self.unique_preset_name(&format!("{} Custom", preset.label()));
        }
        let instrument = preset.instrument();
        self.custom_dialog_family = CustomFamily::from_instrument(&instrument);
        self.custom_dialog_template = preset;
        self.custom_dialog_instrument = Some(instrument);
        self.custom_dialog_error = None;
    }

    fn show_custom_studio(&mut self, ui: &mut egui::Ui, close: &mut bool) {
        let width = ui.available_width();
        let footer_h = 70.0;
        let body_h = (ui.available_height() - footer_h).max(160.0);
        widgets::region(
            ui,
            "custom_studio_body",
            egui::vec2(width, body_h),
            Layout::top_down(Align::LEFT),
            |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("custom_studio_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 7.0;
                        ui.label(theme::section_text("1 · CHOOSE A STARTING SOUND"));
                        let mut family_choice = None;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for family in CustomFamily::ALL {
                                if ui
                                    .selectable_label(
                                        self.custom_dialog_family == family,
                                        family.label(),
                                    )
                                    .clicked()
                                {
                                    family_choice = Some(family);
                                }
                            }
                        });
                        if let Some(family) = family_choice {
                            self.select_custom_template(family.template());
                        }

                        let mut template_choice = None;
                        ui.horizontal(|ui| {
                            ui.label(theme::section_text("Template"));
                            egui::ComboBox::from_id_salt("custom_studio_template")
                                .selected_text(self.custom_dialog_template.label())
                                .width(300.0)
                                .show_ui(ui, |ui| {
                                    for preset in InstrumentPreset::ALL {
                                        if CustomFamily::from_instrument(&preset.instrument())
                                            != self.custom_dialog_family
                                        {
                                            continue;
                                        }
                                        if ui
                                            .selectable_label(
                                                self.custom_dialog_template == preset,
                                                preset.label(),
                                            )
                                            .clicked()
                                        {
                                            template_choice = Some(preset);
                                        }
                                    }
                                });
                        });
                        if let Some(preset) = template_choice {
                            self.select_custom_template(preset);
                        }
                        ui.label(
                            RichText::new(self.custom_dialog_template.description())
                                .size(12.0)
                                .color(theme::MUTED),
                        );
                        ui.horizontal(|ui| {
                            ui.label(theme::section_text("Name"));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.custom_dialog_name)
                                    .desired_width(320.0)
                                    .hint_text("My instrument"),
                            );
                        });
                        ui.separator();
                        ui.label(theme::section_text("2 · SHAPE THE SOUND"));
                        ui.label(
                            RichText::new(
                                "Double-click any value to restore the template setting. Preview is dry; nothing is committed until Create & load.",
                            )
                            .size(11.5)
                            .color(theme::FAINT),
                        );
                        self.show_custom_macros(ui);
                    });
                widgets::fill(ui);
            },
        );
        widgets::region(
            ui,
            "custom_studio_footer",
            egui::vec2(width, footer_h),
            Layout::top_down(Align::LEFT),
            |ui| {
                if let Some(error) = &self.custom_dialog_error {
                    ui.label(RichText::new(error).size(11.5).color(theme::WARNING));
                }
                ui.horizontal(|ui| {
                    if widgets::small_button(
                        ui,
                        "Preview",
                        "Audition this unsaved sound through the selected track without changing the project",
                    )
                    .clicked()
                    {
                        self.audition_custom_instrument();
                    }
                    if widgets::tool_button(ui, "Cancel", "Discard this draft").clicked() {
                        *close = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::action_button(
                            ui,
                            "Create & load",
                            "Save this preset and load it into the selected track or a new track",
                            true,
                            true,
                        )
                        .clicked()
                            && self.submit_custom_dialog()
                        {
                            *close = true;
                        }
                    });
                });
                widgets::fill(ui);
            },
        );
    }

    fn show_custom_macros(&mut self, ui: &mut egui::Ui) {
        let Some(mut instrument) = self.custom_dialog_instrument.clone() else {
            return;
        };
        let defaults = self.custom_dialog_template.instrument();
        ui.spacing_mut().item_spacing.x = 18.0;
        match (&mut instrument.kind, &defaults.kind) {
            (InstrumentKind::Synth(params), InstrumentKind::Synth(defaults)) => {
                ui.columns(2, |cols| {
                    creator_synth_tone(&mut cols[0], params, defaults);
                    creator_synth_envelope(&mut cols[1], params, defaults);
                });
            }
            (InstrumentKind::Fm(params), InstrumentKind::Fm(defaults)) => {
                ui.columns(2, |cols| {
                    creator_fm_tone(&mut cols[0], params, defaults);
                    creator_fm_envelope(&mut cols[1], params, defaults);
                });
            }
            (InstrumentKind::Pluck(params), InstrumentKind::Pluck(defaults)) => {
                ui.columns(2, |cols| {
                    creator_pluck(&mut cols[0], params, defaults);
                    cols[1].label(
                        RichText::new(
                            "Physical modeling excites a delayed string loop. Decay controls sustain time; Damping darkens repeated reflections; Brightness shapes the initial pick.",
                        )
                        .size(11.5)
                        .color(theme::FAINT),
                    );
                });
            }
            (InstrumentKind::Drums(params), InstrumentKind::Drums(defaults)) => {
                ui.columns(2, |cols| {
                    creator_drums(&mut cols[0], params, defaults);
                    cols[1].label(
                        RichText::new(
                            "The kit maps MIDI notes to synthesized kick, snare, clap, toms, hats, rim and cowbell. Preview uses C2 (MIDI 36) for the kick.",
                        )
                        .size(11.5)
                        .color(theme::FAINT),
                    );
                });
            }
            (InstrumentKind::Additive(params), InstrumentKind::Additive(defaults)) => {
                ui.columns(2, |cols| {
                    creator_additive_harmonics(&mut cols[0], params, defaults);
                    creator_additive_envelope(&mut cols[1], params, defaults);
                });
            }
            _ => {}
        }
        self.custom_dialog_instrument = Some(instrument);
    }

    fn audition_custom_instrument(&mut self) {
        let track_id = self
            .selected_track_id()
            .or_else(|| self.project.tracks.first().map(|track| track.id));
        let Some(track_id) = track_id else {
            self.status = "Add a track before previewing an instrument".into();
            return;
        };
        let Some(mut instrument) = self.custom_dialog_instrument.clone() else {
            return;
        };
        instrument.name = self.custom_dialog_name.trim().to_string();
        let pitch = if matches!(&instrument.kind, InstrumentKind::Drums(_)) {
            36
        } else {
            60
        };
        let track_name = self
            .project
            .track(track_id)
            .map(|track| track.name.clone())
            .unwrap_or_else(|| "selected track".into());
        let _ = self.live_tx.send(LiveEvent::AuditionInstrument {
            track_id,
            instrument: instrument.clone(),
            pitch,
            velocity: 0.82,
            duration_seconds: 1.2,
        });
        self.status = format!(
            "Previewing “{}” through {track_name} — project unchanged",
            instrument.name
        );
    }

    fn submit_custom_dialog(&mut self) -> bool {
        let mode = self.custom_dialog_mode;
        let name = self.custom_dialog_name.trim().to_string();
        if name.is_empty() {
            self.custom_dialog_error = Some("Enter a name for the custom preset".into());
            return false;
        }
        let mut instrument = match mode {
            CustomDialogMode::New => self
                .custom_dialog_instrument
                .clone()
                .unwrap_or_else(|| self.custom_dialog_template.instrument()),
            _ => self.custom_dialog_instrument.clone().unwrap_or_default(),
        };
        instrument.name = name;
        let track_instrument = instrument.clone();
        let mut next = self.project.clone();
        let result: Result<u64, cadence_core::ProjectError> = match mode {
            CustomDialogMode::New | CustomDialogMode::SaveInstrument => {
                next.add_user_preset(instrument)
            }
            CustomDialogMode::Update(id) | CustomDialogMode::Rename(id) => {
                next.update_user_preset(id, instrument).map(|()| id)
            }
        };
        match result {
            Ok(id) => {
                let mut selected_track = None;
                if mode == CustomDialogMode::New {
                    let source = Self::custom_source(id);
                    match self.library_mode {
                        LibraryMode::AddTrack => {
                            let track_id = next.add_track(track_instrument.clone());
                            if let Some(track) = next.track_mut(track_id) {
                                track.instrument_base = Some(track_instrument.clone());
                                track.instrument_source = Some(source);
                            }
                            selected_track = Some(track_id);
                        }
                        LibraryMode::EditTrack(track_id) => {
                            let Some(track) = next.track_mut(track_id) else {
                                self.custom_dialog_error =
                                    Some("Select a track before loading this instrument".into());
                                return false;
                            };
                            track.instrument = track_instrument.clone();
                            track.instrument_base = Some(track_instrument.clone());
                            track.instrument_source = Some(source);
                            selected_track = Some(track_id);
                        }
                    }
                }
                let saved_name = next
                    .user_preset(id)
                    .map(|preset| preset.instrument.name.clone())
                    .unwrap_or_default();
                if mode == CustomDialogMode::New {
                    self.custom_dialog_return_to_library = false;
                }
                self.checkpoint();
                self.project = next;
                self.library_entry = Some(LibraryEntry::Custom(id));
                self.library_delete = None;
                self.custom_dialog_open = false;
                self.custom_dialog_error = None;
                if let Some(track_id) = selected_track {
                    self.selected_track = Some(track_id);
                    self.clear_note_selection();
                    self.dock_tab = DockTab::Instrument;
                    self.dock_open = true;
                    self.library_open = false;
                }
                self.after_project_replace();
                self.status = if mode == CustomDialogMode::New {
                    format!(
                        "Created “{saved_name}” and loaded it — play MIDI or double-click to add notes · Ctrl+S to save"
                    )
                } else {
                    match mode {
                        CustomDialogMode::SaveInstrument => format!(
                            "Saved “{saved_name}” in the project library · Ctrl+S to save the file"
                        ),
                        CustomDialogMode::Update(_) => format!(
                            "Updated “{saved_name}” in the library — existing tracks unchanged · Ctrl+S to save"
                        ),
                        CustomDialogMode::Rename(_) => format!(
                            "Renamed “{saved_name}” in the library — existing tracks unchanged · Ctrl+S to save"
                        ),
                        CustomDialogMode::New => unreachable!(),
                    }
                };
                true
            }
            Err(error) => {
                self.custom_dialog_error = Some(error.to_string());
                false
            }
        }
    }

    fn delete_custom_preset(&mut self, id: u64) {
        let mut next = self.project.clone();
        if !next.remove_user_preset(id) {
            self.status = "That custom preset no longer exists".into();
            return;
        }
        let source = Self::custom_source(id);
        for track in &mut next.tracks {
            if track.instrument_source.as_deref() == Some(source.as_str()) {
                track.instrument_source = None;
                track.instrument_base = Some(track.instrument.clone());
            }
        }
        self.checkpoint();
        self.project = next;
        self.library_entry = None;
        self.library_delete = None;
        self.after_project_replace();
        self.status =
            "Custom preset deleted — loaded tracks keep their embedded sound · Ctrl+Z to undo"
                .into();
    }
}

fn family_color(instrument: &Instrument) -> Color32 {
    match &instrument.kind {
        InstrumentKind::Synth(_) => theme::SELECT,
        InstrumentKind::Fm(_) => theme::SOLO,
        InstrumentKind::Pluck(_) => theme::ACCENT,
        InstrumentKind::Drums(_) => theme::WARNING,
        InstrumentKind::Additive(_) => theme::OK,
    }
}

fn instrument_volume(instrument: &Instrument) -> f32 {
    match &instrument.kind {
        InstrumentKind::Synth(params) => params.volume,
        InstrumentKind::Fm(params) => params.volume,
        InstrumentKind::Pluck(params) => params.volume,
        InstrumentKind::Drums(params) => params.volume,
        InstrumentKind::Additive(params) => params.volume,
    }
}

fn paint_library_text(
    painter: &egui::Painter,
    text: &str,
    position: Pos2,
    font: FontId,
    color: Color32,
    max_width: f32,
) {
    let mut job = egui::text::LayoutJob::single_section(
        text.to_owned(),
        egui::text::TextFormat::simple(font, color),
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_width.max(20.0));
    let galley = painter.layout_job(job);
    painter.galley(position, galley, color);
}

/// Full-row browser selection: family identity, source, and selected state are
/// visible without making the user hit a small text-only target.
fn library_item_row(ui: &mut egui::Ui, item: &LibraryItem, selected: bool) -> egui::Response {
    let width = ui.available_width().max(180.0);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 54.0), Sense::click());
    let painter = ui.painter();
    let hovered = response.hovered();
    let accent = family_color(&item.instrument);
    let fill = if selected {
        theme::mix(theme::BG_RAISED, theme::SELECT_FILL, 0.55)
    } else if hovered {
        theme::BG_HOVER
    } else {
        theme::mix(theme::BG_PANEL, theme::BG_RAISED, 0.35)
    };
    painter.rect_filled(rect, theme::CORNER, fill);
    painter.rect_stroke(
        rect,
        theme::CORNER,
        if selected {
            Stroke::new(1.5, theme::SELECT)
        } else if hovered {
            Stroke::new(1.0, theme::LINE_STRONG)
        } else {
            theme::HAIRLINE
        },
        StrokeKind::Inside,
    );
    painter.line_segment(
        [
            Pos2::new(rect.left() + 3.0, rect.top() + 8.0),
            Pos2::new(rect.left() + 3.0, rect.bottom() - 8.0),
        ],
        Stroke::new(3.0, accent),
    );

    let text_w = rect.width() - 116.0;
    paint_library_text(
        painter,
        &item.instrument.name,
        Pos2::new(rect.left() + 13.0, rect.top() + 7.0),
        theme::semibold_font(13.0),
        theme::TEXT,
        text_w,
    );
    paint_library_text(
        painter,
        &item.category,
        Pos2::new(rect.left() + 13.0, rect.top() + 29.0),
        FontId::proportional(10.5),
        theme::FAINT,
        text_w,
    );
    let custom = matches!(item.entry, LibraryEntry::Custom(_));
    painter.text(
        Pos2::new(rect.right() - 10.0, rect.top() + 8.0),
        Align2::RIGHT_TOP,
        if custom { "CUSTOM" } else { "FACTORY" },
        theme::semibold_font(8.5),
        if selected { accent } else { theme::FAINT },
    );
    if selected {
        let center = Pos2::new(rect.right() - 16.0, rect.bottom() - 15.0);
        painter.circle_filled(center, 6.0, theme::SELECT);
        painter.line_segment(
            [
                Pos2::new(center.x - 2.8, center.y),
                Pos2::new(center.x - 0.6, center.y + 2.2),
            ],
            Stroke::new(1.4, theme::ACCENT_INK),
        );
        painter.line_segment(
            [
                Pos2::new(center.x - 0.6, center.y + 2.2),
                Pos2::new(center.x + 3.0, center.y - 2.6),
            ],
            Stroke::new(1.4, theme::ACCENT_INK),
        );
    }
    response.on_hover_text(&item.description)
}

fn library_fact(ui: &mut egui::Ui, label: &str, value: &str, accent: Color32) {
    theme::card_frame()
        .fill(theme::BG_PANEL)
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(theme::section_text(label));
            ui.label(RichText::new(value).size(12.5).strong().color(accent));
        });
}

fn creator_param<T: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut T,
    range: RangeInclusive<T>,
    logarithmic: bool,
    default: T,
    format: impl Fn(f64) -> String,
) {
    let _ = widgets::param_row(ui, label, value, range, logarithmic, default, format);
}

fn creator_seconds(value: f64) -> String {
    if value < 1.0 {
        format!("{:.0} ms", value * 1_000.0)
    } else {
        format!("{value:.2} s")
    }
}

fn creator_percent(value: f64) -> String {
    format!("{:.0}%", value * 100.0)
}

fn creator_synth_tone(ui: &mut egui::Ui, params: &mut SynthParams, defaults: &SynthParams) {
    ui.label(theme::section_text("OSCILLATOR"));
    ui.horizontal(|ui| {
        ui.label(theme::section_text("Waveform"));
        egui::ComboBox::from_id_salt("custom_creator_waveform")
            .selected_text(params.waveform.label())
            .show_ui(ui, |ui| {
                for waveform in Waveform::ALL {
                    ui.selectable_value(&mut params.waveform, waveform, waveform.label());
                }
            });
    });
    creator_param(
        ui,
        "Unison",
        &mut params.unison,
        1..=7,
        false,
        defaults.unison,
        |v| format!("{v:.0} voices"),
    );
    creator_param(
        ui,
        "Detune",
        &mut params.detune,
        0.0..=50.0,
        false,
        defaults.detune,
        |v| format!("{v:.1} ct"),
    );
    creator_param(
        ui,
        "Stereo",
        &mut params.stereo_spread,
        0.0..=1.0,
        false,
        defaults.stereo_spread,
        creator_percent,
    );
    ui.add_space(8.0);
    ui.label(theme::section_text("FILTER"));
    ui.horizontal(|ui| {
        ui.label(theme::section_text("Mode"));
        egui::ComboBox::from_id_salt("custom_creator_filter_mode")
            .selected_text(params.filter_mode.label())
            .show_ui(ui, |ui| {
                for mode in FilterMode::ALL {
                    ui.selectable_value(&mut params.filter_mode, mode, mode.label());
                }
            });
    });
    creator_param(
        ui,
        "Cutoff",
        &mut params.cutoff,
        40.0..=12_000.0,
        true,
        defaults.cutoff,
        |v| format!("{v:.0} Hz"),
    );
    creator_param(
        ui,
        "Resonance",
        &mut params.resonance,
        0.0..=1.0,
        false,
        defaults.resonance,
        creator_percent,
    );
    creator_param(
        ui,
        "Filter Env",
        &mut params.filter_env,
        0.0..=4.0,
        false,
        defaults.filter_env,
        |v| format!("{v:.2} oct"),
    );
}

fn creator_synth_envelope(ui: &mut egui::Ui, params: &mut SynthParams, defaults: &SynthParams) {
    ui.label(theme::section_text("ENVELOPE"));
    creator_param(
        ui,
        "Attack",
        &mut params.attack,
        0.001..=4.0,
        true,
        defaults.attack,
        creator_seconds,
    );
    creator_param(
        ui,
        "Decay",
        &mut params.decay,
        0.001..=20.0,
        true,
        defaults.decay,
        creator_seconds,
    );
    creator_param(
        ui,
        "Sustain",
        &mut params.sustain,
        0.0..=1.0,
        false,
        defaults.sustain,
        creator_percent,
    );
    creator_param(
        ui,
        "Release",
        &mut params.release,
        0.005..=8.0,
        true,
        defaults.release,
        creator_seconds,
    );
    ui.add_space(8.0);
    ui.label(theme::section_text("OUTPUT"));
    creator_param(
        ui,
        "Sub",
        &mut params.sub_level,
        0.0..=1.0,
        false,
        defaults.sub_level,
        creator_percent,
    );
    creator_param(
        ui,
        "Drive",
        &mut params.drive,
        0.0..=1.0,
        false,
        defaults.drive,
        creator_percent,
    );
    creator_param(
        ui,
        "Volume",
        &mut params.volume,
        0.0..=1.5,
        false,
        defaults.volume,
        creator_percent,
    );
}

fn creator_fm_tone(ui: &mut egui::Ui, params: &mut FmParams, defaults: &FmParams) {
    ui.label(theme::section_text("MODULATOR"));
    creator_param(
        ui,
        "Ratio",
        &mut params.ratio,
        0.1..=16.0,
        true,
        defaults.ratio,
        |v| format!("{v:.2}×"),
    );
    creator_param(
        ui,
        "Index",
        &mut params.index,
        0.0..=12.0,
        false,
        defaults.index,
        |v| format!("{v:.2}"),
    );
    creator_param(
        ui,
        "Index Decay",
        &mut params.index_decay,
        0.01..=6.0,
        true,
        defaults.index_decay,
        creator_seconds,
    );
    creator_param(
        ui,
        "Feedback",
        &mut params.feedback,
        0.0..=0.8,
        false,
        defaults.feedback,
        creator_percent,
    );
    creator_param(
        ui,
        "Tine",
        &mut params.tine,
        0.0..=1.0,
        false,
        defaults.tine,
        creator_percent,
    );
}

fn creator_fm_envelope(ui: &mut egui::Ui, params: &mut FmParams, defaults: &FmParams) {
    ui.label(theme::section_text("ENVELOPE"));
    creator_param(
        ui,
        "Attack",
        &mut params.attack,
        0.001..=4.0,
        true,
        defaults.attack,
        creator_seconds,
    );
    creator_param(
        ui,
        "Decay",
        &mut params.decay,
        0.001..=20.0,
        true,
        defaults.decay,
        creator_seconds,
    );
    creator_param(
        ui,
        "Sustain",
        &mut params.sustain,
        0.0..=1.0,
        false,
        defaults.sustain,
        creator_percent,
    );
    creator_param(
        ui,
        "Release",
        &mut params.release,
        0.005..=8.0,
        true,
        defaults.release,
        creator_seconds,
    );
    ui.add_space(8.0);
    ui.label(theme::section_text("OUTPUT"));
    creator_param(
        ui,
        "Volume",
        &mut params.volume,
        0.0..=1.5,
        false,
        defaults.volume,
        creator_percent,
    );
}

fn creator_pluck(ui: &mut egui::Ui, params: &mut PluckParams, defaults: &PluckParams) {
    ui.label(theme::section_text("STRING MODEL"));
    creator_param(
        ui,
        "Decay",
        &mut params.decay,
        0.05..=20.0,
        true,
        defaults.decay,
        creator_seconds,
    );
    creator_param(
        ui,
        "Damping",
        &mut params.damping,
        0.0..=0.85,
        false,
        defaults.damping,
        creator_percent,
    );
    creator_param(
        ui,
        "Brightness",
        &mut params.brightness,
        0.03..=0.98,
        false,
        defaults.brightness,
        creator_percent,
    );
    creator_param(
        ui,
        "Volume",
        &mut params.volume,
        0.0..=1.5,
        false,
        defaults.volume,
        creator_percent,
    );
}

fn creator_drums(ui: &mut egui::Ui, params: &mut DrumParams, defaults: &DrumParams) {
    ui.label(theme::section_text("KIT"));
    creator_param(
        ui,
        "Tone",
        &mut params.tone,
        0.0..=1.0,
        false,
        defaults.tone,
        creator_percent,
    );
    creator_param(
        ui,
        "Decay",
        &mut params.decay,
        0.1..=4.0,
        true,
        defaults.decay,
        |v| format!("{v:.2}×"),
    );
    creator_param(
        ui,
        "Volume",
        &mut params.volume,
        0.0..=1.5,
        false,
        defaults.volume,
        creator_percent,
    );
}

fn creator_additive_harmonics(
    ui: &mut egui::Ui,
    params: &mut AdditiveParams,
    defaults: &AdditiveParams,
) {
    ui.label(theme::section_text("HARMONIC PARTIALS"));
    for index in 0..params.harmonics.len() {
        creator_param(
            ui,
            &format!("H{}", index + 1),
            &mut params.harmonics[index],
            0.0..=1.0,
            false,
            defaults.harmonics[index],
            creator_percent,
        );
    }
}

fn creator_additive_envelope(
    ui: &mut egui::Ui,
    params: &mut AdditiveParams,
    defaults: &AdditiveParams,
) {
    ui.label(theme::section_text("ENVELOPE"));
    creator_param(
        ui,
        "Attack",
        &mut params.attack,
        0.001..=4.0,
        true,
        defaults.attack,
        creator_seconds,
    );
    creator_param(
        ui,
        "Decay",
        &mut params.decay,
        0.001..=20.0,
        true,
        defaults.decay,
        creator_seconds,
    );
    creator_param(
        ui,
        "Sustain",
        &mut params.sustain,
        0.0..=1.0,
        false,
        defaults.sustain,
        creator_percent,
    );
    creator_param(
        ui,
        "Release",
        &mut params.release,
        0.005..=8.0,
        true,
        defaults.release,
        creator_seconds,
    );
    ui.add_space(8.0);
    ui.label(theme::section_text("OUTPUT"));
    creator_param(
        ui,
        "Stereo",
        &mut params.stereo_spread,
        0.0..=1.0,
        false,
        defaults.stereo_spread,
        creator_percent,
    );
    creator_param(
        ui,
        "Volume",
        &mut params.volume,
        0.0..=1.5,
        false,
        defaults.volume,
        creator_percent,
    );
}
