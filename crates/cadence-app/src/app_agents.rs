//! Coding-agent launcher panel. Agent state is independent from the song,
//! undo history, audio engine, and MIDI recording state.

use super::{CadenceApp, widgets};
use crate::agents::{
    AgentEvent, AgentId, DetectionResult, LaunchResult, detect_all_agents, launch_agent,
    validate_workspace,
};
use crate::theme;
use eframe::egui::{self, Align, Color32, Layout, Pos2, RichText, Sense, Stroke, StrokeKind};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};

const CARD_H: f32 = 138.0;
const GRID_GAP: f32 = 10.0;

#[derive(Clone, Debug)]
enum DetectionView {
    Unknown,
    Checking,
    Installed(String),
    Missing,
    Error(String),
}

#[derive(Clone, Debug)]
enum LaunchView {
    Idle,
    Launching,
    Opened,
    Error(String),
}

pub(super) struct AgentPanelState {
    workspace: String,
    started: bool,
    detection_rx: Option<Receiver<AgentEvent>>,
    launch_rx: Vec<Receiver<AgentEvent>>,
    detection: [DetectionView; 6],
    launch: [LaunchView; 6],
}

impl AgentPanelState {
    pub(super) fn new() -> Self {
        Self {
            workspace: default_workspace().to_string_lossy().into_owned(),
            started: false,
            detection_rx: None,
            launch_rx: Vec::new(),
            detection: std::array::from_fn(|_| DetectionView::Unknown),
            launch: std::array::from_fn(|_| LaunchView::Idle),
        }
    }

    fn ensure_started(&mut self) {
        if !self.started {
            self.started = true;
            self.refresh();
        }
    }

    fn refresh(&mut self) {
        self.detection = std::array::from_fn(|_| DetectionView::Checking);
        let workspace = PathBuf::from(self.workspace.trim());
        self.detection_rx = Some(detect_all_agents(&workspace));
    }

    fn is_detecting(&self) -> bool {
        self.detection_rx.is_some()
    }

    fn launch(&mut self, id: AgentId) -> String {
        let index = agent_index(id);
        let workspace = PathBuf::from(self.workspace.trim());
        if let Err(error) = validate_workspace(&workspace) {
            self.launch[index] = LaunchView::Error(error.clone());
            return format!("{} was not launched: {error}", id.display_name());
        }
        self.launch[index] = LaunchView::Launching;
        self.launch_rx.push(launch_agent(id, workspace));
        format!(
            "Opening {} in a new terminal at {}",
            id.display_name(),
            self.workspace.trim()
        )
    }

    pub(super) fn poll(&mut self) -> Vec<String> {
        let mut events = Vec::new();
        let detection_was_active = self.detection_rx.is_some();
        let detection_open = self
            .detection_rx
            .as_ref()
            .map(|receiver| drain_events(receiver, &mut events))
            .unwrap_or(false);
        let detection_finished = detection_was_active && !detection_open;
        if !detection_open {
            self.detection_rx = None;
        }

        let mut index = 0;
        while index < self.launch_rx.len() {
            if drain_events(&self.launch_rx[index], &mut events) {
                index += 1;
            } else {
                self.launch_rx.remove(index);
            }
        }

        let mut messages = Vec::new();
        if detection_finished {
            messages.push("Agent detection complete".to_owned());
        }
        for event in events {
            match event {
                AgentEvent::DetectionFinished { id, result } => {
                    let index = agent_index(id);
                    self.detection[index] = match result {
                        DetectionResult::Installed { version } => DetectionView::Installed(version),
                        DetectionResult::Missing => DetectionView::Missing,
                        DetectionResult::Error(error) => DetectionView::Error(error),
                    };
                }
                AgentEvent::LaunchFinished { id, result } => {
                    let index = agent_index(id);
                    match result {
                        LaunchResult::Launched => {
                            self.launch[index] = LaunchView::Opened;
                            messages.push(format!(
                                "{} terminal opened — complete any sign-in in that window",
                                id.display_name()
                            ));
                        }
                        LaunchResult::Error(error) => {
                            self.launch[index] = LaunchView::Error(error.clone());
                            messages
                                .push(format!("{} was not launched: {error}", id.display_name()));
                        }
                    }
                }
            }
        }
        messages
    }
}

fn drain_events(receiver: &Receiver<AgentEvent>, events: &mut Vec<AgentEvent>) -> bool {
    loop {
        match receiver.try_recv() {
            Ok(event) => events.push(event),
            Err(TryRecvError::Empty) => return true,
            Err(TryRecvError::Disconnected) => return false,
        }
    }
}

fn agent_index(id: AgentId) -> usize {
    AgentId::ALL
        .iter()
        .position(|candidate| *candidate == id)
        .expect("every agent ID belongs to AgentId::ALL")
}

fn platform_launch_supported() -> bool {
    cfg!(any(target_os = "windows", target_os = "linux"))
}

fn default_workspace() -> PathBuf {
    if let Some(home) = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
    {
        let documents = home.join("Documents");
        if documents.is_dir() {
            return documents;
        }
        return home;
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn short_version(version: &str) -> String {
    let first_line = version.lines().next().unwrap_or("installed");
    let cleaned: String = first_line
        .chars()
        .filter(|character| !character.is_control())
        .collect();
    if cleaned.is_empty() {
        "installed".to_owned()
    } else {
        cleaned
    }
}

fn agent_color(id: AgentId) -> Color32 {
    match id {
        AgentId::Antigravity => Color32::from_rgb(130, 170, 255),
        AgentId::Codex => Color32::from_rgb(110, 214, 165),
        AgentId::ClaudeCode => Color32::from_rgb(224, 155, 106),
        AgentId::OpenCode => Color32::from_rgb(190, 155, 255),
        AgentId::Cline => Color32::from_rgb(100, 205, 225),
        AgentId::Vibe => Color32::from_rgb(240, 174, 74),
    }
}

fn agent_monogram(ui: &mut egui::Ui, id: AgentId) {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), Sense::hover());
    let color = agent_color(id);
    ui.painter().circle_filled(
        rect.center(),
        15.0,
        theme::tint(theme::BG_RAISED, color, 0.20),
    );
    ui.painter()
        .circle_stroke(rect.center(), 14.5, Stroke::new(1.0, color));
    let initial = id.display_name().chars().next().unwrap_or('?').to_string();
    ui.painter().text(
        Pos2::new(rect.center().x, rect.center().y + 0.5),
        egui::Align2::CENTER_CENTER,
        initial,
        theme::semibold_font(14.0),
        color,
    );
    response.on_hover_text(id.display_name());
}

impl CadenceApp {
    pub(crate) fn show_agents(&mut self, ui: &mut egui::Ui) {
        self.agents.ensure_started();
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;

            let width = ui.available_width();
            widgets::region(
                ui,
                "agents_header",
                egui::vec2(width, 72.0),
                Layout::top_down(Align::LEFT),
                |ui| {
                    ui.add_space(9.0);
                    ui.horizontal(|ui| {
                        ui.add_space(14.0);
                        ui.label(
                            RichText::new("Coding agents")
                                .size(20.0)
                                .strong()
                                .color(theme::TEXT),
                        );
                        ui.add_space(10.0);
                        ui.label(theme::section_text("6 local connectors"));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add_space(14.0);
                            let detecting = self.agents.is_detecting();
                            if widgets::action_button(
                                ui,
                                "Refresh",
                                if detecting {
                                    "Detection is already running"
                                } else {
                                    "Run each fixed --version command again"
                                },
                                false,
                                !detecting,
                            )
                            .clicked()
                            {
                                self.agents.refresh();
                                self.status = "Checking all six coding-agent CLIs…".into();
                            }
                        });
                    });
                    ui.add_space(3.0);
                    ui.horizontal(|ui| {
                        ui.add_space(14.0);
                        ui.label(
                            RichText::new(
                                "One click opens an installed CLI in a new terminal at your chosen workspace.",
                            )
                            .size(12.5)
                            .color(theme::MUTED),
                        );
                    });
                    widgets::fill(ui);
                },
            );
            widgets::hsep(ui);

            let width = ui.available_width();
            widgets::region(
                ui,
                "agents_workspace_bar",
                egui::vec2(width, 52.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    let rect = ui.max_rect();
                    ui.painter().rect_filled(
                        rect,
                        theme::CORNER,
                        theme::mix(theme::BG_PANEL, theme::BG_RAISED, 0.30),
                    );
                    ui.painter().rect_stroke(
                        rect,
                        theme::CORNER,
                        theme::HAIRLINE,
                        egui::StrokeKind::Inside,
                    );
                    ui.add_space(14.0);
                    ui.label(theme::section_text("Workspace"));
                    let field_w = (ui.available_width() - 112.0).max(120.0);
                    let mut workspace = self.agents.workspace.clone();
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut workspace)
                            .desired_width(field_w)
                            .hint_text("Folder containing the code this agent should work on")
                            .text_color(theme::TEXT),
                    );
                    if response.changed() {
                        self.agents.workspace = workspace;
                    }
                    response.on_hover_text("Existing folder used as the new terminal's working directory");
                    if widgets::action_button(
                        ui,
                        "Choose…",
                        "Choose the coding workspace folder",
                        false,
                        true,
                    )
                    .clicked()
                    {
                        let current = PathBuf::from(self.agents.workspace.trim());
                        let dialog = rfd::FileDialog::new();
                        let dialog = if current.is_dir() {
                            dialog.set_directory(current)
                        } else {
                            dialog
                        };
                        if let Some(path) = dialog.pick_folder() {
                            self.agents.workspace = path.to_string_lossy().into_owned();
                            self.status = format!(
                                "Coding workspace set to {}",
                                self.agents.workspace
                            );
                        }
                    }
                    widgets::fill(ui);
                },
            );

            let width = ui.available_width();
            widgets::region(
                ui,
                "agents_security_notice",
                egui::vec2(width, 30.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.add_space(14.0);
                    let notice = "New terminal · the agent can edit this workspace · sign-in and API keys stay in the CLI";
                    ui.add(
                        egui::Label::new(
                            RichText::new(notice).size(11.5).color(theme::FAINT),
                        )
                        .truncate()
                        .sense(Sense::hover()),
                    )
                    .on_hover_text("Cadence launches only the six fixed commands and never reads or stores agent credentials");
                    widgets::fill(ui);
                },
            );

            let body_h = ui.available_height();
            let width = ui.available_width();
            widgets::region(
                ui,
                "agents_card_region",
                egui::vec2(width, body_h),
                Layout::top_down(Align::LEFT),
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("agents_cards_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            let width = ui.available_width();
                            let columns = if width >= 1180.0 {
                                3
                            } else if width >= 700.0 {
                                2
                            } else {
                                1
                            };
                            let card_w = ((width - GRID_GAP * (columns - 1) as f32)
                                / columns as f32)
                                .max(240.0);
                            let rows = AgentId::ALL.len().div_ceil(columns);
                            for row in 0..rows {
                                let row_w = ui.available_width();
                                widgets::region(
                                    ui,
                                    ("agent_grid_row", row),
                                    egui::vec2(row_w, CARD_H),
                                    Layout::left_to_right(Align::LEFT),
                                    |ui| {
                                    ui.spacing_mut().item_spacing.x = GRID_GAP;
                                    for column in 0..columns {
                                        let index = row * columns + column;
                                        if index >= AgentId::ALL.len() {
                                            break;
                                        }
                                        let id = AgentId::ALL[index];
                                        ui.push_id(("agent_card", index), |ui| {
                                            ui.allocate_ui_with_layout(
                                                egui::vec2(card_w, CARD_H),
                                                Layout::top_down(Align::LEFT),
                                                |ui| {
                                                    let rect = ui.max_rect();
                                                    ui.painter().rect_filled(
                                                        rect,
                                                        theme::CORNER_LG,
                                                        theme::BG_RAISED,
                                                    );
                                                    ui.painter().rect_stroke(
                                                        rect,
                                                        theme::CORNER_LG,
                                                        theme::HAIRLINE,
                                                        StrokeKind::Inside,
                                                    );
                                                    let inner = rect.shrink(12.0);
                                                    let mut child = ui.new_child(
                                                        egui::UiBuilder::new()
                                                            .max_rect(inner)
                                                            .layout(Layout::top_down(Align::LEFT)),
                                                    );
                                                    self.show_agent_card(&mut child, id);
                                                    widgets::fill(&mut child);
                                                    widgets::fill(ui);
                                                },
                                            );
                                        });
                                    }
                                });
                                if row + 1 < rows {
                                    ui.add_space(GRID_GAP);
                                }
                            }
                        });
                    widgets::fill(ui);
                },
            );
            widgets::fill(ui);
        });
    }

    fn show_agent_card(&mut self, ui: &mut egui::Ui, id: AgentId) {
        let index = agent_index(id);
        let metadata = id.metadata();
        ui.horizontal(|ui| {
            agent_monogram(ui, id);
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(
                    RichText::new(metadata.display_name)
                        .size(14.5)
                        .strong()
                        .color(theme::TEXT),
                );
                ui.label(theme::readout_text(metadata.command, 11.0, theme::FAINT));
            });
        });
        ui.add_space(7.0);
        ui.add(
            egui::Label::new(
                RichText::new(metadata.description)
                    .size(12.0)
                    .color(theme::MUTED),
            )
            .truncate()
            .sense(Sense::hover()),
        )
        .on_hover_text(metadata.description);
        ui.add_space(9.0);

        let (status_color, status_text, launch_enabled) = match &self.agents.launch[index] {
            LaunchView::Launching => (theme::ACCENT, "Opening terminal…".to_owned(), false),
            LaunchView::Opened => (theme::OK, "Terminal opened".to_owned(), true),
            LaunchView::Error(_) => (theme::WARNING, "Launch failed".to_owned(), true),
            LaunchView::Idle => match &self.agents.detection[index] {
                DetectionView::Unknown => (theme::FAINT, "Not checked".to_owned(), true),
                DetectionView::Checking => (theme::FAINT, "Checking CLI…".to_owned(), false),
                DetectionView::Installed(version) => (
                    theme::OK,
                    format!("Ready · {}", short_version(version)),
                    true,
                ),
                DetectionView::Missing => (theme::WARNING, "CLI not found".to_owned(), false),
                DetectionView::Error(_) => (theme::WARNING, "Detection failed".to_owned(), true),
            },
        };
        let launch_supported = platform_launch_supported();
        let (status_color, status_text, launch_enabled) = if launch_supported {
            (status_color, status_text, launch_enabled)
        } else {
            (
                theme::FAINT,
                format!("Manual · run {}", id.command()),
                false,
            )
        };

        ui.horizontal_top(|ui| {
            let status_w = (ui.available_width() - 190.0).max(70.0);
            widgets::region(
                ui,
                ("agent_status", index),
                egui::vec2(status_w, 32.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    widgets::status_dot(ui, status_color, &status_text);
                    ui.add(
                        egui::Label::new(
                            RichText::new(&status_text).size(11.0).color(status_color),
                        )
                        .truncate()
                        .sense(Sense::hover()),
                    )
                    .on_hover_text(match &self.agents.launch[index] {
                        LaunchView::Error(error) => error.clone(),
                        _ => match &self.agents.detection[index] {
                            DetectionView::Error(error) => error.clone(),
                            DetectionView::Installed(version) => version.clone(),
                            _ => status_text.clone(),
                        },
                    });
                    widgets::fill(ui);
                },
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::action_button_width(
                    ui,
                    "Launch",
                    &if launch_supported {
                        format!(
                            "Open {} in a new terminal at {}",
                            id.display_name(),
                            self.agents.workspace
                        )
                    } else {
                        format!(
                            "Automatic launching is unavailable on this OS; run `{}` in a terminal at the selected workspace",
                            id.command()
                        )
                    },
                    false,
                    launch_enabled,
                    74.0,
                )
                .clicked()
                {
                    self.status = self.agents.launch(id);
                }
                let missing = matches!(&self.agents.detection[index], DetectionView::Missing);
                if widgets::small_button(
                    ui,
                    if missing { "Install" } else { "Docs" },
                    "Open the official installation and CLI documentation",
                )
                .clicked()
                {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(metadata.docs_url));
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::AgentPanelState;
    use std::sync::mpsc;

    #[test]
    fn completed_detection_clears_active_state_and_reports_completion() {
        let mut state = AgentPanelState::new();
        let (sender, receiver) = mpsc::channel();
        drop(sender);
        state.detection_rx = Some(receiver);

        let messages = state.poll();

        assert_eq!(messages, ["Agent detection complete"]);
        assert!(!state.is_detecting());
        assert!(state.detection_rx.is_none());
    }
}
