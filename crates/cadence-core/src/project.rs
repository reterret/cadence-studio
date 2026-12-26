use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::error::Error;
use std::fmt::{Display, Formatter};
use std::fs;
use std::path::Path;

pub const PROJECT_FORMAT_VERSION: u32 = 2;
pub const MIN_PROJECT_FORMAT_VERSION: u32 = 1;
pub const DEFAULT_SAMPLE_RATE: u32 = 48_000;
pub const MIN_NOTE_DURATION: f64 = 1.0 / 64.0;

pub type NoteId = u64;
pub type TrackId = u64;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Note {
    pub id: NoteId,
    /// Start position in quarter-note beats.
    pub start: f64,
    /// Length in quarter-note beats.
    pub duration: f64,
    /// MIDI note number, where 60 is middle C (C4).
    pub pitch: u8,
    /// Linear velocity in the 0..=1 range.
    pub velocity: f32,
}

impl Default for Note {
    fn default() -> Self {
        Self {
            id: 0,
            start: 0.0,
            duration: 1.0,
            pitch: 60,
            velocity: 0.8,
        }
    }
}

impl Note {
    pub fn new(start: f64, duration: f64, pitch: u8, velocity: f32) -> Self {
        Self {
            id: 0,
            start: if start.is_finite() {
                start.max(0.0)
            } else {
                0.0
            },
            duration: if duration.is_finite() {
                duration.clamp(MIN_NOTE_DURATION, 1024.0)
            } else {
                1.0
            },
            pitch: pitch.min(127),
            velocity: if velocity.is_finite() {
                velocity.clamp(0.01, 1.0)
            } else {
                0.8
            },
        }
    }

    pub fn end(self) -> f64 {
        self.start + self.duration
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Waveform {
    Sine,
    Triangle,
    #[default]
    Saw,
    Square,
}

impl Waveform {
    pub const ALL: [Self; 4] = [Self::Saw, Self::Square, Self::Triangle, Self::Sine];

    pub fn label(self) -> &'static str {
        match self {
            Self::Sine => "Sine",
            Self::Triangle => "Triangle",
            Self::Saw => "Saw",
            Self::Square => "Square",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilterMode {
    #[default]
    LowPass,
    BandPass,
    HighPass,
}

impl FilterMode {
    pub const ALL: [Self; 3] = [Self::LowPass, Self::BandPass, Self::HighPass];

    pub fn label(self) -> &'static str {
        match self {
            Self::LowPass => "Low-pass",
            Self::BandPass => "Band-pass",
            Self::HighPass => "High-pass",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SynthParams {
    pub waveform: Waveform,
    /// Seconds.
    pub attack: f32,
    /// Seconds.
    pub decay: f32,
    pub sustain: f32,
    /// Seconds.
    pub release: f32,
    /// Filter cutoff in Hz.
    pub cutoff: f32,
    /// Normalized resonant emphasis.
    pub resonance: f32,
    /// Filter envelope amount in octaves.
    pub filter_env: f32,
    pub filter_mode: FilterMode,
    /// 1..=7 oscillators per voice.
    pub unison: u8,
    /// Total unison spread in cents.
    pub detune: f32,
    /// Stereo width of the unison voices.
    pub stereo_spread: f32,
    /// Sine sub-oscillator one octave below the note.
    pub sub_level: f32,
    pub drive: f32,
    pub volume: f32,
}

impl Default for SynthParams {
    fn default() -> Self {
        Self {
            waveform: Waveform::Saw,
            attack: 0.01,
            decay: 0.3,
            sustain: 0.7,
            release: 0.25,
            cutoff: 2_400.0,
            resonance: 0.2,
            filter_env: 0.35,
            filter_mode: FilterMode::LowPass,
            unison: 3,
            detune: 10.0,
            stereo_spread: 0.65,
            sub_level: 0.08,
            drive: 0.08,
            volume: 0.75,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FmParams {
    /// Modulator frequency relative to the carrier.
    pub ratio: f32,
    pub index: f32,
    /// Seconds for the modulation index to decay.
    pub index_decay: f32,
    /// Seconds.
    pub attack: f32,
    /// Seconds.
    pub decay: f32,
    pub sustain: f32,
    /// Seconds.
    pub release: f32,
    pub feedback: f32,
    /// Short, inharmonic tine transient used by electric pianos and bells.
    pub tine: f32,
    pub volume: f32,
}

impl Default for FmParams {
    fn default() -> Self {
        Self {
            ratio: 1.0,
            index: 2.0,
            index_decay: 0.4,
            attack: 0.004,
            decay: 1.4,
            sustain: 0.3,
            release: 0.5,
            feedback: 0.05,
            tine: 0.12,
            volume: 0.7,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PluckParams {
    /// Approximate time in seconds for the string to decay by 60 dB.
    pub decay: f32,
    /// Loop-filter damping, from bright to dark.
    pub damping: f32,
    /// Excitation low-pass amount.
    pub brightness: f32,
    pub volume: f32,
}

impl Default for PluckParams {
    fn default() -> Self {
        Self {
            decay: 2.8,
            damping: 0.22,
            brightness: 0.65,
            volume: 0.72,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DrumParams {
    /// Changes pitch, noise, and transient character across the kit.
    pub tone: f32,
    /// Global drum decay multiplier.
    pub decay: f32,
    pub volume: f32,
}

impl Default for DrumParams {
    fn default() -> Self {
        Self {
            tone: 0.55,
            decay: 1.0,
            volume: 0.8,
        }
    }
}

/// Fixed-partial additive synthesis for drawbar organs, choirs, and other
/// harmonic instruments. Each level controls one harmonic, starting at the
/// fundamental; the voice skips partials above Nyquist.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AdditiveParams {
    pub harmonics: [f32; 6],
    /// Seconds.
    pub attack: f32,
    /// Seconds.
    pub decay: f32,
    pub sustain: f32,
    /// Seconds.
    pub release: f32,
    pub stereo_spread: f32,
    pub volume: f32,
}

impl Default for AdditiveParams {
    fn default() -> Self {
        Self {
            harmonics: [1.0, 0.45, 0.25, 0.12, 0.08, 0.04],
            attack: 0.01,
            decay: 0.4,
            sustain: 0.75,
            release: 0.35,
            stereo_spread: 0.35,
            volume: 0.7,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum InstrumentKind {
    Synth(SynthParams),
    Fm(FmParams),
    Pluck(PluckParams),
    Drums(DrumParams),
    Additive(AdditiveParams),
}

impl Default for InstrumentKind {
    fn default() -> Self {
        Self::Synth(SynthParams::default())
    }
}

impl InstrumentKind {
    pub fn family_label(&self) -> &'static str {
        match self {
            Self::Synth(_) => "Subtractive synth",
            Self::Fm(_) => "FM synthesis",
            Self::Pluck(_) => "Physical model",
            Self::Drums(_) => "Drum synthesis",
            Self::Additive(_) => "Additive synth",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Instrument {
    pub name: String,
    pub kind: InstrumentKind,
}

/// A reusable, song-local instrument definition. Tracks retain their own
/// embedded Instrument copy, so deleting a library entry never silences a
/// song or changes an already-loaded track.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UserPreset {
    pub id: u64,
    pub instrument: Instrument,
}

fn validate_new_preset_name(
    presets: &[UserPreset],
    name: &str,
    exclude_id: Option<u64>,
) -> Result<(), ProjectError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(ProjectError("custom preset name cannot be empty".into()));
    }
    if presets.iter().any(|preset| {
        Some(preset.id) != exclude_id && preset.instrument.name.eq_ignore_ascii_case(name)
    }) {
        return Err(ProjectError(format!(
            "a custom preset named “{name}” already exists"
        )));
    }
    Ok(())
}

fn check_param(value: f32, min: f32, max: f32, label: &str) -> Result<(), ProjectError> {
    if value.is_finite() && (min..=max).contains(&value) {
        Ok(())
    } else {
        Err(ProjectError(format!(
            "instrument parameter {label} must be between {min} and {max}"
        )))
    }
}

/// Validate synthesized parameters at the project boundary, not only in UI
/// sliders. This keeps hand-edited JSON and custom presets from reaching DSP
/// with NaN, infinite, or unsafe values.
pub fn validate_instrument(instrument: &Instrument) -> Result<(), ProjectError> {
    match &instrument.kind {
        InstrumentKind::Synth(p) => {
            check_param(p.attack, 0.001, 4.0, "attack")?;
            check_param(p.decay, 0.001, 20.0, "decay")?;
            check_param(p.sustain, 0.0, 1.0, "sustain")?;
            check_param(p.release, 0.005, 8.0, "release")?;
            check_param(p.cutoff, 40.0, 12_000.0, "cutoff")?;
            check_param(p.resonance, 0.0, 1.0, "resonance")?;
            check_param(p.filter_env, 0.0, 4.0, "filter envelope")?;
            check_param(p.detune, 0.0, 50.0, "detune")?;
            check_param(p.stereo_spread, 0.0, 1.0, "stereo spread")?;
            check_param(p.sub_level, 0.0, 1.0, "sub level")?;
            check_param(p.drive, 0.0, 1.0, "drive")?;
            check_param(p.volume, 0.0, 1.5, "volume")?;
            if !(1..=7).contains(&p.unison) {
                return Err(ProjectError(
                    "instrument unison must be between 1 and 7".into(),
                ));
            }
        }
        InstrumentKind::Fm(p) => {
            check_param(p.ratio, 0.1, 16.0, "ratio")?;
            check_param(p.index, 0.0, 12.0, "index")?;
            check_param(p.index_decay, 0.01, 6.0, "index decay")?;
            check_param(p.attack, 0.001, 4.0, "attack")?;
            check_param(p.decay, 0.001, 20.0, "decay")?;
            check_param(p.sustain, 0.0, 1.0, "sustain")?;
            check_param(p.release, 0.005, 8.0, "release")?;
            check_param(p.feedback, 0.0, 0.8, "feedback")?;
            check_param(p.tine, 0.0, 1.0, "tine")?;
            check_param(p.volume, 0.0, 1.5, "volume")?;
        }
        InstrumentKind::Pluck(p) => {
            check_param(p.decay, 0.05, 20.0, "decay")?;
            check_param(p.damping, 0.0, 0.85, "damping")?;
            check_param(p.brightness, 0.03, 0.98, "brightness")?;
            check_param(p.volume, 0.0, 1.5, "volume")?;
        }
        InstrumentKind::Drums(p) => {
            check_param(p.tone, 0.0, 1.0, "tone")?;
            check_param(p.decay, 0.1, 4.0, "decay")?;
            check_param(p.volume, 0.0, 1.5, "volume")?;
        }
        InstrumentKind::Additive(p) => {
            for (index, level) in p.harmonics.iter().enumerate() {
                check_param(*level, 0.0, 1.0, &format!("harmonic {}", index + 1))?;
            }
            check_param(p.attack, 0.001, 4.0, "attack")?;
            check_param(p.decay, 0.001, 20.0, "decay")?;
            check_param(p.sustain, 0.0, 1.0, "sustain")?;
            check_param(p.release, 0.005, 8.0, "release")?;
            check_param(p.stereo_spread, 0.0, 1.0, "stereo spread")?;
            check_param(p.volume, 0.0, 1.5, "volume")?;
        }
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackEffects {
    pub drive: f32,
    /// Delay time in quarter-note beats.
    pub delay_beats: f32,
    pub delay_mix: f32,
    pub feedback: f32,
    pub reverb_mix: f32,
    pub reverb_size: f32,
}

impl Default for TrackEffects {
    fn default() -> Self {
        Self {
            drive: 0.0,
            delay_beats: 0.75,
            delay_mix: 0.0,
            feedback: 0.28,
            reverb_mix: 0.12,
            reverb_size: 0.65,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Track {
    pub id: TrackId,
    pub name: String,
    /// RGB color packed as 0x00RRGGBB.
    pub color: u32,
    pub instrument: Instrument,
    /// Immutable loaded snapshot used by Reset preset and per-parameter reset.
    /// Optional only for compatibility with legacy project files.
    #[serde(default)]
    pub instrument_base: Option<Instrument>,
    /// Stable `factory:<id>` or `custom:<id>` provenance, when known.
    #[serde(default)]
    pub instrument_source: Option<String>,
    pub volume: f32,
    /// -1 is left, +1 is right.
    pub pan: f32,
    pub mute: bool,
    pub solo: bool,
    pub effects: TrackEffects,
    pub notes: Vec<Note>,
}

impl Default for Track {
    fn default() -> Self {
        Self {
            id: 0,
            name: "Track".to_string(),
            color: 0x65D6C4,
            instrument: Instrument::default(),
            instrument_base: None,
            instrument_source: None,
            volume: 0.8,
            pan: 0.0,
            mute: false,
            solo: false,
            effects: TrackEffects::default(),
            notes: Vec::new(),
        }
    }
}

impl Track {
    fn new(id: TrackId, instrument: Instrument, color: u32) -> Self {
        let name = if instrument.name.is_empty() {
            "Instrument".to_string()
        } else {
            instrument.name.clone()
        };
        Self {
            id,
            name,
            color,
            instrument_base: Some(instrument.clone()),
            instrument_source: None,
            instrument,
            volume: 0.8,
            pan: 0.0,
            mute: false,
            solo: false,
            effects: TrackEffects::default(),
            notes: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    pub format_version: u32,
    pub name: String,
    pub tempo: f32,
    /// Sample rate used for offline WAV exports. Live audio follows the device.
    pub sample_rate: u32,
    pub master_volume: f32,
    pub master_limiter: bool,
    pub loop_enabled: bool,
    pub loop_start: f64,
    pub loop_end: f64,
    pub tracks: Vec<Track>,
    /// Reusable custom instruments stored with the song (format v2+).
    #[serde(default)]
    pub user_presets: Vec<UserPreset>,
    next_id: u64,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            format_version: PROJECT_FORMAT_VERSION,
            name: "Untitled".to_string(),
            tempo: 120.0,
            sample_rate: DEFAULT_SAMPLE_RATE,
            master_volume: 0.8,
            master_limiter: true,
            loop_enabled: true,
            loop_start: 0.0,
            loop_end: 16.0,
            tracks: Vec::new(),
            user_presets: Vec::new(),
            next_id: 1,
        }
    }
}

impl Project {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }

    fn allocate_id(&mut self) -> u64 {
        if self.next_id == 0 {
            self.next_id = 1;
        }
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        id
    }

    pub fn add_track(&mut self, instrument: Instrument) -> TrackId {
        const COLORS: [u32; 8] = [
            0x65D6C4, 0x8EA7FF, 0xF2A65A, 0xE76F91, 0x9B8AFB, 0x72C472, 0xE5C95B, 0x59BDE8,
        ];
        let id = self.allocate_id();
        let color = COLORS[self.tracks.len() % COLORS.len()];
        self.tracks.push(Track::new(id, instrument, color));
        id
    }

    pub fn user_preset(&self, id: u64) -> Option<&UserPreset> {
        self.user_presets.iter().find(|preset| preset.id == id)
    }

    pub fn add_user_preset(&mut self, instrument: Instrument) -> Result<u64, ProjectError> {
        validate_new_preset_name(&self.user_presets, &instrument.name, None)?;
        validate_instrument(&instrument)?;
        let id = self.allocate_id();
        self.user_presets.push(UserPreset { id, instrument });
        Ok(id)
    }

    pub fn update_user_preset(
        &mut self,
        id: u64,
        instrument: Instrument,
    ) -> Result<(), ProjectError> {
        if self.user_preset(id).is_none() {
            return Err(ProjectError("custom preset does not exist".into()));
        }
        validate_new_preset_name(&self.user_presets, &instrument.name, Some(id))?;
        validate_instrument(&instrument)?;
        if let Some(preset) = self.user_presets.iter_mut().find(|preset| preset.id == id) {
            preset.instrument = instrument;
        }
        Ok(())
    }

    pub fn remove_user_preset(&mut self, id: u64) -> bool {
        let old_len = self.user_presets.len();
        self.user_presets.retain(|preset| preset.id != id);
        old_len != self.user_presets.len()
    }

    pub fn remove_track(&mut self, track_id: TrackId) -> bool {
        let old_len = self.tracks.len();
        self.tracks.retain(|track| track.id != track_id);
        old_len != self.tracks.len()
    }

    pub fn track(&self, track_id: TrackId) -> Option<&Track> {
        self.tracks.iter().find(|track| track.id == track_id)
    }

    pub fn track_mut(&mut self, track_id: TrackId) -> Option<&mut Track> {
        self.tracks.iter_mut().find(|track| track.id == track_id)
    }

    pub fn add_note(
        &mut self,
        track_id: TrackId,
        start: f64,
        duration: f64,
        pitch: u8,
        velocity: f32,
    ) -> Result<NoteId, ProjectError> {
        let id = self.allocate_id();
        let track = self
            .track_mut(track_id)
            .ok_or_else(|| ProjectError("track does not exist".to_string()))?;
        let mut note = Note::new(start, duration, pitch, velocity);
        note.id = id;
        track.notes.push(note);
        track.notes.sort_by(|a, b| {
            a.start
                .total_cmp(&b.start)
                .then_with(|| a.pitch.cmp(&b.pitch))
        });
        Ok(id)
    }

    pub fn remove_note(&mut self, track_id: TrackId, note_id: NoteId) -> bool {
        let Some(track) = self.track_mut(track_id) else {
            return false;
        };
        let old_len = track.notes.len();
        track.notes.retain(|note| note.id != note_id);
        old_len != track.notes.len()
    }

    pub fn note(&self, track_id: TrackId, note_id: NoteId) -> Option<&Note> {
        self.track(track_id)?
            .notes
            .iter()
            .find(|note| note.id == note_id)
    }

    pub fn note_mut(&mut self, track_id: TrackId, note_id: NoteId) -> Option<&mut Note> {
        self.track_mut(track_id)?
            .notes
            .iter_mut()
            .find(|note| note.id == note_id)
    }

    pub fn duration_beats(&self) -> f64 {
        self.tracks
            .iter()
            .flat_map(|track| &track.notes)
            .fold(0.0_f64, |end, note| end.max(note.end()))
    }

    pub fn validate(&self) -> Result<(), ProjectError> {
        if !(MIN_PROJECT_FORMAT_VERSION..=PROJECT_FORMAT_VERSION).contains(&self.format_version) {
            return Err(ProjectError(format!(
                "unsupported project version {}",
                self.format_version
            )));
        }
        if !self.tempo.is_finite() || !(20.0..=300.0).contains(&self.tempo) {
            return Err(ProjectError("tempo must be between 20 and 300 BPM".into()));
        }
        if !(8_000..=384_000).contains(&self.sample_rate) {
            return Err(ProjectError(
                "sample rate must be between 8 and 384 kHz".into(),
            ));
        }
        if !self.master_volume.is_finite() || !(0.0..=2.0).contains(&self.master_volume) {
            return Err(ProjectError("invalid master volume".into()));
        }
        if !self.loop_start.is_finite()
            || !self.loop_end.is_finite()
            || self.loop_start < 0.0
            || self.loop_end <= self.loop_start
        {
            return Err(ProjectError("invalid loop range".into()));
        }

        let mut track_ids = HashSet::new();
        let mut note_ids = HashSet::new();
        for track in &self.tracks {
            if !track_ids.insert(track.id) {
                return Err(ProjectError(format!("duplicate track id {}", track.id)));
            }
            if !track.volume.is_finite()
                || !track.pan.is_finite()
                || !(-1.0..=1.0).contains(&track.pan)
            {
                return Err(ProjectError(format!(
                    "invalid mixer settings on {}",
                    track.name
                )));
            }
            validate_instrument(&track.instrument)?;
            if let Some(base) = &track.instrument_base {
                validate_instrument(base)?;
            }
            for note in &track.notes {
                if !note_ids.insert(note.id) {
                    return Err(ProjectError(format!("duplicate note id {}", note.id)));
                }
                if !note.start.is_finite()
                    || !note.duration.is_finite()
                    || note.start < 0.0
                    || note.duration < MIN_NOTE_DURATION
                    || note.pitch > 127
                    || !note.velocity.is_finite()
                    || !(0.0..=1.0).contains(&note.velocity)
                {
                    return Err(ProjectError(format!(
                        "invalid note on track {}",
                        track.name
                    )));
                }
            }
        }
        let mut preset_ids = HashSet::new();
        for preset in &self.user_presets {
            if preset.id == 0 || !preset_ids.insert(preset.id) {
                return Err(ProjectError(format!(
                    "invalid or duplicate custom preset id {}",
                    preset.id
                )));
            }
            validate_new_preset_name(&self.user_presets, &preset.instrument.name, Some(preset.id))?;
            validate_instrument(&preset.instrument)?;
        }
        Ok(())
    }

    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), ProjectError> {
        self.validate()?;
        let json = serde_json::to_string_pretty(self)
            .map_err(|error| ProjectError(format!("could not encode project: {error}")))?;
        fs::write(path.as_ref(), json)
            .map_err(|error| ProjectError(format!("could not save project: {error}")))
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self, ProjectError> {
        let json = fs::read_to_string(path.as_ref())
            .map_err(|error| ProjectError(format!("could not open project: {error}")))?;
        let project: Self = serde_json::from_str(&json)
            .map_err(|error| ProjectError(format!("could not decode project: {error}")))?;
        project.validate()?;
        Ok(project)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectError(pub String);

impl Display for ProjectError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Error for ProjectError {}

pub fn note_name(pitch: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let pitch = pitch.min(127);
    format!(
        "{}{}",
        NAMES[usize::from(pitch % 12)],
        i32::from(pitch) / 12 - 1
    )
}

pub fn is_black_key(pitch: u8) -> bool {
    matches!(pitch % 12, 1 | 3 | 6 | 8 | 10)
}

pub fn midi_to_hz(pitch: u8) -> f32 {
    440.0 * 2.0_f32.powf((f32::from(pitch) - 69.0) / 12.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_names_use_middle_c_as_c4() {
        assert_eq!(note_name(60), "C4");
        assert_eq!(note_name(69), "A4");
        assert_eq!(note_name(61), "C#4");
        assert!((midi_to_hz(69) - 440.0).abs() < 0.001);
    }

    #[test]
    fn notes_are_clamped_and_sorted() {
        let mut project = Project::new("Test");
        let track = project.add_track(Instrument::default());
        let later = project.add_note(track, 2.0, 1.0, 64, 0.8).unwrap();
        let first = project.add_note(track, 0.0, 0.5, 60, 0.9).unwrap();
        assert_ne!(first, later);
        assert_eq!(project.track(track).unwrap().notes[0].id, first);
        assert_eq!(project.duration_beats(), 3.0);

        project.add_note(track, -4.0, 0.0, 200, 4.0).unwrap();
        let note = *project
            .track(track)
            .unwrap()
            .notes
            .iter()
            .find(|note| note.pitch == 127)
            .unwrap();
        assert_eq!(note.start, 0.0);
        assert_eq!(note.duration, MIN_NOTE_DURATION);
        assert_eq!(note.pitch, 127);
        assert_eq!(note.velocity, 1.0);
    }

    #[test]
    fn project_json_round_trip_preserves_song() {
        let mut project = Project::new("Round trip");
        project.tempo = 132.0;
        let track = project.add_track(Instrument::default());
        project.add_note(track, 0.25, 0.75, 67, 0.7).unwrap();
        let path = std::env::temp_dir().join("cadence_core_round_trip.cadence");
        project.save(&path).unwrap();
        let loaded = Project::load(&path).unwrap();
        let _ = fs::remove_file(path);
        assert_eq!(loaded, project);
        loaded.validate().unwrap();
    }

    #[test]
    fn custom_presets_round_trip_without_owning_tracks() {
        let mut project = Project::new("Custom library");
        let mut instrument = Instrument {
            name: "My Keys".into(),
            kind: InstrumentKind::Fm(FmParams::default()),
        };
        let id = project.add_user_preset(instrument.clone()).unwrap();
        assert!(project.add_user_preset(instrument.clone()).is_err());
        instrument.name = "   ".into();
        assert!(project.add_user_preset(instrument).is_err());

        let custom = project.user_preset(id).unwrap().instrument.clone();
        let track = project.add_track(custom);
        project.track_mut(track).unwrap().instrument_source = Some(format!("custom:{id}"));
        let path = std::env::temp_dir().join("cadence_core_custom_presets.cadence");
        project.save(&path).unwrap();
        let mut loaded = Project::load(&path).unwrap();
        let _ = fs::remove_file(path);
        assert_eq!(loaded.user_presets.len(), 1);
        assert_eq!(loaded.track(track).unwrap().instrument.name, "My Keys");
        assert!(loaded.remove_user_preset(id));
        assert_eq!(loaded.track(track).unwrap().instrument.name, "My Keys");
        loaded.validate().unwrap();
    }

    #[test]
    fn version_one_projects_load_with_defaulted_library_fields() {
        let mut project = Project::new("Legacy");
        project.add_track(Instrument::default());
        let mut value = serde_json::to_value(&project).unwrap();
        value["format_version"] = serde_json::json!(1);
        let object = value.as_object_mut().unwrap();
        object.remove("user_presets");
        for track in value["tracks"].as_array_mut().unwrap() {
            let track = track.as_object_mut().unwrap();
            track.remove("instrument_base");
            track.remove("instrument_source");
        }
        let path = std::env::temp_dir().join("cadence_core_legacy_v1.cadence");
        fs::write(&path, serde_json::to_string(&value).unwrap()).unwrap();
        let loaded = Project::load(&path).unwrap();
        let _ = fs::remove_file(path);
        assert_eq!(loaded.format_version, 1);
        assert!(loaded.user_presets.is_empty());
        assert!(loaded.tracks[0].instrument_base.is_none());
        assert!(loaded.tracks[0].instrument_source.is_none());
    }

    #[test]
    fn validation_rejects_duplicate_note_ids() {
        let mut project = Project::new("Invalid");
        let track = project.add_track(Instrument::default());
        project.add_note(track, 0.0, 1.0, 60, 0.8).unwrap();
        project.add_note(track, 1.0, 1.0, 62, 0.8).unwrap();
        project.tracks[0].notes[1].id = project.tracks[0].notes[0].id;
        assert!(project.validate().is_err());
    }
}
