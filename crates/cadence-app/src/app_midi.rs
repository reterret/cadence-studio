use super::widgets;
use super::*;
use crate::midi::parse_midi_packet;
use crate::recording::prepare_notes;
use crate::theme;
use midir::{Ignore, MidiInput};
use std::sync::atomic::Ordering;

impl CadenceApp {
    pub(crate) fn midi_take_active(&self) -> bool {
        self.record_session.is_some()
    }

    pub(crate) fn refresh_midi_ports(&mut self, announce: bool) {
        match MidiInput::new("Cadence Studio") {
            Ok(input) => {
                let mut ports = Vec::new();
                for port in input.ports() {
                    let id = port.id();
                    let name = input
                        .port_name(&port)
                        .unwrap_or_else(|_| "Unnamed MIDI input".to_string());
                    ports.push(MidiPortInfo { id, name });
                }
                let selected_missing = self
                    .midi_selected_port
                    .as_ref()
                    .is_some_and(|selected| !ports.iter().any(|port| &port.id == selected));
                self.midi_ports = ports;
                if selected_missing && self.midi_connection.is_some() {
                    self.disconnect_midi("MIDI input disappeared — input notes released");
                }
                if self
                    .midi_selected_port
                    .as_ref()
                    .is_none_or(|selected| !self.midi_ports.iter().any(|port| &port.id == selected))
                {
                    self.midi_selected_port = self.midi_ports.first().map(|port| port.id.clone());
                }
                self.midi_error = None;
                if announce {
                    self.status = if self.midi_ports.is_empty() {
                        "No MIDI inputs found — connect a keyboard and choose Refresh".into()
                    } else {
                        format!(
                            "Found {} MIDI input{} — choose a device and Connect",
                            self.midi_ports.len(),
                            if self.midi_ports.len() == 1 { "" } else { "s" }
                        )
                    };
                }
            }
            Err(error) => {
                self.midi_error = Some(format!("Could not initialize MIDI: {error}"));
                if announce {
                    self.status = format!("MIDI unavailable: {error}");
                }
            }
        }
    }

    pub(crate) fn connect_midi(&mut self) {
        if self.midi_connection.is_some() {
            self.disconnect_midi("MIDI input disconnected");
        }
        let port_id = self
            .midi_selected_port
            .clone()
            .or_else(|| self.midi_ports.first().map(|port| port.id.clone()));
        let Some(port_id) = port_id else {
            self.status = "Choose Refresh to find a MIDI keyboard first".into();
            return;
        };
        let result = (|| -> Result<(midir::MidiInputConnection<()>, String), String> {
            let mut input = MidiInput::new("Cadence Studio").map_err(|error| error.to_string())?;
            input.ignore(Ignore::All);
            let port = input.find_port_by_id(&port_id).ok_or_else(|| {
                "That MIDI input is no longer available; choose Refresh".to_string()
            })?;
            let name = input
                .port_name(&port)
                .unwrap_or_else(|_| "MIDI input".to_string());
            self.midi_generation = self.midi_generation.wrapping_add(1).max(1);
            let generation = self.midi_generation;
            self.midi_sequence.store(0, Ordering::Release);
            let queue = Arc::clone(&self.midi_input);
            let sequence = Arc::clone(&self.midi_sequence);
            let overflow = Arc::clone(&self.midi_overflow);
            let connection = input
                .connect(
                    &port,
                    "cadence-studio-input",
                    move |_timestamp, bytes, _| {
                        let Some(mut packet) = parse_midi_packet(generation, 0, bytes) else {
                            return;
                        };
                        packet.sequence = sequence.fetch_add(1, Ordering::AcqRel) + 1;
                        if queue.push(AudioInput::Midi(packet)).is_err() {
                            overflow.store(true, Ordering::Release);
                        }
                    },
                    (),
                )
                .map_err(|error| error.to_string())?;
            Ok((connection, name))
        })();
        match result {
            Ok((connection, name)) => {
                self.midi_connection = Some(connection);
                self.midi_selected_port = Some(port_id);
                self.midi_error = None;
                self.midi_route_generation = u64::MAX;
                self.sync_midi_route();
                self.status = format!("Connected “{name}” — play to audition the selected track");
            }
            Err(error) => {
                self.midi_connection = None;
                self.midi_error = Some(error.clone());
                self.status = format!("Could not connect MIDI input: {error}");
            }
        }
    }

    pub(crate) fn disconnect_midi(&mut self, message: &str) {
        self.midi_generation = self.midi_generation.wrapping_add(1).max(1);
        let generation = self.midi_generation;
        let _ = self.midi_input.push(AudioInput::Reset {
            generation,
            reason: ResetReason::Disconnect,
        });
        if let Some(connection) = self.midi_connection.take() {
            connection.close();
        }
        let _ = self.live_tx.send(LiveEvent::AllNotesOff);
        self.midi_last_input = None;
        self.midi_route_generation = u64::MAX;
        self.status = message.to_string();
    }

    pub(crate) fn shutdown_midi(&mut self) {
        self.midi_generation = self.midi_generation.wrapping_add(1).max(1);
        let generation = self.midi_generation;
        let _ = self.midi_input.push(AudioInput::Reset {
            generation,
            reason: ResetReason::User,
        });
        if let Some(connection) = self.midi_connection.take() {
            connection.close();
        }
        let _ = self.live_tx.send(LiveEvent::AllNotesOff);
    }

    fn sync_midi_route(&mut self) {
        let desired = InputRoute {
            track_id: self
                .record_session
                .as_ref()
                .map(|session| session.track_id)
                .or_else(|| self.selected_track_id()),
            channel: self.midi_channel,
        };
        if desired == self.midi_route && self.midi_route_generation == self.midi_generation {
            return;
        }
        match self.midi_input.push(AudioInput::SetRoute {
            route: desired,
            generation: self.midi_generation,
        }) {
            Ok(()) => {
                self.midi_route = desired;
                self.midi_route_generation = self.midi_generation;
            }
            Err(_) => {
                self.midi_error = Some("MIDI input queue is full; route was not changed".into())
            }
        }
    }

    pub(crate) fn toggle_recording(&mut self) {
        if self.midi_take_active() {
            self.request_record_stop();
            return;
        }
        if self.midi_connection.is_none() {
            self.status = "Connect a MIDI keyboard in the MIDI tab before recording".into();
            self.dock_tab = DockTab::Midi;
            self.dock_open = true;
            return;
        }
        if !self.record_armed {
            self.status = "Arm the selected track in the MIDI tab before recording".into();
            self.dock_tab = DockTab::Midi;
            self.dock_open = true;
            return;
        }
        let Some(track_id) = self.selected_track_id() else {
            self.status = "Select a track before recording MIDI".into();
            return;
        };
        if self.project.loop_enabled && self.project.loop_end > self.project.loop_start {
            let position = self.transport.position();
            if position < self.project.loop_start || position >= self.project.loop_end {
                self.transport.seek(self.project.loop_start);
            }
        }
        if !self.transport.is_playing() {
            self.transport.set_playing(true);
        }
        let session_id = self.next_record_session;
        self.next_record_session = self.next_record_session.wrapping_add(1).max(1);
        let timeline_id = self.transport.epoch();
        let generation = self.midi_generation;
        match self.midi_input.push(AudioInput::StartTake {
            session_id,
            timeline_id,
            track_id,
            channel: self.midi_channel,
            generation,
        }) {
            Ok(()) => {
                self.loop_drag = None;
                self.record_session = Some(RecordSession {
                    id: session_id,
                    timeline_id,
                    track_id,
                    snap: self.snap,
                    quantize: self.record_quantize,
                    loop_range: (self.project.loop_enabled
                        && self.project.loop_end > self.project.loop_start)
                        .then_some((self.project.loop_start, self.project.loop_end)),
                    notes: Vec::new(),
                });
                self.record_stop_requested = false;
                self.pending_transport = None;
                self.midi_route = InputRoute {
                    track_id: Some(track_id),
                    channel: self.midi_channel,
                };
                self.midi_route_generation = generation;
                let track_name = self
                    .project
                    .track(track_id)
                    .map(|track| track.name.clone())
                    .unwrap_or_else(|| "selected track".into());
                self.status = format!(
                    "Recording MIDI on {track_name} — play your keyboard · press Record again to stop"
                );
            }
            Err(_) => {
                self.status = "MIDI input queue is full — recording did not start".into();
            }
        }
    }

    fn request_record_stop(&mut self) {
        let Some(session) = self.record_session.as_ref() else {
            return;
        };
        if self.record_stop_requested {
            return;
        }
        let session_id = session.id;
        let generation = self.midi_generation;
        match self.midi_input.push(AudioInput::StopTake {
            session_id,
            generation,
        }) {
            Ok(()) => {
                self.record_stop_requested = true;
                self.status = "Finishing MIDI take — held notes are being closed…".into();
            }
            Err(_) => {
                self.status =
                    "MIDI input queue is full — choose Stop again to finish the take".into();
            }
        }
    }

    pub(crate) fn request_transport_action(&mut self, action: PendingTransport) {
        if self.midi_take_active() {
            self.pending_transport = Some(action);
            self.request_record_stop();
        } else {
            self.apply_transport_action(action);
        }
    }

    fn apply_transport_action(&mut self, action: PendingTransport) {
        match action {
            PendingTransport::Play => self.transport.set_playing(true),
            PendingTransport::Pause => {
                self.transport.set_playing(false);
                let _ = self.live_tx.send(LiveEvent::AllNotesOff);
            }
            PendingTransport::Stop => {
                self.transport.set_playing(false);
                self.transport.seek(0.0);
                let _ = self.live_tx.send(LiveEvent::AllNotesOff);
            }
            PendingTransport::Seek(position) => {
                self.transport.seek(position.max(0.0));
                let _ = self.live_tx.send(LiveEvent::AllNotesOff);
            }
        }
    }

    pub(crate) fn poll_midi(&mut self) {
        self.sync_midi_route();
        if self.pending_transport.is_some()
            && self.midi_take_active()
            && !self.record_stop_requested
        {
            self.request_record_stop();
        }
        if self.midi_overflow.load(Ordering::Acquire) {
            let generation = self.midi_generation;
            let reset = self.midi_input.push(AudioInput::Reset {
                generation,
                reason: ResetReason::Overflow,
            });
            if reset.is_ok() {
                self.midi_overflow.store(false, Ordering::Release);
                self.midi_error =
                    Some("MIDI input overflowed; input was reset to protect NoteOff events".into());
            } else {
                self.midi_error = Some("MIDI input queue is full; reset is pending".into());
            }
        }
        if self.record_overflow.load(Ordering::Acquire) {
            let generation = self.midi_generation;
            let reset = self.midi_input.push(AudioInput::Reset {
                generation,
                reason: ResetReason::Overflow,
            });
            if reset.is_ok() {
                self.record_overflow.store(false, Ordering::Release);
                self.record_session = None;
                self.loop_drag = None;
                self.record_stop_requested = false;
                self.midi_error =
                    Some("MIDI record queue overflowed; the take was discarded".into());
                if let Some(action) = self.pending_transport.take() {
                    self.apply_transport_action(action);
                }
            } else {
                self.midi_error = Some("MIDI record queue is full; reset is pending".into());
            }
        }
        while let Some(event) = self.midi_records.pop() {
            match event {
                RecordEvent::Note(note) => {
                    if let Some(session) = self.record_session.as_mut()
                        && session.id == note.session_id
                    {
                        self.midi_last_input = Some(format!(
                            "{} · {:.0}% velocity",
                            note_name(note.pitch),
                            note.velocity * 100.0
                        ));
                        session.notes.push(note);
                    }
                }
                RecordEvent::TakeStopped { session_id, reason } => {
                    if self
                        .record_session
                        .as_ref()
                        .is_some_and(|session| session.id == session_id)
                    {
                        self.finish_record_session(session_id, reason);
                    }
                }
            }
        }
    }

    fn finish_record_session(&mut self, session_id: u64, reason: TakeStopReason) {
        let Some(session) = self.record_session.take() else {
            return;
        };
        if session.id != session_id {
            return;
        }
        // A handle drag that began while recording was blocked, not armed.
        // Clear it at every take ending so holding the pointer cannot resume
        // an edit (or create per-frame undo checkpoints) without a new drag.
        self.loop_drag = None;
        self.record_stop_requested = false;
        let pending = self.pending_transport.take();
        if reason == TakeStopReason::Overflow {
            self.status = "MIDI take discarded after an input overflow — project unchanged".into();
        } else {
            match project_after_take(&self.project, &session) {
                Ok((_, 0)) => {
                    self.status = "MIDI take stopped — no valid notes captured".into();
                }
                Ok((next, inserted)) => {
                    self.checkpoint();
                    self.project = next;
                    self.after_project_replace();
                    let track_name = self
                        .project
                        .track(session.track_id)
                        .map(|track| track.name.clone())
                        .unwrap_or_else(|| "track".into());
                    self.status = format!(
                        "Recorded {inserted} MIDI note{} on {track_name} — one Ctrl+Z undoes the take",
                        if inserted == 1 { "" } else { "s" }
                    );
                }
                Err(error) => {
                    self.status = format!("MIDI take was not committed: {error}");
                }
            }
        }
        if reason == TakeStopReason::Loop {
            self.transport.set_playing(false);
            let _ = self.live_tx.send(LiveEvent::AllNotesOff);
        }
        if let Some(action) = pending {
            self.apply_transport_action(action);
        }
    }

    pub(crate) fn show_midi(&mut self, ui: &mut egui::Ui) {
        let recording = self.midi_take_active();
        let connected = self.midi_connection.is_some();
        let dense = ui.available_height() < 370.0;
        let width = ui.available_width();
        let content_w = width.min(1_000.0);
        let content_h = ui.available_height();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space((width - content_w) * 0.5);
            widgets::region(
                ui,
                "midi_panel_region",
                egui::vec2(content_w, content_h),
                Layout::top_down(Align::LEFT),
                |ui| {
        let out = egui::ScrollArea::vertical()
            .id_salt("midi_panel_scroll")
            .vertical_scroll_offset(self.midi_scroll)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(Margin::symmetric(18, 8))
                    .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = if dense { 4.0 } else { 8.0 };
                ui.add_space(if dense { 4.0 } else { 10.0 });
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("MIDI keyboard")
                            .size(20.0)
                            .strong()
                            .color(theme::TEXT),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(if connected { "CONNECTED" } else { "NOT CONNECTED" })
                                .size(11.0)
                                .strong()
                                .color(if connected { theme::OK } else { theme::FAINT }),
                        );
                    });
                });
                ui.label(
                    RichText::new("Connect a controller, audition the selected track, then record a quantized take.")
                        .size(12.0)
                        .color(theme::MUTED),
                );
                if let Some(error) = &self.midi_error {
                    ui.label(RichText::new(error).size(11.5).color(theme::WARNING));
                }
                midi_section_header(ui, "1", "Input device");
                let selected_name = self
                    .midi_selected_port
                    .as_ref()
                    .and_then(|selected| {
                        self.midi_ports
                            .iter()
                            .find(|port| &port.id == selected)
                            .map(|port| port.name.clone())
                    })
                    .unwrap_or_else(|| "Select MIDI input".into());
                let mut selected_port = self.midi_selected_port.clone();
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("midi_input_port")
                        .selected_text(selected_name)
                        .width(320.0)
                        .show_ui(ui, |ui| {
                            for port in &self.midi_ports {
                                if ui
                                    .selectable_label(
                                        selected_port.as_deref() == Some(port.id.as_str()),
                                        &port.name,
                                    )
                                    .clicked()
                                {
                                    selected_port = Some(port.id.clone());
                                }
                            }
                        });
                    if widgets::small_button(ui, "Refresh", "Rescan MIDI inputs; use after hot-plugging a device")
                        .clicked()
                    {
                        self.refresh_midi_ports(true);
                    }
                    let label = if connected { "Disconnect" } else { "Connect" };
                    if widgets::action_button(
                        ui,
                        label,
                        "Open or close the selected physical MIDI input",
                        !connected,
                        !self.midi_ports.is_empty() || connected,
                    )
                    .clicked()
                    {
                        if connected {
                            self.disconnect_midi("MIDI input disconnected — held notes released");
                        } else {
                            self.connect_midi();
                        }
                    }
                });
                if self.midi_ports.is_empty() {
                    ui.label(
                        RichText::new("No inputs found. Connect or power on your keyboard, then choose Refresh. Editing and audio export remain available.")
                            .size(11.5)
                            .color(theme::FAINT),
                    );
                }
                midi_section_header(ui, "2", "Input route");
                let track_name = self
                    .record_session
                    .as_ref()
                    .and_then(|session| self.project.track(session.track_id))
                    .or_else(|| self.selected_track_id().and_then(|id| self.project.track(id)))
                    .map(|track| track.name.clone())
                    .unwrap_or_else(|| "No track selected".into());
                ui.horizontal(|ui| {
                    ui.label(theme::section_text("Channel"));
                    let channel_label = self
                        .midi_channel
                        .map(|channel| (channel + 1).to_string())
                        .unwrap_or_else(|| "Omni".into());
                    egui::ComboBox::from_id_salt("midi_input_channel")
                        .selected_text(channel_label)
                        .width(90.0)
                        .show_ui(ui, |ui| {
                            if ui.selectable_label(self.midi_channel.is_none(), "Omni").clicked() {
                                self.midi_channel = None;
                            }
                            for channel in 0..16_u8 {
                                if ui
                                    .selectable_label(
                                        self.midi_channel == Some(channel),
                                        (channel + 1).to_string(),
                                    )
                                    .clicked()
                                {
                                    self.midi_channel = Some(channel);
                                }
                            }
                        });
                    ui.label(theme::section_text("Track"));
                    ui.label(
                        RichText::new(track_name)
                            .size(12.5)
                            .strong()
                            .color(theme::SELECT),
                    );
                });
                ui.add_enabled_ui(!recording, |ui| {
                    let armed = widgets::toggle(
                        ui,
                        self.record_armed,
                        "Arm selected track",
                        theme::SELECT,
                        26.0,
                        170.0,
                        "Allow Record to capture notes on the selected track",
                    );
                    if armed.clicked() {
                        self.record_armed = !self.record_armed;
                    }
                });
                if recording {
                    ui.label(
                        RichText::new("The take keeps its original track even if you select another track.")
                            .size(11.5)
                            .color(theme::FAINT),
                    );
                }
                midi_section_header(ui, "3", "Record");
                ui.horizontal(|ui| {
                    let quantize = widgets::toggle(
                        ui,
                        self.record_quantize,
                        "Quantize",
                        theme::SELECT,
                        26.0,
                        110.0,
                        "Quantize raw note starts and ends independently when the take commits",
                    );
                    if quantize.clicked() {
                        self.record_quantize = !self.record_quantize;
                    }
                    ui.label(theme::readout_text(
                        format!("Grid {}", snap_label(self.snap)),
                        11.5,
                        theme::MUTED,
                    ))
                    .on_hover_text("Uses the same Snap setting as Arrange and Piano Roll");
                });
                ui.horizontal(|ui| {
                    let label = if recording { "Stop recording" } else { "Record take" };
                    if widgets::record_button(ui, recording, label, "Start or stop a physical-MIDI take").clicked() {
                        self.toggle_recording();
                    }
                    if let Some(session) = &self.record_session {
                        ui.label(
                            RichText::new(format!(
                                "{} raw note{} captured",
                                session.notes.len(),
                                if session.notes.len() == 1 { "" } else { "s" }
                            ))
                            .size(12.0)
                            .color(theme::WARNING),
                        );
                    }
                });
                if let Some(last) = &self.midi_last_input {
                    ui.label(
                        RichText::new(format!("Last captured: {last}"))
                            .size(11.5)
                            .color(theme::MUTED),
                    );
                }
                midi_section_header(ui, "?", "How it works");
                ui.label(
                    RichText::new(
                        "• Notes audition while paused; recording starts the transport.\n• Note starts/ends are timestamped at audio-segment resolution, then quantized on commit.\n• Sustain (CC64), retrigger, All Notes Off and All Sound Off are handled.\n• Stop, Pause and Seek close held notes before moving the playhead.\n• The first loop wrap ends the take. One Ctrl+Z undoes the whole committed take.\n• Use Refresh after hot-plugging. This is not sample-accurate MIDI timing.",
                    )
                    .size(11.5)
                    .color(theme::FAINT),
                );
                    });
            });
        self.midi_scroll = out.state.clamped_offset().y;
                });
            });
    }
}

/// Shared numbered section band for the MIDI panel. It gives device, routing,
/// recording, and reference content the same hierarchy as the other docks
/// without changing any of their controls or scroll geometry.
fn midi_section_header(ui: &mut egui::Ui, number: &str, title: &str) {
    let width = ui.available_width().max(120.0);
    ui.push_id(("midi_section", number, title), |ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(width, 30.0),
            egui::Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let rect = ui.max_rect();
                let painter = ui.painter().clone();
                painter.rect_filled(
                    rect,
                    theme::CORNER,
                    theme::mix(theme::BG_PANEL, theme::BG_RAISED, 0.35),
                );
                painter.rect_stroke(
                    rect,
                    theme::CORNER,
                    theme::HAIRLINE,
                    egui::StrokeKind::Inside,
                );
                ui.add_space(8.0);
                let (badge, _) =
                    ui.allocate_exact_size(egui::vec2(20.0, 18.0), egui::Sense::hover());
                painter.rect_filled(badge, 4.0, theme::SELECT_FILL);
                painter.text(
                    badge.center(),
                    egui::Align2::CENTER_CENTER,
                    number,
                    egui::FontId::monospace(10.0),
                    theme::SELECT,
                );
                ui.label(
                    RichText::new(title)
                        .size(12.0)
                        .strong()
                        .variation("wght", 600.0)
                        .color(theme::TEXT),
                );
                widgets::fill(ui);
            },
        );
    });
}

fn project_after_take(
    project: &Project,
    session: &RecordSession,
) -> Result<(Project, usize), String> {
    let notes = prepare_notes(
        &session.notes,
        session.id,
        session.timeline_id,
        session.track_id,
        session.snap,
        session.quantize,
        session.loop_range,
    );
    if notes.is_empty() {
        return Ok((project.clone(), 0));
    }
    if project.track(session.track_id).is_none() {
        return Err("the recording track no longer exists".into());
    }
    let inserted = notes.len();
    let mut next = project.clone();
    for note in notes {
        next.add_note(
            session.track_id,
            note.start,
            note.duration,
            note.pitch,
            note.velocity,
        )
        .map_err(|error| error.to_string())?;
    }
    Ok((next, inserted))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(session_id: u64, timeline_id: u64, track_id: TrackId, start: f64, end: f64) -> RawNote {
        RawNote {
            session_id,
            timeline_id,
            track_id,
            gate_id: 1,
            raw_start: start,
            raw_end: end,
            pitch: 60,
            velocity: 0.8,
        }
    }

    fn session(track_id: TrackId, notes: Vec<RawNote>) -> RecordSession {
        RecordSession {
            id: 7,
            timeline_id: 3,
            track_id,
            snap: 0.25,
            quantize: true,
            loop_range: None,
            notes,
        }
    }

    #[test]
    fn take_commit_inserts_all_notes_without_mutating_the_source_project() {
        let project = Project::demo();
        let track_id = project.tracks[0].id;
        let original_count = project.track(track_id).unwrap().notes.len();
        let original = project.clone();
        let session = session(
            track_id,
            vec![
                raw(7, 3, track_id, 0.63, 0.88),
                raw(7, 3, track_id, 0.13, 0.38),
            ],
        );
        let (next, inserted) = project_after_take(&project, &session).unwrap();
        assert_eq!(inserted, 2);
        assert_eq!(project, original);
        assert_eq!(
            next.track(track_id).unwrap().notes.len(),
            original_count + 2
        );
        let original_ids: std::collections::BTreeSet<u64> = original
            .track(track_id)
            .unwrap()
            .notes
            .iter()
            .map(|note| note.id)
            .collect();
        let recorded: Vec<f64> = next
            .track(track_id)
            .unwrap()
            .notes
            .iter()
            .filter(|note| !original_ids.contains(&note.id))
            .map(|note| note.start)
            .collect();
        assert_eq!(recorded, vec![0.25, 0.75]);
    }

    #[test]
    fn stale_timeline_inserts_nothing() {
        let project = Project::demo();
        let track_id = project.tracks[0].id;
        let session = session(track_id, vec![raw(7, 99, track_id, 0.0, 1.0)]);
        let (next, inserted) = project_after_take(&project, &session).unwrap();
        assert_eq!(inserted, 0);
        assert_eq!(next, project);
    }

    #[test]
    fn missing_track_is_an_error_and_leaves_the_source_untouched() {
        let project = Project::demo();
        let original = project.clone();
        let session = session(999_999, vec![raw(7, 3, 999_999, 0.0, 1.0)]);
        assert!(project_after_take(&project, &session).is_err());
        assert_eq!(project, original);
    }
}
