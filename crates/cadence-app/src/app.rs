#[path = "app_agents.rs"]
mod agents_panel;
#[path = "app_arrange.rs"]
mod arrange;
#[path = "app_editors.rs"]
mod editors;
#[path = "app_instrument.rs"]
mod instrument;
#[path = "app_library.rs"]
mod library;
#[path = "app_midi.rs"]
mod midi_panel;
#[path = "widgets.rs"]
mod widgets;

use crate::audio;
use crate::meter::MeterBank;
use crate::midi::{AudioInput, InputRoute, MidiPortInfo, RecordEvent, ResetReason, TakeStopReason};
use crate::recording::RawNote;
use crate::theme;
use crate::transport::Transport;
use arc_swap::ArcSwap;
use cadence_core::{Instrument, InstrumentPreset, Note, NoteId, Project, TrackId, note_name};
use cadence_dsp::{LiveEvent, render_project, wav::write_wav_24};
use crossbeam_queue::ArrayQueue;
use eframe::egui::{
    self, Align, CursorIcon, Key, Layout, Margin, Pos2, RichText, Sense, Stroke, Vec2,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};
use widgets::{RowResponse, TransportIcon};

/// Single command/title band: brand, project identity, file commands, engine
/// status and the borderless-window controls share one row.
pub const HEADER_H: f32 = 48.0;
pub const TRANSPORT_H: f32 = 64.0;
pub const STATUS_H: f32 = 24.0;
pub const TOOLBAR_H: f32 = 38.0;
pub const RULER_H: f32 = 28.0;
pub const ROLL_KEY_W: f32 = 72.0;
pub const ROLL_ROWS: usize = 49;
pub const ROLL_ROW_H: f32 = 22.0;
pub const MIN_PIXELS_PER_BEAT: f32 = 45.0;
pub const MAX_PIXELS_PER_BEAT: f32 = 240.0;
pub const VELOCITY_LANE_H: f32 = 56.0;
pub const DOCK_TAB_H: f32 = 40.0;
pub const SPLITTER_H: f32 = 5.0;
// Long enough for the demo pad's 420 ms attack to speak; the engine still
// releases the voice automatically, even if press and release share one frame.
pub(crate) const NOTE_AUDITION_SECONDS: f32 = 0.8;
pub const SNAP_VALUES: [(f64, &str); 5] = [
    (1.0, "1/4"),
    (0.5, "1/8"),
    (0.25, "1/16"),
    (0.125, "1/32"),
    (0.0625, "1/64"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockTab {
    PianoRoll,
    Instrument,
    Mixer,
    Midi,
    Agents,
}

impl DockTab {
    pub const ALL: [Self; 5] = [
        Self::PianoRoll,
        Self::Instrument,
        Self::Mixer,
        Self::Midi,
        Self::Agents,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::PianoRoll => "Piano Roll",
            Self::Instrument => "Instrument",
            Self::Mixer => "Mixer",
            Self::Midi => "MIDI",
            Self::Agents => "Agents",
        }
    }

    fn scope(self) -> &'static str {
        match self {
            Self::PianoRoll => "dock_piano_roll",
            Self::Instrument => "dock_instrument",
            Self::Mixer => "dock_mixer",
            Self::Midi => "dock_midi",
            Self::Agents => "dock_agents",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibraryMode {
    EditTrack(TrackId),
    AddTrack,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LibraryEntry {
    Factory(InstrumentPreset),
    Custom(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibraryFilter {
    All,
    Factory,
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CustomFamily {
    Synth,
    Fm,
    Pluck,
    Drums,
    Additive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CustomDialogMode {
    New,
    SaveInstrument,
    Update(u64),
    Rename(u64),
}

#[derive(Debug)]
struct RecordSession {
    id: u64,
    timeline_id: u64,
    track_id: TrackId,
    snap: f64,
    quantize: bool,
    loop_range: Option<(f64, f64)>,
    notes: Vec<RawNote>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum PendingTransport {
    Play,
    Pause,
    Stop,
    Seek(f64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragMode {
    Move,
    Resize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitZone {
    Body,
    Resize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoopEdge {
    Start,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderAction {
    None,
    Remove,
}

#[derive(Clone, Debug)]
pub struct NoteDrag {
    pub track_id: TrackId,
    pub note_id: NoteId,
    pub origin: Pos2,
    pub original: Note,
    pub mode: DragMode,
    /// Notes moved together when dragging an existing box selection. Piano
    /// Roll keeps this as None because its editor only moves one note.
    pub group: Option<Vec<(TrackId, NoteId, Note)>>,
}

#[derive(Clone, Copy, Debug)]
pub struct BoxSelect {
    pub origin: Pos2,
    pub current: Pos2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct HeldKey {
    key: Key,
    track_id: TrackId,
    pitch: u8,
}

fn project_shortcuts_allowed(text_focus: bool, agents_tab: bool) -> bool {
    !text_focus && !agents_tab
}

fn take_held_note_off(held_keys: &mut Vec<HeldKey>, key: Key) -> Option<LiveEvent> {
    let index = held_keys.iter().position(|held| held.key == key)?;
    let held = held_keys.remove(index);
    Some(LiveEvent::NoteOff {
        track_id: held.track_id,
        pitch: held.pitch,
    })
}

/// Collected edit signals for gesture-level undo: one checkpoint per drag
/// gesture or discrete change, never one per frame.
#[derive(Default)]
pub struct TxnFlags {
    pub changed: bool,
    pub discrete: bool,
    pub drag_started: bool,
    pub drag_stopped: bool,
    pub reset: bool,
}

impl TxnFlags {
    pub fn absorb(&mut self, response: RowResponse) {
        self.changed |= response.changed;
        self.drag_started |= response.drag_started;
        self.drag_stopped |= response.drag_stopped;
        self.reset |= response.reset;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct MeterChannelState {
    display: f32,
    peak: f32,
    peak_hold: f32,
    clip_latched: bool,
}

impl MeterChannelState {
    fn update(&mut self, level: f32, elapsed: f32) {
        update_meter_channel(
            &mut self.display,
            &mut self.peak,
            &mut self.peak_hold,
            &mut self.clip_latched,
            level,
            elapsed,
        );
    }

    fn reset(&mut self) {
        *self = Self::default();
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct TrackMeterState {
    channels: [MeterChannelState; 2],
}

fn update_meter_channel(
    display: &mut f32,
    peak: &mut f32,
    peak_hold: &mut f32,
    clip_latched: &mut bool,
    level: f32,
    elapsed: f32,
) {
    let level = if level.is_finite() {
        level.max(0.0)
    } else {
        0.0
    };
    if level >= 0.999 {
        *clip_latched = true;
    }
    if level >= *display {
        *display = level;
    } else {
        let release = 10.0_f32.powf(-24.0 * elapsed / 20.0);
        *display = (*display * release).max(level);
    }
    if level > 0.0 && level >= *peak {
        *peak = level;
        *peak_hold = 1.5;
    } else if *peak_hold > 0.0 {
        *peak_hold = (*peak_hold - elapsed).max(0.0);
    } else if *peak > level {
        let fall = 10.0_f32.powf(-12.0 * elapsed / 20.0);
        *peak = (*peak * fall).max(level);
    }
}

pub struct CadenceApp {
    project: Project,
    shared: Arc<ArcSwap<Project>>,
    transport: Arc<Transport>,
    live_tx: Sender<LiveEvent>,
    _stream: Option<cpal::Stream>,
    device_sample_rate: u32,
    audio_error: Option<String>,
    midi_input: Arc<ArrayQueue<AudioInput>>,
    midi_records: Arc<ArrayQueue<RecordEvent>>,
    midi_overflow: Arc<AtomicBool>,
    record_overflow: Arc<AtomicBool>,
    midi_sequence: Arc<AtomicU64>,
    midi_generation: u64,
    midi_connection: Option<midir::MidiInputConnection<()>>,
    midi_ports: Vec<MidiPortInfo>,
    midi_selected_port: Option<String>,
    midi_error: Option<String>,
    midi_channel: Option<u8>,
    midi_last_input: Option<String>,
    midi_route: InputRoute,
    midi_route_generation: u64,
    record_armed: bool,
    record_quantize: bool,
    record_session: Option<RecordSession>,
    record_stop_requested: bool,
    pending_transport: Option<PendingTransport>,
    next_record_session: u64,
    meters: Arc<ArcSwap<MeterBank>>,
    meter_display: f32,
    meter_peak: f32,
    meter_peak_hold: f32,
    last_meter_update: Instant,
    clip_latched: bool,
    track_meters: BTreeMap<TrackId, TrackMeterState>,
    selected_track: Option<TrackId>,
    /// Primary note used by the existing inspector and keyboard workflows.
    selected_note: Option<(TrackId, NoteId)>,
    /// Additional notes from a marquee selection. Empty means single-note
    /// mode; note_is_selected falls back to selected_note in that mode.
    selected_notes: BTreeSet<(TrackId, NoteId)>,
    box_select: Option<BoxSelect>,
    dock_tab: DockTab,
    agents: agents_panel::AgentPanelState,
    dock_open: bool,
    /// Expand the active editor to the full workspace while preserving the
    /// normal Arrange + dock layout and the user's splitter position.
    dock_focus: bool,
    dock_height: f32,
    dock_height_initialized: bool,
    header_width: f32,
    status: String,
    project_path: Option<PathBuf>,
    undo: Vec<Project>,
    redo: Vec<Project>,
    snap: f64,
    arrange_pixels_per_beat: f32,
    roll_pixels_per_beat: f32,
    roll_low: u8,
    /// Keep the horizontal Piano Roll viewport following the transport while
    /// playing. Manual navigation remains available when this is off.
    roll_follow_playhead: bool,
    note_drag: Option<NoteDrag>,
    loop_drag: Option<LoopEdge>,
    /// A loop-handle gesture rejected during recording stays inert until the
    /// pointer is released; it must not become a seek or resume after the take.
    loop_drag_blocked: bool,
    velocity_drag: Option<(TrackId, NoteId)>,
    held_keys: Vec<HeldKey>,
    keyboard_octave: u8,
    audition_key: Option<u8>,
    roll_audition_pitch: Option<u8>,
    export_tx: Sender<Result<String, String>>,
    export_rx: Receiver<Result<String, String>>,
    exporting: bool,
    export_dialog_open: bool,
    confirm_delete: Option<TrackId>,
    help_open: bool,
    status_details_open: bool,
    library_open: bool,
    library_mode: LibraryMode,
    library_entry: Option<LibraryEntry>,
    library_query: String,
    library_filter: LibraryFilter,
    library_delete: Option<u64>,
    custom_dialog_open: bool,
    custom_dialog_return_to_library: bool,
    custom_dialog_mode: CustomDialogMode,
    custom_dialog_name: String,
    custom_dialog_family: CustomFamily,
    custom_dialog_template: InstrumentPreset,
    custom_dialog_instrument: Option<Instrument>,
    custom_dialog_error: Option<String>,
    dirty: bool,
    arrange_scroll: Vec2,
    roll_scroll: Vec2,
    midi_scroll: f32,
    /// Track whose notes the roll was last centered on; when the selected
    /// track differs, the roll re-centers once (user scrolling is preserved
    /// afterwards).
    roll_center_track: Option<TrackId>,
    /// One-shot request to reveal an exact note after an Arrange click.
    roll_reveal_note: Option<(TrackId, NoteId)>,
    param_drag: bool,
    gesture_checkpointed: bool,
}

impl CadenceApp {
    pub fn new() -> Self {
        let project = Project::demo();
        let selected_track = project.tracks.first().map(|track| track.id);
        let shared = Arc::new(ArcSwap::from_pointee(project.clone()));
        let transport = Arc::new(Transport::new());
        let meters = Arc::new(ArcSwap::from_pointee(MeterBank::with_capacity(
            project.tracks.len().max(1),
        )));
        let (live_tx, live_rx) = mpsc::channel();
        let midi_input = Arc::new(ArrayQueue::new(1_024));
        let midi_records = Arc::new(ArrayQueue::new(4_096));
        let midi_overflow = Arc::new(AtomicBool::new(false));
        let record_overflow = Arc::new(AtomicBool::new(false));
        let midi_sequence = Arc::new(AtomicU64::new(0));
        let (stream, device_sample_rate, audio_error) = match audio::start_output(
            Arc::clone(&shared),
            Arc::clone(&transport),
            live_rx,
            Arc::clone(&meters),
            Arc::clone(&midi_input),
            Arc::clone(&midi_records),
            Arc::clone(&record_overflow),
        ) {
            Ok((stream, sample_rate)) => (Some(stream), sample_rate, None),
            Err(error) => (None, 0, Some(error)),
        };
        let (export_tx, export_rx) = mpsc::channel();
        let status = if audio_error.is_some() {
            "Audio device unavailable; editing and offline export remain available".to_string()
        } else {
            "Loaded Midnight Sketch — press Space to play".to_string()
        };
        let mut app = Self {
            project,
            shared,
            transport,
            live_tx,
            _stream: stream,
            device_sample_rate,
            audio_error,
            midi_input,
            midi_records,
            midi_overflow,
            record_overflow,
            midi_sequence,
            midi_generation: 0,
            midi_connection: None,
            midi_ports: Vec::new(),
            midi_selected_port: None,
            midi_error: None,
            midi_channel: None,
            midi_last_input: None,
            midi_route: InputRoute::default(),
            midi_route_generation: 0,
            record_armed: true,
            record_quantize: true,
            record_session: None,
            record_stop_requested: false,
            pending_transport: None,
            next_record_session: 1,
            meters,
            meter_display: 0.0,
            meter_peak: 0.0,
            meter_peak_hold: 0.0,
            last_meter_update: Instant::now(),
            clip_latched: false,
            track_meters: BTreeMap::new(),
            selected_track,
            selected_note: None,
            selected_notes: BTreeSet::new(),
            box_select: None,
            dock_tab: DockTab::PianoRoll,
            agents: agents_panel::AgentPanelState::new(),
            dock_open: true,
            dock_focus: false,
            dock_height: 440.0,
            dock_height_initialized: false,
            header_width: 240.0,
            status,
            project_path: None,
            undo: Vec::new(),
            redo: Vec::new(),
            snap: 0.25,
            arrange_pixels_per_beat: 110.0,
            roll_pixels_per_beat: 110.0,
            roll_low: 36,
            roll_follow_playhead: false,
            note_drag: None,
            loop_drag: None,
            loop_drag_blocked: false,
            velocity_drag: None,
            held_keys: Vec::new(),
            keyboard_octave: 4,
            audition_key: None,
            roll_audition_pitch: None,
            export_tx,
            export_rx,
            exporting: false,
            export_dialog_open: false,
            confirm_delete: None,
            help_open: false,
            status_details_open: false,
            library_open: false,
            library_mode: LibraryMode::AddTrack,
            library_entry: None,
            library_query: String::new(),
            library_filter: LibraryFilter::All,
            library_delete: None,
            custom_dialog_open: false,
            custom_dialog_return_to_library: false,
            custom_dialog_mode: CustomDialogMode::New,
            custom_dialog_name: String::new(),
            custom_dialog_family: CustomFamily::Synth,
            custom_dialog_template: InstrumentPreset::AnalogPad,
            custom_dialog_instrument: None,
            custom_dialog_error: None,
            dirty: false,
            arrange_scroll: Vec2::ZERO,
            roll_scroll: Vec2::ZERO,
            midi_scroll: 0.0,
            roll_center_track: None,
            roll_reveal_note: None,
            param_drag: false,
            gesture_checkpointed: false,
        };
        app.refresh_midi_ports(false);
        app
    }

    // -----------------------------------------------------------------
    // Project state and undo
    // -----------------------------------------------------------------

    fn checkpoint(&mut self) {
        self.undo.push(self.project.clone());
        if self.undo.len() > 80 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.dirty = true;
    }

    /// Commit collected edit signals as undo transactions. Must be called
    /// BEFORE the mutated values are written back to `self.project` so the
    /// checkpoint captures the pre-edit state.
    pub fn txn_commit(&mut self, txn: &TxnFlags) {
        if txn.drag_started {
            self.param_drag = true;
            self.gesture_checkpointed = false;
        }
        if txn.drag_stopped {
            self.param_drag = false;
        }
        if (txn.changed || txn.discrete || txn.reset)
            && (!self.param_drag || !self.gesture_checkpointed)
        {
            self.checkpoint();
            self.gesture_checkpointed = true;
        }
    }

    fn undo(&mut self) {
        if self.midi_take_active() {
            self.status = "Stop the MIDI take before undoing project edits".into();
            return;
        }
        if let Some(project) = self.undo.pop() {
            self.redo.push(self.project.clone());
            self.project = project;
            self.after_project_replace();
            self.status = "Undo".into();
        }
    }

    fn redo(&mut self) {
        if self.midi_take_active() {
            self.status = "Stop the MIDI take before redoing project edits".into();
            return;
        }
        if let Some(project) = self.redo.pop() {
            self.undo.push(self.project.clone());
            self.project = project;
            self.after_project_replace();
            self.status = "Redo".into();
        }
    }

    fn after_project_replace(&mut self) {
        if self
            .selected_track
            .is_none_or(|id| self.project.track(id).is_none())
        {
            self.selected_track = self.project.tracks.first().map(|track| track.id);
        }
        self.track_meters
            .retain(|track_id, _| self.project.track(*track_id).is_some());
        self.selected_notes
            .retain(|(track, note)| self.project.note(*track, *note).is_some());
        if self
            .selected_note
            .is_some_and(|(track, note)| self.project.note(track, note).is_none())
            || (self.selected_note.is_none() && !self.selected_notes.is_empty())
        {
            self.selected_note = self.selected_notes.iter().next().copied();
        }
        self.box_select = None;
        self.note_drag = None;
        self.velocity_drag = None;
        self.loop_drag = None;
        if self
            .roll_reveal_note
            .is_some_and(|(track, note)| self.project.note(track, note).is_none())
        {
            self.roll_reveal_note = None;
        }
        if let Some(LibraryEntry::Custom(id)) = self.library_entry
            && self.project.user_preset(id).is_none()
        {
            self.library_entry = None;
            self.library_delete = None;
        }
        if let LibraryMode::EditTrack(track_id) = self.library_mode
            && self.project.track(track_id).is_none()
        {
            self.library_open = false;
        }
        let _ = self.live_tx.send(LiveEvent::AllNotesOff);
        let generation = self.midi_generation;
        let _ = self.midi_input.push(AudioInput::Reset {
            generation,
            reason: ResetReason::User,
        });
        self.shared.store(Arc::new(self.project.clone()));
    }

    fn commit_shared(&mut self) {
        if self.shared.load_full().as_ref() != &self.project {
            self.shared.store(Arc::new(self.project.clone()));
            self.dirty = true;
        }
    }

    fn sync_meter_bank(&self) {
        let needed = self.project.tracks.len().max(1);
        if self.meters.load().capacity() < needed {
            // Resize on the UI thread only. The audio callback keeps using its
            // current Arc until the next callback loads the new bank.
            self.meters
                .store(Arc::new(MeterBank::with_capacity(needed)));
        }
    }

    pub fn selected_track_id(&self) -> Option<TrackId> {
        self.selected_track
            .filter(|id| self.project.track(*id).is_some())
    }

    pub(crate) fn factory_source(preset: InstrumentPreset) -> String {
        format!("factory:{}", preset.id())
    }

    pub(crate) fn custom_source(id: u64) -> String {
        format!("custom:{id}")
    }

    pub(crate) fn source_factory(source: Option<&str>) -> Option<InstrumentPreset> {
        let id = source?.strip_prefix("factory:")?;
        InstrumentPreset::ALL
            .iter()
            .copied()
            .find(|preset| preset.id() == id)
    }

    pub(crate) fn source_custom(source: Option<&str>) -> Option<u64> {
        source?.strip_prefix("custom:")?.parse().ok()
    }

    pub(crate) fn select_note(&mut self, track_id: TrackId, note_id: NoteId) {
        self.selected_note = Some((track_id, note_id));
        self.selected_notes.clear();
        self.box_select = None;
        self.status = "1 note selected — drag to move · Delete to remove".into();
    }

    /// Request a one-shot, exact Piano Roll reveal. The pitch window is
    /// adjusted before the scroll request so notes outside the previous
    /// 49-row range cannot be clamped to a different row. Explicit reveals
    /// pause Follow; otherwise the next playing frame would immediately
    /// scroll away from the note the user asked to see.
    pub(crate) fn request_roll_reveal(&mut self, track_id: TrackId, note_id: NoteId) {
        if let Some(note) = self.project.note(track_id, note_id) {
            let low = self.roll_low;
            if note.pitch < low || note.pitch >= low.saturating_add(ROLL_ROWS as u8) {
                let max_low = 127_u8.saturating_sub(ROLL_ROWS as u8 - 1);
                self.roll_low = note
                    .pitch
                    .saturating_sub((ROLL_ROWS / 2) as u8)
                    .min(max_low);
            }
        }
        self.roll_reveal_note = Some((track_id, note_id));
        self.roll_follow_playhead = false;
    }

    pub(crate) fn reveal_note_in_roll(&mut self, track_id: TrackId, note_id: NoteId) {
        let name = self
            .project
            .note(track_id, note_id)
            .map(|note| note_name(note.pitch))
            .unwrap_or_else(|| "note".to_string());
        self.selected_track = Some(track_id);
        self.select_note(track_id, note_id);
        self.dock_tab = DockTab::PianoRoll;
        self.dock_open = true;
        self.request_roll_reveal(track_id, note_id);
        self.status = format!("Opened {name} in Piano Roll at its exact position · Follow paused");
    }

    pub(crate) fn reveal_selected_in_roll(&mut self, track_id: TrackId) {
        let target = self
            .selected_note
            .filter(|(selected_track, _)| *selected_track == track_id)
            .or_else(|| {
                self.selected_notes
                    .iter()
                    .find(|(selected_track, _)| *selected_track == track_id)
                    .copied()
            });
        if let Some((selected_track, note_id)) = target {
            self.request_roll_reveal(selected_track, note_id);
            self.status = "Revealing the selected note in Piano Roll · Follow paused".into();
        } else {
            self.status = "Select a note in this track to reveal it".into();
        }
    }

    pub(crate) fn clear_note_selection(&mut self) {
        self.selected_note = None;
        self.selected_notes.clear();
        self.box_select = None;
    }

    pub(crate) fn select_notes(&mut self, notes: BTreeSet<(TrackId, NoteId)>) {
        self.selected_note = notes.iter().next().copied();
        self.selected_notes = notes;
        if let Some((track_id, _)) = self.selected_note {
            self.selected_track = Some(track_id);
        }
    }

    pub(crate) fn note_is_selected(&self, track_id: TrackId, note_id: NoteId) -> bool {
        if self.selected_notes.is_empty() {
            self.selected_note == Some((track_id, note_id))
        } else {
            self.selected_notes.contains(&(track_id, note_id))
        }
    }

    pub(crate) fn selected_note_ids(&self) -> BTreeSet<(TrackId, NoteId)> {
        if self.selected_notes.is_empty() {
            self.selected_note.into_iter().collect()
        } else {
            self.selected_notes.clone()
        }
    }

    pub(crate) fn audition_note(&self, track_id: TrackId, pitch: u8, velocity: f32) {
        let _ = self.live_tx.send(LiveEvent::Audition {
            track_id,
            pitch: pitch.min(127),
            velocity: velocity.clamp(0.01, 1.0),
            duration_seconds: NOTE_AUDITION_SECONDS,
        });
    }

    pub(crate) fn reset_meter_peak(&mut self) {
        self.meter_peak = 0.0;
        self.meter_peak_hold = 0.0;
        self.clip_latched = false;
    }

    pub(crate) fn reset_track_meter_peak(&mut self, track_id: TrackId) {
        if let Some(state) = self.track_meters.get_mut(&track_id) {
            for channel in &mut state.channels {
                channel.reset();
            }
        }
    }

    pub fn add_track_instrument(&mut self, instrument: Instrument, source: String, label: &str) {
        self.checkpoint();
        let id = self.project.add_track(instrument.clone());
        if let Some(track) = self.project.track_mut(id) {
            track.instrument_base = Some(instrument);
            track.instrument_source = Some(source);
        }
        self.selected_track = Some(id);
        self.clear_note_selection();
        self.status =
            format!("Added {label} track — double-click a lane or use + Note to add notes");
    }

    /// Shared note-creation path for double-click gestures and the visible
    /// + Note action. Selection, undo, and status stay consistent.
    pub(crate) fn add_note(
        &mut self,
        track_id: TrackId,
        start: f64,
        duration: f64,
        pitch: u8,
        velocity: f32,
    ) -> Option<NoteId> {
        self.checkpoint();
        match self
            .project
            .add_note(track_id, start, duration, pitch, velocity)
        {
            Ok(id) => {
                self.selected_track = Some(track_id);
                self.select_note(track_id, id);
                self.status = format!("Added {} at {}", note_name(pitch), format_position(start));
                Some(id)
            }
            Err(error) => {
                self.status = format!("Could not add note: {error}");
                None
            }
        }
    }

    /// Add a snap-length note at the transport position. The selected note's
    /// pitch/velocity are reused when available; otherwise the roll center is
    /// used so the new note has a deterministic, visible default pitch.
    pub(crate) fn add_note_at_playhead(&mut self, track_id: TrackId) {
        let (pitch, velocity) = self
            .selected_note
            .filter(|(selected_track, _)| *selected_track == track_id)
            .and_then(|(_, note_id)| self.project.note(track_id, note_id))
            .map(|note| (note.pitch, note.velocity))
            .unwrap_or_else(|| {
                (
                    self.roll_low.saturating_add((ROLL_ROWS / 2) as u8).min(127),
                    0.8,
                )
            });
        let start = snap_floor(self.transport.position(), self.snap);
        let duration = self.snap.max(0.0625);
        if let Some(note_id) = self.add_note(track_id, start, duration, pitch, velocity) {
            self.audition_note(track_id, pitch, velocity);
            // Explicit creation always reveals the actual new note, including
            // when snapping placed its start outside the current viewport.
            self.request_roll_reveal(track_id, note_id);
            self.status = format!(
                "Added {} at {} — revealed in Piano Roll · drag to move · Delete to remove",
                note_name(pitch),
                format_position(start)
            );
        }
    }

    /// Shared single-note deletion path for right-click. If the note belonged
    /// to a marquee selection, the remaining selection is preserved.
    pub(crate) fn delete_note(&mut self, track_id: TrackId, note_id: NoteId) {
        if self.project.note(track_id, note_id).is_none() {
            return;
        }
        self.checkpoint();
        self.project.remove_note(track_id, note_id);
        self.selected_notes.remove(&(track_id, note_id));
        if self.selected_note == Some((track_id, note_id)) {
            self.selected_note = self.selected_notes.iter().next().copied();
        }
        self.note_drag = None;
        self.velocity_drag = None;
        self.roll_audition_pitch = None;
        self.status = "Note deleted — Ctrl+Z to undo".into();
    }

    /// Delete every note in the current selection, including a marquee
    /// selection across tracks. One checkpoint makes the whole action undoable.
    pub(crate) fn delete_selected_notes(&mut self) {
        let ids = self.selected_note_ids();
        if ids.is_empty() {
            return;
        }
        let count = ids.len();
        self.checkpoint();
        for (track_id, note_id) in ids {
            self.project.remove_note(track_id, note_id);
        }
        self.clear_note_selection();
        self.note_drag = None;
        self.velocity_drag = None;
        self.roll_audition_pitch = None;
        self.status = format!(
            "{} note{} deleted — Ctrl+Z to undo",
            count,
            if count == 1 { "" } else { "s" }
        );
    }

    pub fn remove_track(&mut self, id: TrackId) {
        if self.midi_take_active() {
            self.status = "Stop the MIDI take before removing tracks".into();
            return;
        }
        self.checkpoint();
        self.project.remove_track(id);
        self.selected_track = self.project.tracks.first().map(|track| track.id);
        self.clear_note_selection();
        let _ = self.live_tx.send(LiveEvent::AllNotesOff);
        self.status = "Track removed — Undo (Ctrl+Z) restores it".into();
    }

    fn new_project(&mut self) {
        if self.midi_take_active() {
            self.status = "Stop the MIDI take before creating a new project".into();
            return;
        }
        let mut project = Project::new("Untitled");
        let track = project.add_track(InstrumentPreset::AnalogPad.instrument());
        project.track_mut(track).unwrap().name = "Analog Pad".into();
        self.transport.set_playing(false);
        self.transport.seek(0.0);
        self.project = project;
        self.project_path = None;
        self.roll_reveal_note = None;
        self.selected_track = self.project.tracks.first().map(|track| track.id);
        self.clear_note_selection();
        self.dock_tab = DockTab::PianoRoll;
        self.dock_open = true;
        self.undo.clear();
        self.redo.clear();
        self.dirty = false;
        self.after_project_replace();
        self.status = "New project — double-click a lane or use + Note to add notes".into();
    }

    fn open_project(&mut self) {
        if self.midi_take_active() {
            self.status = "Stop the MIDI take before opening another project".into();
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Cadence project", &["cadence"])
            .pick_file()
        else {
            return;
        };
        match Project::load(&path) {
            Ok(project) => {
                self.transport.set_playing(false);
                self.transport.seek(0.0);
                self.project = project;
                self.project_path = Some(path);
                self.roll_reveal_note = None;
                self.selected_track = self.project.tracks.first().map(|track| track.id);
                self.clear_note_selection();
                self.undo.clear();
                self.redo.clear();
                self.dirty = false;
                self.after_project_replace();
                self.status = "Project opened".into();
            }
            Err(error) => self.status = error.to_string(),
        }
    }

    fn save_project(&mut self) {
        if self.midi_take_active() {
            self.status =
                "Stop the MIDI take before saving so the file includes the completed notes".into();
            return;
        }
        let suggested = self
            .project_path
            .as_ref()
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .unwrap_or("untitled.cadence")
            .to_string();
        let Some(mut path) = rfd::FileDialog::new()
            .add_filter("Cadence project", &["cadence"])
            .set_file_name(suggested)
            .save_file()
        else {
            return;
        };
        if path.extension().is_none() {
            path.set_extension("cadence");
        }
        match self.project.save(&path) {
            Ok(()) => {
                self.project_path = Some(path);
                self.dirty = false;
                self.status = "Project saved".into();
            }
            Err(error) => self.status = error.to_string(),
        }
    }

    pub fn export_wav(&mut self) {
        if self.exporting {
            self.status = "An export is already running".into();
            return;
        }
        if self.project.duration_beats() <= 0.0 {
            self.status = "Add at least one note before exporting".into();
            return;
        }
        let Some(mut path) = rfd::FileDialog::new()
            .add_filter("24-bit WAV", &["wav"])
            .set_file_name(format!("{}.wav", self.project.name))
            .save_file()
        else {
            return;
        };
        if path.extension().is_none() {
            path.set_extension("wav");
        }
        let project = self.project.clone();
        let tx = self.export_tx.clone();
        self.exporting = true;
        self.status = format!("Rendering {} kHz stereo WAV…", project.sample_rate / 1_000);
        std::thread::spawn(move || {
            let result = render_project(&project, project.sample_rate, 2.5).and_then(|buffer| {
                write_wav_24(&path, &buffer)?;
                Ok(format!(
                    "Exported {:.1}s of 24-bit audio to {}",
                    buffer.duration_seconds(),
                    path.display()
                ))
            });
            let _ = tx.send(result);
        });
    }

    fn poll_export(&mut self) {
        match self.export_rx.try_recv() {
            Ok(Ok(message)) => {
                self.exporting = false;
                self.status = message;
            }
            Ok(Err(error)) => {
                self.exporting = false;
                self.status = format!("Export failed: {error}");
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.exporting = false;
                self.status = "Export worker disconnected".into();
            }
        }
    }

    // -----------------------------------------------------------------
    // Keyboard: global commands isolated from live audition
    // -----------------------------------------------------------------

    fn handle_shortcuts(&mut self, context: &egui::Context) {
        let text_focus = context.egui_wants_keyboard_input();
        let keys = context.input(|input| {
            let command = input.modifiers.command;
            (
                input.key_pressed(Key::Space),
                input.key_pressed(Key::Home),
                command && input.key_pressed(Key::Z),
                command && input.key_pressed(Key::Y),
                command && input.key_pressed(Key::S),
                input.key_pressed(Key::Delete) || input.key_pressed(Key::Backspace),
                input.key_pressed(Key::Escape),
                input.key_pressed(Key::ArrowLeft),
                input.key_pressed(Key::ArrowRight),
                input.key_pressed(Key::ArrowUp),
                input.key_pressed(Key::ArrowDown),
                input.modifiers.command || input.modifiers.ctrl || input.modifiers.alt,
            )
        });
        let (space, home, cmd_z, cmd_y, cmd_s, delete, escape, left, right, up, down, modified) =
            keys;
        let dock_tab_keys = context.input(|input| {
            let command = input.modifiers.command;
            [
                command && input.key_pressed(Key::Num1),
                command && input.key_pressed(Key::Num2),
                command && input.key_pressed(Key::Num3),
                command && input.key_pressed(Key::Num4),
                command && input.key_pressed(Key::Num5),
            ]
        });
        if !self.library_open && !self.custom_dialog_open {
            for (index, pressed) in dock_tab_keys.into_iter().enumerate() {
                if pressed {
                    self.dock_tab = DockTab::ALL[index];
                    self.dock_open = true;
                    self.dock_focus = false;
                    self.note_drag = None;
                    self.box_select = None;
                    self.roll_reveal_note = None;
                    self.midi_scroll = 0.0;
                    self.status =
                        format!("{} panel · Ctrl/Cmd+{}", self.dock_tab.label(), index + 1);
                }
            }
        }
        let agents_tab = self.dock_tab == DockTab::Agents;
        let project_keys = project_shortcuts_allowed(text_focus, agents_tab);
        let library_key =
            context.input(|input| input.modifiers.command && input.key_pressed(Key::L));
        if library_key && !text_focus && !agents_tab && !self.library_open {
            self.open_library(LibraryMode::AddTrack);
        }

        // Save remains available in project text fields, but the Agents
        // workspace is an external-tool surface, not a DAW editing surface.
        if cmd_s && !agents_tab {
            self.save_project();
        }

        if escape {
            self.release_live_keys();
            let generation = self.midi_generation;
            let _ = self.midi_input.push(AudioInput::Reset {
                generation,
                reason: ResetReason::User,
            });
            self.note_drag = None;
            self.roll_audition_pitch = None;
            self.loop_drag = None;
            self.velocity_drag = None;
            self.roll_reveal_note = None;
            self.library_open = false;
            self.library_delete = None;
            self.custom_dialog_open = false;
            self.custom_dialog_error = None;
        }

        let help = context.input(|input| {
            input.key_pressed(Key::F1)
                || (!text_focus
                    && (input.key_pressed(Key::Questionmark)
                        || (input.modifiers.shift && input.key_pressed(Key::Slash))))
        });
        if help {
            self.help_open = true;
        }

        if project_keys {
            // Undo/redo stay global in DAW editors outside text fields;
            // inside a text field the field keeps its native text-level undo.
            if cmd_z {
                self.undo();
            }
            if cmd_y {
                self.redo();
            }
            if space {
                self.request_transport_action(if self.transport.is_playing() {
                    PendingTransport::Pause
                } else {
                    PendingTransport::Play
                });
            }
            if home {
                self.request_transport_action(PendingTransport::Seek(0.0));
            }
            if delete {
                self.delete_selected_notes();
            }
            // Arrow-key nudging: keyboard alternative for note editing.
            if !modified && let Some((track, note)) = self.selected_note {
                let dx = i32::from(right) - i32::from(left);
                let dpitch = i32::from(up) - i32::from(down);
                if dx != 0 || dpitch != 0 {
                    self.checkpoint();
                    let mut pitch_audition = None;
                    if let Some(edit) = self.project.note_mut(track, note) {
                        if dx != 0 {
                            edit.start = (edit.start + self.snap * f64::from(dx)).max(0.0);
                        }
                        if dpitch != 0 {
                            edit.pitch = (i32::from(edit.pitch) + dpitch).clamp(0, 127) as u8;
                            pitch_audition = Some((edit.pitch, edit.velocity));
                        }
                    }
                    if let Some((pitch, velocity)) = pitch_audition {
                        self.audition_note(track, pitch, velocity);
                    }
                }
            }
        }

        // Live audition: releases are ALWAYS processed (prevents stuck
        // notes); presses only for unmodified keys in DAW editors, so Agents
        // shortcuts and Cmd+Z / Cmd+S etc. never emit a NoteOn.
        let allow_press = project_keys && !modified;
        self.handle_live_keys(context, allow_press);
    }

    fn handle_live_keys(&mut self, context: &egui::Context, allow_press: bool) {
        const KEY_MAP: &[(Key, u8)] = &[
            (Key::Z, 0),
            (Key::S, 1),
            (Key::X, 2),
            (Key::D, 3),
            (Key::C, 4),
            (Key::V, 5),
            (Key::G, 6),
            (Key::B, 7),
            (Key::H, 8),
            (Key::N, 9),
            (Key::J, 10),
            (Key::M, 11),
            (Key::Q, 12),
            (Key::W, 14),
            (Key::E, 16),
            (Key::R, 17),
            (Key::T, 19),
            (Key::Y, 21),
            (Key::U, 23),
            (Key::I, 24),
        ];
        let (pressed, released) = context.input(|input| {
            let pressed: Vec<Key> = KEY_MAP
                .iter()
                .filter(|(key, _)| input.key_pressed(*key))
                .map(|(key, _)| *key)
                .collect();
            let released: Vec<Key> = KEY_MAP
                .iter()
                .filter(|(key, _)| input.key_released(*key))
                .map(|(key, _)| *key)
                .collect();
            (pressed, released)
        });
        if allow_press && let Some(track_id) = self.selected_track_id() {
            for key in pressed {
                if self.held_keys.iter().any(|held| held.key == key) {
                    continue;
                }
                if let Some((_, semitone)) = KEY_MAP.iter().find(|(candidate, _)| *candidate == key)
                {
                    let pitch = ((u16::from(self.keyboard_octave) + 1) * 12 + u16::from(*semitone))
                        .min(127) as u8;
                    self.held_keys.push(HeldKey {
                        key,
                        track_id,
                        pitch,
                    });
                    let _ = self.live_tx.send(LiveEvent::NoteOn {
                        track_id,
                        pitch,
                        velocity: 0.82,
                    });
                }
            }
        }
        // Releases always use the articulation's original route. Selecting a
        // different track, changing octave, or losing the track selection
        // cannot redirect NoteOff and strand the original voice.
        for key in released {
            if let Some(event) = take_held_note_off(&mut self.held_keys, key) {
                let _ = self.live_tx.send(event);
            }
        }
    }

    pub fn release_live_keys(&mut self) {
        self.held_keys.clear();
        self.audition_key = None;
        let _ = self.live_tx.send(LiveEvent::AllNotesOff);
    }

    // -----------------------------------------------------------------
    // Shared geometry helpers
    // -----------------------------------------------------------------

    fn track_row_height(&self, context: &egui::Context) -> f32 {
        if context.viewport_rect().width() >= 1280.0 {
            72.0
        } else {
            64.0
        }
    }

    pub fn arrange_beats(&self) -> f64 {
        self.project
            .duration_beats()
            .max(self.project.loop_end)
            .max(16.0)
            .ceil()
            + 4.0
    }

    // -----------------------------------------------------------------
    // Unified header (fixed 48 px): brand, project identity, file and edit
    // commands, engine status and window controls on one line. Merging the
    // old title and project bars removes a second half-empty row and lets
    // the transport deck below carry the top of the workspace.
    // -----------------------------------------------------------------

    fn show_header(&mut self, ui: &mut egui::Ui) {
        let compact = ui.ctx().viewport_rect().width() < 1180.0;
        let maximized = ui
            .input(|input| input.viewport().maximized)
            .unwrap_or(false);
        let panel_rect = ui.max_rect();
        ui.painter().rect_filled(panel_rect, 0.0, theme::BG_INSET);
        ui.painter().line_segment(
            [panel_rect.left_bottom(), panel_rect.right_bottom()],
            Stroke::new(1.0, theme::LINE_STRONG),
        );

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), HEADER_H),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.add_space(12.0);

                    // Brand: vector mark plus the wordmark on one baseline.
                    widgets::brand_mark(ui);
                    ui.add_space(9.0);
                    ui.label(
                        RichText::new("CADENCE")
                            .size(12.5)
                            .strong()
                            .variation("wght", 650.0)
                            .extra_letter_spacing(1.4)
                            .color(theme::TEXT),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("STUDIO")
                            .size(9.5)
                            .strong()
                            .variation("wght", 520.0)
                            .extra_letter_spacing(1.3)
                            .color(theme::MUTED),
                    );

                    ui.add_space(14.0);
                    widgets::header_rule(ui);
                    ui.add_space(12.0);

                    // Project identity: quiet caption above the editable name
                    // well, with the unsaved state attached to the field.
                    ui.push_id("project_identity", |ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(theme::section_text("PROJECT"));
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                let mut name = self.project.name.clone();
                                let name_response = ui.add(
                                    egui::TextEdit::singleline(&mut name)
                                        .desired_width(if compact { 126.0 } else { 206.0 })
                                        .margin(Margin::symmetric(8, 4))
                                        .font(theme::semibold_font(13.5))
                                        .text_color(theme::TEXT)
                                        .hint_text("Untitled project"),
                                );
                                let mut txn = TxnFlags {
                                    drag_started: name_response.gained_focus(),
                                    drag_stopped: name_response.lost_focus(),
                                    changed: name_response.changed(),
                                    ..TxnFlags::default()
                                };
                                name_response.on_hover_text("Project name — click to rename");
                                if name != self.project.name {
                                    txn.changed = true;
                                    self.txn_commit(&txn);
                                    self.project.name = name;
                                }
                                if self.dirty {
                                    widgets::status_dot(
                                        ui,
                                        theme::ACCENT,
                                        "Unsaved changes — Ctrl+S to save",
                                    );
                                }
                            });
                        });
                    });

                    ui.add_space(14.0);
                    widgets::header_rule(ui);
                    ui.add_space(12.0);

                    // File commands.
                    if widgets::action_button(ui, "New", "New project (Ctrl+N)", false, true)
                        .clicked()
                    {
                        self.new_project();
                    }
                    ui.add_space(6.0);
                    if widgets::action_button(ui, "Open", "Open a project…", false, true).clicked()
                    {
                        self.open_project();
                    }
                    ui.add_space(6.0);
                    let save_tip = if self.dirty {
                        "Save unsaved changes (Ctrl+S)"
                    } else {
                        "Save project (Ctrl+S)"
                    };
                    let saved = if self.dirty {
                        widgets::action_button_emphasis(ui, "Save", save_tip, true)
                    } else {
                        widgets::action_button(ui, "Save", save_tip, false, true)
                    };
                    if saved.clicked() {
                        self.save_project();
                    }

                    ui.add_space(12.0);
                    widgets::header_rule(ui);
                    ui.add_space(12.0);

                    if compact {
                        let mut action = None;
                        ui.menu_button(
                            RichText::new("More")
                                .size(12.0)
                                .strong()
                                .color(theme::MUTED),
                            |ui| {
                                if ui
                                    .add_enabled(!self.exporting, egui::Button::new("Export WAV…"))
                                    .clicked()
                                {
                                    action = Some(0);
                                }
                                if ui
                                    .add_enabled(!self.undo.is_empty(), egui::Button::new("Undo"))
                                    .clicked()
                                {
                                    action = Some(1);
                                }
                                if ui
                                    .add_enabled(!self.redo.is_empty(), egui::Button::new("Redo"))
                                    .clicked()
                                {
                                    action = Some(2);
                                }
                            },
                        );
                        match action {
                            Some(0) => self.export_dialog_open = true,
                            Some(1) => self.undo(),
                            Some(2) => self.redo(),
                            _ => {}
                        }
                    } else {
                        if widgets::action_button(
                            ui,
                            "Export WAV…",
                            "Render the arrangement to a 24-bit stereo WAV",
                            false,
                            !self.exporting,
                        )
                        .clicked()
                        {
                            self.export_dialog_open = true;
                        }
                        ui.add_space(6.0);
                        if widgets::action_button(
                            ui,
                            "Undo",
                            "Undo (Ctrl+Z)",
                            false,
                            !self.undo.is_empty(),
                        )
                        .clicked()
                        {
                            self.undo();
                        }
                        ui.add_space(6.0);
                        if widgets::action_button(
                            ui,
                            "Redo",
                            "Redo (Ctrl+Y)",
                            false,
                            !self.redo.is_empty(),
                        )
                        .clicked()
                        {
                            self.redo();
                        }
                    }
                    if self.exporting {
                        ui.add_space(8.0);
                        ui.spinner();
                        ui.add_space(6.0);
                        ui.label(theme::readout_text("Rendering", 10.5, theme::FAINT));
                    }

                    // The empty stretch of the header is the window drag band.
                    ui.add_space(8.0);
                    let right_w = if compact { 280.0 } else { 300.0 };
                    let spacer_w = (ui.available_width() - right_w).max(0.0);
                    let (_, drag) = ui.allocate_exact_size(
                        egui::vec2(spacer_w, HEADER_H),
                        Sense::click_and_drag(),
                    );
                    if drag.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::Grab);
                    }
                    if drag.drag_started() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                    }
                    if drag.double_clicked() {
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                    }
                    drag.on_hover_text("Drag to move · double-click to maximize");

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::window_control_sized(
                            ui,
                            widgets::WindowControl::Close,
                            HEADER_H,
                            "Close",
                        )
                        .clicked()
                        {
                            if self.midi_take_active() {
                                self.status = "Stop the MIDI take before closing so its notes can be committed"
                                    .into();
                            } else {
                                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        }
                        let maximize_icon = if maximized {
                            widgets::WindowControl::Restore
                        } else {
                            widgets::WindowControl::Maximize
                        };
                        if widgets::window_control_sized(
                            ui,
                            maximize_icon,
                            HEADER_H,
                            if maximized { "Restore" } else { "Maximize" },
                        )
                        .clicked()
                        {
                            ui.ctx()
                                .send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                        }
                        if widgets::window_control_sized(
                            ui,
                            widgets::WindowControl::Minimize,
                            HEADER_H,
                            "Minimize",
                        )
                        .clicked()
                        {
                            ui.ctx()
                                .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                        }

                        ui.add_space(10.0);
                        if widgets::tool_button(
                            ui,
                            if compact { "?" } else { "Help" },
                            "Help — keyboard shortcuts and mouse gestures (F1 or ?)",
                        )
                        .clicked()
                        {
                            self.help_open = true;
                        }
                        ui.add_space(10.0);
                        if let Some(error) = &self.audio_error {
                            widgets::status_pill(ui, theme::WARNING, "OFFLINE", error);
                        } else {
                            let rate = format!("{} kHz", self.device_sample_rate / 1_000);
                            widgets::status_pill(
                                ui,
                                theme::OK,
                                &rate,
                                "Audio engine online · device sample rate",
                            );
                        }
                        ui.add_space(12.0);
                    });
                },
            );
        });
    }

    // -----------------------------------------------------------------
    // Transport (fixed 64 px, continuous segmented decks, never wraps)
    // -----------------------------------------------------------------

    fn show_transport(&mut self, ui: &mut egui::Ui) {
        let compact = ui.ctx().viewport_rect().width() < 1180.0;
        let panel_rect = ui.max_rect();
        ui.painter().line_segment(
            [panel_rect.left_bottom(), panel_rect.right_bottom()],
            theme::HAIRLINE,
        );
        let playing = self.transport.is_playing();
        let recording = self.midi_take_active();
        let position = self.transport.position().max(0.0);
        let (icon, label) = if playing {
            (TransportIcon::Pause, "Pause")
        } else {
            (TransportIcon::Play, "Play")
        };
        let record_label = if compact {
            ""
        } else if recording {
            "Stop Rec"
        } else {
            "Record"
        };
        let deck_h = 48.0;
        let transport_w = if compact { 240.0 } else { 252.0 };
        let position_w = if compact { 146.0 } else { 172.0 };
        let tempo_w = if compact { 118.0 } else { 138.0 };
        let loop_w = if compact { 300.0 } else { 352.0 };
        let master_w = if compact { 180.0 } else { 208.0 };
        let left_w = transport_w + position_w + tempo_w + loop_w + 3.0;

        ui.horizontal_top(|ui| {
            widgets::deck(ui, "transport_deck", egui::vec2(left_w, deck_h), |ui| {
                widgets::deck_segment(ui, "transport_segment", "TRANSPORT", transport_w, |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if widgets::transport_button(
                        ui,
                        icon,
                        playing,
                        Some(label),
                        if compact { 68.0 } else { 76.0 },
                        "Play / pause (Space)",
                    )
                    .clicked()
                    {
                        self.request_transport_action(if playing {
                            PendingTransport::Pause
                        } else {
                            PendingTransport::Play
                        });
                    }
                    if widgets::transport_button(
                        ui,
                        TransportIcon::Stop,
                        false,
                        None,
                        40.0,
                        "Stop and return to start",
                    )
                    .clicked()
                    {
                        self.request_transport_action(PendingTransport::Stop);
                    }
                    if widgets::record_button(
                        ui,
                        recording,
                        record_label,
                        "Record physical MIDI on the armed track (setup in the MIDI tab)",
                    )
                    .clicked()
                    {
                        self.toggle_recording();
                    }
                });

                widgets::deck_separator(ui);

                let position_caption = if playing {
                    "POSITION · PLAYING"
                } else {
                    "POSITION · 4/4"
                };
                widgets::deck_segment(ui, "position_segment", position_caption, position_w, |ui| {
                    widgets::readout_sized(
                        ui,
                        &format_position(position),
                        if compact { 17.0 } else { 19.0 },
                        if playing {
                            theme::ACCENT_BRIGHT
                        } else {
                            theme::TEXT
                        },
                        egui::vec2(if compact { 116.0 } else { 132.0 }, 32.0),
                    )
                    .on_hover_text("Position: bar.beat.tick · four quarter-note beats per bar");
                });

                widgets::deck_separator(ui);

                widgets::deck_segment(ui, "tempo_segment", "TEMPO", tempo_w, |ui| {
                    let mut tempo = self.project.tempo;
                    let tempo_response = ui.add_enabled(
                        !recording,
                        egui::DragValue::new(&mut tempo)
                            .range(20.0..=300.0)
                            .speed(0.5)
                            .suffix(" BPM")
                            .min_decimals(1)
                            .max_decimals(1)
                            .min_size(egui::vec2(if compact { 84.0 } else { 96.0 }, 32.0)),
                    );
                    let mut txn = TxnFlags {
                        changed: tempo_response.changed(),
                        drag_started: tempo_response.drag_started(),
                        drag_stopped: tempo_response.drag_stopped(),
                        ..TxnFlags::default()
                    };
                    if tempo != self.project.tempo {
                        txn.changed = true;
                        self.txn_commit(&txn);
                        self.project.tempo = tempo;
                    }
                    tempo_response.on_hover_text("Tempo in beats per minute");
                });

                widgets::deck_separator(ui);

                widgets::deck_segment(
                    ui,
                    "loop_segment",
                    if recording { "LOOP · LOCKED" } else { "LOOP" },
                    loop_w,
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let mut loop_on = self.project.loop_enabled;
                        ui.add_enabled_ui(!recording, |ui| {
                            if widgets::toggle(
                                ui,
                                loop_on,
                                "LOOP",
                                theme::ACCENT,
                                32.0,
                                if compact { 56.0 } else { 64.0 },
                                "Toggle loop playback (stop recording to edit)",
                            )
                            .clicked()
                            {
                                loop_on = !loop_on;
                            }
                        });
                        if !recording && loop_on != self.project.loop_enabled {
                            let txn = TxnFlags {
                                discrete: true,
                                ..TxnFlags::default()
                            };
                            self.txn_commit(&txn);
                            self.project.loop_enabled = loop_on;
                        }

                        let mut loop_start = self.project.loop_start;
                        let mut start_drag = egui::DragValue::new(&mut loop_start)
                            .range(0.0..=1024.0)
                            .speed(0.25)
                            .prefix("In ");
                        if compact {
                            start_drag = start_drag
                                .min_decimals(2)
                                .max_decimals(2)
                                .min_size(egui::vec2(92.0, 32.0));
                        } else {
                            start_drag = start_drag
                                .custom_formatter(|value, _| format_position(value))
                                .custom_parser(parse_position)
                                .min_size(egui::vec2(116.0, 32.0));
                        }
                        let start_response = ui.add_enabled(!recording, start_drag);
                        let mut txn = TxnFlags {
                            changed: start_response.changed(),
                            drag_started: start_response.drag_started(),
                            drag_stopped: start_response.drag_stopped(),
                            ..TxnFlags::default()
                        };
                        if !recording && loop_start != self.project.loop_start {
                            txn.changed = true;
                            self.txn_commit(&txn);
                            self.project.loop_start = loop_start;
                        }
                        start_response.on_hover_text(format!(
                            "Loop in: {:.2} beats · {}",
                            self.project.loop_start,
                            format_position(self.project.loop_start)
                        ));

                        let mut loop_end = self.project.loop_end;
                        let mut end_drag = egui::DragValue::new(&mut loop_end)
                            .range(0.25..=1025.0)
                            .speed(0.25)
                            .prefix("Out ");
                        if compact {
                            end_drag = end_drag
                                .min_decimals(2)
                                .max_decimals(2)
                                .min_size(egui::vec2(96.0, 32.0));
                        } else {
                            end_drag = end_drag
                                .custom_formatter(|value, _| format_position(value))
                                .custom_parser(parse_position)
                                .min_size(egui::vec2(124.0, 32.0));
                        }
                        let end_response = ui.add_enabled(!recording, end_drag);
                        let mut txn = TxnFlags {
                            changed: end_response.changed(),
                            drag_started: end_response.drag_started(),
                            drag_stopped: end_response.drag_stopped(),
                            ..TxnFlags::default()
                        };
                        if !recording && loop_end != self.project.loop_end {
                            txn.changed = true;
                            self.txn_commit(&txn);
                            self.project.loop_end = loop_end;
                        }
                        end_response.on_hover_text(format!(
                            "Loop out: {:.2} beats · {}",
                            self.project.loop_end,
                            format_position(self.project.loop_end)
                        ));

                        if !recording {
                            self.project.loop_start = self.project.loop_start.clamp(0.0, 1024.0);
                            self.project.loop_end = self
                                .project
                                .loop_end
                                .max(self.project.loop_start + 0.25)
                                .min(1025.0);
                        }
                    },
                );
            });

            // The master bay stays pinned to the right edge as its own deck,
            // so the two surfaces read as modules of one console.
            ui.add_space(10.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                widgets::deck(ui, "master_deck", egui::vec2(master_w, deck_h), |ui| {
                    widgets::deck_segment(ui, "master_segment", "MASTER OUTPUT", master_w, |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let mut master = self.project.master_volume;
                        let slider_w = if compact { 64.0 } else { 82.0 };
                        let master_response = widgets::slider(
                            ui,
                            "master_volume_slider",
                            &mut master,
                            0.0..=1.5,
                            slider_w,
                        );
                        let mut txn = TxnFlags {
                            changed: master_response.changed(),
                            drag_started: master_response.drag_started(),
                            drag_stopped: master_response.drag_stopped(),
                            ..TxnFlags::default()
                        };
                        if master != self.project.master_volume {
                            txn.changed = true;
                            self.txn_commit(&txn);
                            self.project.master_volume = master;
                        }
                        master_response.on_hover_text("Master volume");
                        ui.label(theme::readout_text(
                            theme::format_db(self.project.master_volume),
                            if compact { 10.0 } else { 11.0 },
                            theme::MUTED,
                        ));
                        let meter_response = widgets::meter(
                            ui,
                            self.meter_display,
                            self.meter_peak,
                            egui::vec2(16.0, 32.0),
                        );
                        if meter_response.clicked() {
                            self.reset_meter_peak();
                        }
                        meter_response.on_hover_text(format!(
                            "Master output {} · peak {}\nClick to reset peak and clip indication",
                            theme::format_db(self.meter_display),
                            theme::format_db(self.meter_peak)
                        ));
                    });
                });
                ui.add_space(10.0);
            });
        });
    }

    // -----------------------------------------------------------------
    // Status bar (fixed 24 px, ellipsized message + expandable details)
    // -----------------------------------------------------------------

    fn show_status(&mut self, ui: &mut egui::Ui) {
        // The 24 px status panel has only 18 px of content height. Do not let
        // the global 28 px interaction floor expand it into the editor dock.
        ui.spacing_mut().interact_size.y = 18.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let status_w = (ui.available_width() - 460.0).max(140.0);
            widgets::region(
                ui,
                "status_message",
                egui::vec2(status_w, 18.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    let full = self.status.clone();
                    let response = ui
                        .add(
                            egui::Label::new(
                                RichText::new(&self.status).size(12.5).color(theme::MUTED),
                            )
                            .truncate()
                            .sense(Sense::click()),
                        )
                        .on_hover_text(&full);
                    if response.clicked() {
                        self.status_details_open = true;
                    }
                    widgets::fill(ui);
                },
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                widgets::resize_grip(ui);
                widgets::vsep(ui);
                let track_count = self.project.tracks.len();
                ui.label(
                    RichText::new(format!(
                        "{track_count} {}",
                        if track_count == 1 { "track" } else { "tracks" }
                    ))
                    .size(11.5)
                    .color(theme::MUTED),
                );
                widgets::vsep(ui);
                ui.label(
                    RichText::new("Space play · F1 help")
                        .size(11.5)
                        .color(theme::MUTED),
                );
            });
        });
    }

    // -----------------------------------------------------------------
    // Center: persistent Arrange + resizable editor dock
    // -----------------------------------------------------------------

    fn show_center(&mut self, ui: &mut egui::Ui) {
        let workspace_h = ui.available_height();
        let compact = ui.ctx().viewport_rect().width() < 1180.0;
        if !self.dock_height_initialized {
            // Leave Arrange useful on first launch, especially at 1080×680.
            // The splitter and Focus mode still give the editor more room.
            self.dock_height = if compact { 300.0 } else { 400.0 };
            self.dock_height_initialized = true;
        }
        // Keep enough chrome for a useful editor, not merely a 200 px
        // rectangle whose grid is clipped to its 40 px fallback.
        let dock_min: f32 = match self.dock_tab {
            DockTab::PianoRoll => {
                if compact {
                    280.0
                } else {
                    300.0
                }
            }
            DockTab::Instrument | DockTab::Mixer => 200.0,
            DockTab::Midi | DockTab::Agents => 240.0,
        };
        let split_h: f32 = (workspace_h - SPLITTER_H).max(0.0);
        let arrange_min = if compact {
            150.0_f32
        } else if workspace_h >= 480.0 {
            200.0_f32
        } else {
            120.0_f32
        };
        let arrange_min = arrange_min.min(split_h);
        let max_dock = (split_h - arrange_min).max(0.0);
        let dock_min = dock_min.min(max_dock);
        self.dock_height = self.dock_height.clamp(dock_min, max_dock);

        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if self.dock_focus && self.dock_open {
                let width = ui.available_width();
                widgets::region(
                    ui,
                    "center_focus_dock",
                    egui::vec2(width, workspace_h),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        self.show_dock(ui);
                        widgets::fill(ui);
                    },
                );
            } else if self.dock_open {
                let arrange_h = (workspace_h - self.dock_height - SPLITTER_H).max(0.0);
                let width = ui.available_width();
                widgets::region(
                    ui,
                    "center_arrange",
                    egui::vec2(width, arrange_h),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        self.show_arrange(ui);
                        widgets::fill(ui);
                    },
                );
                widgets::dock_splitter(ui, &mut self.dock_height, dock_min, max_dock);
                let dock_h = ui.available_height();
                let width = ui.available_width();
                widgets::region(
                    ui,
                    "center_dock",
                    egui::vec2(width, dock_h),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        self.show_dock(ui);
                        widgets::fill(ui);
                    },
                );
            } else {
                let bar_h = DOCK_TAB_H + 1.0;
                let arrange_h = (workspace_h - bar_h).max(0.0);
                let width = ui.available_width();
                widgets::region(
                    ui,
                    "center_arrange",
                    egui::vec2(width, arrange_h),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        self.show_arrange(ui);
                        widgets::fill(ui);
                    },
                );
                let height = ui.available_height();
                let width = ui.available_width();
                widgets::region(
                    ui,
                    "center_collapsed_strip",
                    egui::vec2(width, height),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        self.show_dock_strip(ui, true);
                        widgets::fill(ui);
                    },
                );
            }
            widgets::fill(ui);
        });
    }
} // impl CadenceApp — editor methods continue in app_arrange.rs / app_editors.rs / app_instrument.rs

impl eframe::App for CadenceApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let context = ui.ctx().clone();
        self.poll_midi();
        self.poll_export();
        for message in self.agents.poll() {
            self.status = message;
        }
        self.sync_meter_bank();
        let elapsed = self
            .last_meter_update
            .elapsed()
            .as_secs_f32()
            .clamp(0.0, 0.25);
        self.last_meter_update = Instant::now();
        let snapshot = self.meters.load().snapshot();
        update_meter_channel(
            &mut self.meter_display,
            &mut self.meter_peak,
            &mut self.meter_peak_hold,
            &mut self.clip_latched,
            snapshot.master,
            elapsed,
        );
        let track_ids: BTreeSet<TrackId> =
            self.project.tracks.iter().map(|track| track.id).collect();
        self.track_meters
            .retain(|track_id, _| track_ids.contains(track_id));
        for track in &self.project.tracks {
            let levels = snapshot.levels_for(track.id).unwrap_or([0.0; 2]);
            let state = self.track_meters.entry(track.id).or_default();
            state.channels[0].update(levels[0], elapsed);
            state.channels[1].update(levels[1], elapsed);
        }
        self.handle_shortcuts(&context);

        egui::Panel::top("header")
            .exact_size(HEADER_H)
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_INSET)
                    .inner_margin(Margin::ZERO),
            )
            .show(ui, |ui| self.show_header(ui));
        egui::Panel::top("transport")
            .exact_size(TRANSPORT_H)
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_PANEL)
                    .inner_margin(Margin::symmetric(10, 8)),
            )
            .show(ui, |ui| self.show_transport(ui));
        egui::Panel::bottom("status")
            .exact_size(STATUS_H)
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_PANEL)
                    .inner_margin(Margin::symmetric(10, 3)),
            )
            .show(ui, |ui| self.show_status(ui));
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_APP)
                    .inner_margin(Margin::ZERO),
            )
            .show(ui, |ui| self.show_center(ui));

        self.show_dialogs(&context);

        self.commit_shared();
        context.request_repaint_after(Duration::from_millis(33));
    }
}

impl Drop for CadenceApp {
    fn drop(&mut self) {
        self.shutdown_midi();
        self.release_live_keys();
    }
}

// ---------------------------------------------------------------------------
// Timeline zoom (shared by Arrange and Piano Roll)
// ---------------------------------------------------------------------------

/// Apply egui's Ctrl+scroll/pinch zoom factor while keeping the beat beneath
/// the pointer stationary. Normal wheel scrolling has a factor of exactly 1
/// and therefore never enters this path.
fn apply_timeline_zoom(
    ui: &egui::Ui,
    pixels_per_beat: &mut f32,
    scroll_x: &mut f32,
    content_beats: f64,
) {
    let viewport = ui.max_rect();
    let (zoom_factor, pointer) = ui.input(|input| {
        let zoom = input.zoom_delta();
        // egui's wheel factor follows its content-scroll direction. Invert
        // wheel input so forward always zooms in, even if Ctrl is released
        // before the frame runs; leave genuine pinch factors unchanged.
        let zoom = if input.multi_touch().is_some() {
            zoom
        } else {
            zoom.recip()
        };
        (zoom, input.pointer.hover_pos())
    });
    let Some(pointer) = pointer else {
        return;
    };
    if !viewport.contains(pointer) {
        return;
    }
    let pointer_offset = pointer.x - viewport.left();
    if let Some((new_ppb, new_scroll)) = zoom_timeline_at_pointer(
        viewport.width(),
        pointer_offset,
        *scroll_x,
        *pixels_per_beat,
        zoom_factor,
        content_beats,
    ) {
        *pixels_per_beat = new_ppb;
        *scroll_x = new_scroll;
    }
}

/// Pure zoom geometry, separated from input handling for regression tests.
/// Returns the new pixels-per-beat and horizontal scroll offset.
pub(crate) fn zoom_timeline_at_pointer(
    viewport_width: f32,
    pointer_offset: f32,
    scroll_x: f32,
    current_ppb: f32,
    zoom_factor: f32,
    content_beats: f64,
) -> Option<(f32, f32)> {
    if viewport_width <= 0.0
        || !zoom_factor.is_finite()
        || zoom_factor <= 0.0
        || (zoom_factor - 1.0).abs() <= f32::EPSILON
        || !current_ppb.is_finite()
        || current_ppb <= 0.0
    {
        return None;
    }
    let new_ppb = (current_ppb * zoom_factor).clamp(MIN_PIXELS_PER_BEAT, MAX_PIXELS_PER_BEAT);
    if (new_ppb - current_ppb).abs() <= f32::EPSILON {
        return None;
    }
    let pointer_offset = pointer_offset.clamp(0.0, viewport_width);
    let anchor_beat = (scroll_x.max(0.0) + pointer_offset) / current_ppb;
    let max_scroll = (content_beats.max(0.0) as f32 * new_ppb - viewport_width).max(0.0);
    let new_scroll = (anchor_beat * new_ppb - pointer_offset).clamp(0.0, max_scroll);
    Some((new_ppb, new_scroll))
}

// ---------------------------------------------------------------------------
// Snapping helpers (shared by the arrange and editor modules)
// ---------------------------------------------------------------------------

/// Format quarter-note beats as bar.beat.tick for professional transport and
/// loop readouts. The underlying project values remain beats.
pub fn format_position(beats: f64) -> String {
    let beats = beats.max(0.0);
    let bar = (beats / 4.0).floor() as u64 + 1;
    let beat = (beats % 4.0).floor() as u64 + 1;
    let tick = ((beats % 1.0) * 960.0).floor() as u64;
    format!("{bar:02}.{beat:02}.{tick:03}")
}

/// Accept either raw beats or a formatted bar.beat.tick position.
pub fn parse_position(text: &str) -> Option<f64> {
    let text = text.trim();
    if let Ok(beats) = text.parse::<f64>() {
        return Some(beats);
    }
    let parts: Vec<&str> = text.split('.').collect();
    if parts.len() != 3 {
        return None;
    }
    let bar = parts[0].parse::<u64>().ok()?;
    let beat = parts[1].parse::<u64>().ok()?;
    let tick = parts[2].parse::<u64>().ok()?;
    if bar == 0 || !(1..=4).contains(&beat) || tick >= 960 {
        return None;
    }
    Some((bar - 1) as f64 * 4.0 + (beat - 1) as f64 + tick as f64 / 960.0)
}

pub fn snap_floor(value: f64, snap: f64) -> f64 {
    if snap > 0.0 {
        (value / snap).floor() * snap
    } else {
        value
    }
}

pub fn snap_round(value: f64, snap: f64) -> f64 {
    if snap > 0.0 {
        (value / snap).round() * snap
    } else {
        value
    }
}

pub fn snap_label(snap: f64) -> &'static str {
    match snap {
        value if (value - 1.0).abs() < 0.0001 => "1/4",
        value if (value - 0.5).abs() < 0.0001 => "1/8",
        value if (value - 0.25).abs() < 0.0001 => "1/16",
        value if (value - 0.125).abs() < 0.0001 => "1/32",
        _ => "1/64",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapping_is_stable_at_grid_boundaries() {
        assert_eq!(snap_floor(1.24, 0.25), 1.0);
        assert_eq!(snap_round(1.13, 0.25), 1.25);
        assert_eq!(snap_label(0.125), "1/32");
    }

    #[test]
    fn held_key_release_preserves_its_original_track_and_pitch() {
        let mut held = vec![HeldKey {
            key: Key::Z,
            track_id: 41,
            pitch: 60,
        }];
        // The current selection and octave are deliberately absent from this
        // release path: only the stored articulation can author NoteOff.
        assert_eq!(
            take_held_note_off(&mut held, Key::Z),
            Some(LiveEvent::NoteOff {
                track_id: 41,
                pitch: 60,
            })
        );
        assert!(held.is_empty());
        assert_eq!(take_held_note_off(&mut held, Key::Z), None);
    }

    #[test]
    fn agents_tab_isolates_project_shortcuts_and_audition_presses() {
        assert!(project_shortcuts_allowed(false, false));
        assert!(!project_shortcuts_allowed(true, false));
        assert!(!project_shortcuts_allowed(false, true));
        assert!(!project_shortcuts_allowed(true, true));
    }

    #[test]
    fn dock_tabs_have_stable_unique_labels_and_scopes() {
        let mut labels = BTreeSet::new();
        let mut scopes = BTreeSet::new();
        for tab in DockTab::ALL {
            assert!(labels.insert(tab.label()), "duplicate tab label");
            assert!(scopes.insert(tab.scope()), "duplicate tab ID scope");
        }
        assert_eq!(DockTab::ALL.len(), 5);
        assert_eq!(DockTab::ALL[4], DockTab::Agents);
    }

    #[test]
    fn meter_channel_holds_peak_latches_clip_and_resets() {
        let mut state = MeterChannelState::default();
        state.update(1.2, 0.016);
        assert_eq!(state.display, 1.2);
        assert_eq!(state.peak, 1.2);
        assert!(state.clip_latched);

        state.update(0.0, 0.1);
        assert!(state.display < 1.2, "display did not release");
        assert_eq!(state.peak, 1.2, "peak did not hold");
        state.reset();
        assert_eq!(state, MeterChannelState::default());
    }

    #[test]
    fn ctrl_scroll_zooms_both_directions_around_the_pointer() {
        let viewport_w = 800.0;
        let pointer_x = 400.0;
        let old_scroll = 200.0;
        let old_ppb = 100.0;
        let anchor_beat = (old_scroll + pointer_x) / old_ppb;

        let (zoomed_in_ppb, zoomed_in_scroll) =
            zoom_timeline_at_pointer(viewport_w, pointer_x, old_scroll, old_ppb, 1.2, 64.0)
                .unwrap();
        assert!(zoomed_in_ppb > old_ppb);
        let visible_beat = (zoomed_in_scroll + pointer_x) / zoomed_in_ppb;
        assert!((visible_beat - anchor_beat).abs() < 0.0001);

        let (zoomed_out_ppb, zoomed_out_scroll) =
            zoom_timeline_at_pointer(viewport_w, pointer_x, old_scroll, old_ppb, 0.8, 64.0)
                .unwrap();
        assert!(zoomed_out_ppb < old_ppb);
        let visible_beat = (zoomed_out_scroll + pointer_x) / zoomed_out_ppb;
        assert!((visible_beat - anchor_beat).abs() < 0.0001);
    }

    #[test]
    fn timeline_zoom_ignores_plain_scroll_and_clamps_to_valid_bounds() {
        assert_eq!(
            zoom_timeline_at_pointer(800.0, 400.0, 200.0, 100.0, 1.0, 64.0),
            None
        );
        let (min_ppb, min_scroll) =
            zoom_timeline_at_pointer(800.0, 400.0, 200.0, 100.0, 0.01, 64.0).unwrap();
        assert_eq!(min_ppb, MIN_PIXELS_PER_BEAT);
        assert_eq!(min_scroll, 0.0);
        let (max_ppb, max_scroll) =
            zoom_timeline_at_pointer(800.0, 800.0, 5_600.0, 100.0, 100.0, 64.0).unwrap();
        assert_eq!(max_ppb, MAX_PIXELS_PER_BEAT);
        assert_eq!(max_scroll, 64.0 * MAX_PIXELS_PER_BEAT - 800.0);
    }

    #[test]
    fn position_readouts_roundtrip_beats_and_formatted_values() {
        assert_eq!(format_position(0.0), "01.01.000");
        assert_eq!(format_position(16.0), "05.01.000");
        assert_eq!(parse_position("01.01.000"), Some(0.0));
        assert_eq!(parse_position("05.01.000"), Some(16.0));
        assert_eq!(parse_position("2.5"), Some(2.5));
        assert_eq!(parse_position("00.01.000"), None);
        assert_eq!(parse_position("01.05.000"), None);
        assert_eq!(parse_position("01.01.960"), None);
        let formatted = format_position(3.25);
        let parsed = parse_position(&formatted).unwrap();
        assert!((parsed - 3.25).abs() < 1.0 / 960.0);
    }
}
