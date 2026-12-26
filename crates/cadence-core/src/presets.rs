use crate::project::{
    AdditiveParams, DrumParams, FilterMode, FmParams, Instrument, InstrumentKind, PluckParams,
    Project, SynthParams, TrackId, Waveform,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InstrumentPreset {
    AnalogPad,
    SupersawLead,
    MonarchBass,
    VelvetKeys,
    GlassBell,
    PluckedString,
    StudioDrums,
    ElectroDrums,
    NightPad,
    PrismLead,
    SubPulse,
    FmBass,
    NylonString,
    Harp,
    LoFiDrums,
    TonewheelOrgan,
    CelestialChoir,
    AnalogBrass,
    SoftFlute,
    FmMarimba,
    FmClarinet,
    BassString,
    AdditiveStrings,
    MusicBox,
}

impl InstrumentPreset {
    pub const ALL: [Self; 24] = [
        Self::AnalogPad,
        Self::SupersawLead,
        Self::MonarchBass,
        Self::VelvetKeys,
        Self::GlassBell,
        Self::PluckedString,
        Self::StudioDrums,
        Self::ElectroDrums,
        Self::NightPad,
        Self::PrismLead,
        Self::SubPulse,
        Self::FmBass,
        Self::NylonString,
        Self::Harp,
        Self::LoFiDrums,
        Self::TonewheelOrgan,
        Self::CelestialChoir,
        Self::AnalogBrass,
        Self::SoftFlute,
        Self::FmMarimba,
        Self::FmClarinet,
        Self::BassString,
        Self::AdditiveStrings,
        Self::MusicBox,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::AnalogPad => "analog-pad",
            Self::SupersawLead => "supersaw-lead",
            Self::MonarchBass => "monarch-bass",
            Self::VelvetKeys => "velvet-keys",
            Self::GlassBell => "glass-bell",
            Self::PluckedString => "plucked-string",
            Self::StudioDrums => "studio-drums",
            Self::ElectroDrums => "electro-drums",
            Self::NightPad => "night-pad",
            Self::PrismLead => "prism-lead",
            Self::SubPulse => "sub-pulse",
            Self::FmBass => "fm-bass",
            Self::NylonString => "nylon-string",
            Self::Harp => "harp",
            Self::LoFiDrums => "lofi-drums",
            Self::TonewheelOrgan => "tonewheel-organ",
            Self::CelestialChoir => "celestial-choir",
            Self::AnalogBrass => "analog-brass",
            Self::SoftFlute => "soft-flute",
            Self::FmMarimba => "fm-marimba",
            Self::FmClarinet => "fm-clarinet",
            Self::BassString => "bass-string",
            Self::AdditiveStrings => "additive-strings",
            Self::MusicBox => "music-box",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::AnalogPad => "Analog Pad",
            Self::SupersawLead => "Supersaw Lead",
            Self::MonarchBass => "Monarch Bass",
            Self::VelvetKeys => "Velvet Keys",
            Self::GlassBell => "Glass Bell",
            Self::PluckedString => "Plucked String",
            Self::StudioDrums => "Studio Drums",
            Self::ElectroDrums => "Electro Drums",
            Self::NightPad => "Night Pad",
            Self::PrismLead => "Prism Lead",
            Self::SubPulse => "Sub Pulse",
            Self::FmBass => "FM Bass",
            Self::NylonString => "Nylon String",
            Self::Harp => "Concert Harp",
            Self::LoFiDrums => "Lo-Fi Drums",
            Self::TonewheelOrgan => "Tonewheel Organ",
            Self::CelestialChoir => "Celestial Choir",
            Self::AnalogBrass => "Analog Brass",
            Self::SoftFlute => "Soft Flute",
            Self::FmMarimba => "FM Marimba",
            Self::FmClarinet => "FM Reed",
            Self::BassString => "Bass String",
            Self::AdditiveStrings => "Additive Strings",
            Self::MusicBox => "Music Box",
        }
    }

    pub fn category(self) -> &'static str {
        match self {
            Self::AnalogPad | Self::NightPad => "Polyphonic synth",
            Self::SupersawLead | Self::PrismLead => "Lead synth",
            Self::AnalogBrass | Self::SoftFlute => "Wind & brass synth",
            Self::MonarchBass | Self::SubPulse => "Bass",
            Self::VelvetKeys | Self::GlassBell | Self::FmMarimba => "FM acoustic",
            Self::FmBass => "FM bass",
            Self::FmClarinet => "FM reed",
            Self::PluckedString | Self::NylonString | Self::Harp | Self::BassString => {
                "Physical model"
            }
            Self::StudioDrums | Self::ElectroDrums | Self::LoFiDrums => "Drum synthesis",
            Self::TonewheelOrgan
            | Self::CelestialChoir
            | Self::AdditiveStrings
            | Self::MusicBox => "Additive synth",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::AnalogPad => {
                "Five-voice detuned saw stack, slow filter envelope and wide stereo field."
            }
            Self::SupersawLead => {
                "Seven band-limited oscillators with a resonant filter and driven output."
            }
            Self::MonarchBass => {
                "Mono-weighted square/saw bass with sub reinforcement and a punchy filter."
            }
            Self::VelvetKeys => {
                "Feedback FM electric piano with a short inharmonic tine transient."
            }
            Self::GlassBell => "Inharmonic FM bell with a long modulation tail and soft release.",
            Self::PluckedString => {
                "Karplus-Strong string modeling with fractional delay and damping."
            }
            Self::StudioDrums => {
                "Punchy synthesized kick, snare, clap, toms, hats, rim and cowbell."
            }
            Self::ElectroDrums => "A tighter, brighter electronic kit with shorter ambient tails.",
            Self::NightPad => {
                "A soft triangle/sine pad with slow attack, gentle motion and a wide release."
            }
            Self::PrismLead => {
                "A bright square lead with focused unison, fast filter movement and driven edges."
            }
            Self::SubPulse => {
                "A deep sine-led bass with a short punch and controlled sub reinforcement."
            }
            Self::FmBass => {
                "A round FM bass with a decaying modulation index and a solid fundamental."
            }
            Self::NylonString => {
                "A warm, short Karplus–Strong string with softened excitation and quick damping."
            }
            Self::Harp => {
                "A long, bright plucked string with a gentle stereo offset and extended tail."
            }
            Self::LoFiDrums => {
                "A softer, darker kit with longer noise tails and reduced transient bite."
            }
            Self::TonewheelOrgan => {
                "Six harmonically related drawbar partials with a fast, sustained organ envelope."
            }
            Self::CelestialChoir => {
                "A slow additive choir with shimmering upper partials and a wide stereo field."
            }
            Self::AnalogBrass => {
                "Two detuned saw oscillators with a fast filter envelope and restrained drive for brass-style swells."
            }
            Self::SoftFlute => {
                "A sine-led solo voice with a soft attack, clean sustain and short release."
            }
            Self::FmMarimba => {
                "A bright ratio-4 FM mallet with fast modulation decay and a short FM tail."
            }
            Self::FmClarinet => {
                "A sustained FM reed with a soft attack, slowly decaying modulation and a focused tone."
            }
            Self::BassString => {
                "A short, dark Karplus–Strong bass string with firm damping and a focused fundamental."
            }
            Self::AdditiveStrings => {
                "Six sustained harmonic partials with a slow swell and wide stereo field for string-style pads."
            }
            Self::MusicBox => {
                "A bright additive mallet with strong upper harmonics, a fast decay and a long release."
            }
        }
    }

    pub fn instrument(self) -> Instrument {
        let (name, kind) = match self {
            Self::AnalogPad => (
                self.label(),
                InstrumentKind::Synth(SynthParams {
                    waveform: Waveform::Saw,
                    attack: 0.42,
                    decay: 1.1,
                    sustain: 0.78,
                    release: 1.35,
                    cutoff: 2_100.0,
                    resonance: 0.22,
                    filter_env: 0.45,
                    filter_mode: FilterMode::LowPass,
                    unison: 5,
                    detune: 13.0,
                    stereo_spread: 0.85,
                    sub_level: 0.06,
                    drive: 0.04,
                    volume: 0.58,
                }),
            ),
            Self::SupersawLead => (
                self.label(),
                InstrumentKind::Synth(SynthParams {
                    waveform: Waveform::Saw,
                    attack: 0.008,
                    decay: 0.24,
                    sustain: 0.68,
                    release: 0.28,
                    cutoff: 3_600.0,
                    resonance: 0.34,
                    filter_env: 0.8,
                    filter_mode: FilterMode::LowPass,
                    unison: 7,
                    detune: 19.0,
                    stereo_spread: 0.95,
                    sub_level: 0.1,
                    drive: 0.18,
                    volume: 0.55,
                }),
            ),
            Self::MonarchBass => (
                self.label(),
                InstrumentKind::Synth(SynthParams {
                    waveform: Waveform::Square,
                    attack: 0.004,
                    decay: 0.2,
                    sustain: 0.58,
                    release: 0.11,
                    cutoff: 780.0,
                    resonance: 0.42,
                    filter_env: 1.25,
                    filter_mode: FilterMode::LowPass,
                    unison: 2,
                    detune: 4.0,
                    stereo_spread: 0.12,
                    sub_level: 0.38,
                    drive: 0.24,
                    volume: 0.72,
                }),
            ),
            Self::VelvetKeys => (
                self.label(),
                InstrumentKind::Fm(FmParams {
                    ratio: 1.0,
                    index: 2.4,
                    index_decay: 0.32,
                    attack: 0.003,
                    decay: 1.65,
                    sustain: 0.28,
                    release: 0.48,
                    feedback: 0.07,
                    tine: 0.16,
                    volume: 0.68,
                }),
            ),
            Self::GlassBell => (
                self.label(),
                InstrumentKind::Fm(FmParams {
                    ratio: 3.503,
                    index: 4.2,
                    index_decay: 1.7,
                    attack: 0.002,
                    decay: 2.7,
                    sustain: 0.08,
                    release: 1.1,
                    feedback: 0.02,
                    tine: 0.24,
                    volume: 0.52,
                }),
            ),
            Self::PluckedString => (
                self.label(),
                InstrumentKind::Pluck(PluckParams {
                    decay: 3.2,
                    damping: 0.2,
                    brightness: 0.72,
                    volume: 0.68,
                }),
            ),
            Self::StudioDrums => (
                self.label(),
                InstrumentKind::Drums(DrumParams {
                    tone: 0.52,
                    decay: 1.0,
                    volume: 0.82,
                }),
            ),
            Self::ElectroDrums => (
                self.label(),
                InstrumentKind::Drums(DrumParams {
                    tone: 0.82,
                    decay: 0.72,
                    volume: 0.76,
                }),
            ),
            Self::NightPad => (
                self.label(),
                InstrumentKind::Synth(SynthParams {
                    waveform: Waveform::Triangle,
                    attack: 0.8,
                    decay: 1.8,
                    sustain: 0.72,
                    release: 2.4,
                    cutoff: 1_500.0,
                    resonance: 0.12,
                    filter_env: 0.25,
                    filter_mode: FilterMode::LowPass,
                    unison: 5,
                    detune: 8.0,
                    stereo_spread: 0.9,
                    sub_level: 0.12,
                    drive: 0.02,
                    volume: 0.52,
                }),
            ),
            Self::PrismLead => (
                self.label(),
                InstrumentKind::Synth(SynthParams {
                    waveform: Waveform::Square,
                    attack: 0.004,
                    decay: 0.18,
                    sustain: 0.76,
                    release: 0.2,
                    cutoff: 4_800.0,
                    resonance: 0.28,
                    filter_env: 1.1,
                    filter_mode: FilterMode::LowPass,
                    unison: 3,
                    detune: 7.0,
                    stereo_spread: 0.42,
                    sub_level: 0.04,
                    drive: 0.28,
                    volume: 0.5,
                }),
            ),
            Self::SubPulse => (
                self.label(),
                InstrumentKind::Synth(SynthParams {
                    waveform: Waveform::Sine,
                    attack: 0.003,
                    decay: 0.16,
                    sustain: 0.62,
                    release: 0.09,
                    cutoff: 420.0,
                    resonance: 0.18,
                    filter_env: 0.65,
                    filter_mode: FilterMode::LowPass,
                    unison: 1,
                    detune: 0.0,
                    stereo_spread: 0.0,
                    sub_level: 0.52,
                    drive: 0.12,
                    volume: 0.78,
                }),
            ),
            Self::FmBass => (
                self.label(),
                InstrumentKind::Fm(FmParams {
                    ratio: 0.5,
                    index: 1.7,
                    index_decay: 0.18,
                    attack: 0.004,
                    decay: 0.7,
                    sustain: 0.48,
                    release: 0.16,
                    feedback: 0.04,
                    tine: 0.03,
                    volume: 0.74,
                }),
            ),
            Self::NylonString => (
                self.label(),
                InstrumentKind::Pluck(PluckParams {
                    decay: 1.4,
                    damping: 0.42,
                    brightness: 0.42,
                    volume: 0.62,
                }),
            ),
            Self::Harp => (
                self.label(),
                InstrumentKind::Pluck(PluckParams {
                    decay: 5.5,
                    damping: 0.12,
                    brightness: 0.82,
                    volume: 0.58,
                }),
            ),
            Self::LoFiDrums => (
                self.label(),
                InstrumentKind::Drums(DrumParams {
                    tone: 0.28,
                    decay: 1.35,
                    volume: 0.7,
                }),
            ),
            Self::TonewheelOrgan => (
                self.label(),
                InstrumentKind::Additive(AdditiveParams {
                    harmonics: [1.0, 0.72, 0.48, 0.32, 0.2, 0.1],
                    attack: 0.008,
                    decay: 0.22,
                    sustain: 0.86,
                    release: 0.18,
                    stereo_spread: 0.28,
                    volume: 0.62,
                }),
            ),
            Self::CelestialChoir => (
                self.label(),
                InstrumentKind::Additive(AdditiveParams {
                    harmonics: [1.0, 0.22, 0.52, 0.16, 0.3, 0.12],
                    attack: 0.38,
                    decay: 1.5,
                    sustain: 0.7,
                    release: 1.8,
                    stereo_spread: 0.88,
                    volume: 0.54,
                }),
            ),
            Self::AnalogBrass => (
                self.label(),
                InstrumentKind::Synth(SynthParams {
                    waveform: Waveform::Saw,
                    attack: 0.06,
                    decay: 0.5,
                    sustain: 0.72,
                    release: 0.35,
                    cutoff: 1_800.0,
                    resonance: 0.25,
                    filter_env: 1.4,
                    filter_mode: FilterMode::LowPass,
                    unison: 2,
                    detune: 8.0,
                    stereo_spread: 0.35,
                    sub_level: 0.08,
                    drive: 0.12,
                    volume: 0.62,
                }),
            ),
            Self::SoftFlute => (
                self.label(),
                InstrumentKind::Synth(SynthParams {
                    waveform: Waveform::Sine,
                    attack: 0.09,
                    decay: 0.4,
                    sustain: 0.82,
                    release: 0.28,
                    cutoff: 5_000.0,
                    resonance: 0.05,
                    filter_env: 0.15,
                    filter_mode: FilterMode::LowPass,
                    unison: 1,
                    detune: 0.0,
                    stereo_spread: 0.18,
                    sub_level: 0.0,
                    drive: 0.0,
                    volume: 0.55,
                }),
            ),
            Self::FmMarimba => (
                self.label(),
                InstrumentKind::Fm(FmParams {
                    ratio: 4.0,
                    index: 2.8,
                    index_decay: 0.18,
                    attack: 0.002,
                    decay: 0.65,
                    sustain: 0.0,
                    release: 0.25,
                    feedback: 0.03,
                    tine: 0.28,
                    volume: 0.62,
                }),
            ),
            Self::FmClarinet => (
                self.label(),
                InstrumentKind::Fm(FmParams {
                    ratio: 1.0,
                    index: 1.35,
                    index_decay: 5.5,
                    attack: 0.055,
                    decay: 0.8,
                    sustain: 0.68,
                    release: 0.22,
                    feedback: 0.06,
                    tine: 0.02,
                    volume: 0.58,
                }),
            ),
            Self::BassString => (
                self.label(),
                InstrumentKind::Pluck(PluckParams {
                    decay: 2.4,
                    damping: 0.48,
                    brightness: 0.38,
                    volume: 0.72,
                }),
            ),
            Self::AdditiveStrings => (
                self.label(),
                InstrumentKind::Additive(AdditiveParams {
                    harmonics: [1.0, 0.62, 0.48, 0.32, 0.22, 0.14],
                    attack: 0.28,
                    decay: 1.2,
                    sustain: 0.82,
                    release: 1.1,
                    stereo_spread: 0.68,
                    volume: 0.5,
                }),
            ),
            Self::MusicBox => (
                self.label(),
                InstrumentKind::Additive(AdditiveParams {
                    harmonics: [1.0, 0.18, 0.55, 0.12, 0.32, 0.2],
                    attack: 0.002,
                    decay: 0.75,
                    sustain: 0.08,
                    release: 0.9,
                    stereo_spread: 0.42,
                    volume: 0.52,
                }),
            ),
        };
        Instrument {
            name: name.to_string(),
            kind,
        }
    }
}

impl Project {
    /// A four-track song that exercises every engine path without external assets.
    pub fn demo() -> Self {
        let mut project = Project::new("Midnight Sketch");
        project.tempo = 112.0;
        project.loop_end = 16.0;
        project.master_volume = 0.72;

        let pad = project.add_track(InstrumentPreset::AnalogPad.instrument());
        let keys = project.add_track(InstrumentPreset::VelvetKeys.instrument());
        let bass = project.add_track(InstrumentPreset::MonarchBass.instrument());
        let drums = project.add_track(InstrumentPreset::StudioDrums.instrument());
        project.track_mut(pad).unwrap().name = "Warm Pad".into();
        project.track_mut(keys).unwrap().name = "Electric Keys".into();
        project.track_mut(bass).unwrap().name = "Sub Bass".into();
        project.track_mut(drums).unwrap().name = "Drum Machine".into();
        project.track_mut(pad).unwrap().effects.reverb_mix = 0.32;
        project.track_mut(pad).unwrap().effects.reverb_size = 0.82;
        project.track_mut(keys).unwrap().effects.delay_mix = 0.16;
        project.track_mut(keys).unwrap().effects.delay_beats = 0.75;
        project.track_mut(keys).unwrap().effects.reverb_mix = 0.2;
        project.track_mut(bass).unwrap().effects.reverb_mix = 0.0;
        project.track_mut(drums).unwrap().effects.reverb_mix = 0.07;

        let chords: [[u8; 4]; 4] = [
            [48, 52, 55, 59], // Cmaj7
            [45, 48, 52, 55], // Am7
            [41, 45, 48, 52], // Fmaj7
            [43, 47, 50, 52], // G6
        ];
        for (bar, chord) in chords.iter().enumerate() {
            let start = bar as f64 * 4.0;
            for &pitch in chord {
                project.add_note(pad, start, 3.92, pitch, 0.58).unwrap();
            }
            for step in 0..8 {
                let pitch = chord[step % chord.len()] + 12;
                project
                    .add_note(
                        keys,
                        start + step as f64 * 0.5,
                        0.42,
                        pitch,
                        if step % 2 == 0 { 0.72 } else { 0.5 },
                    )
                    .unwrap();
            }
            let root = chord[0] - 12;
            for (offset, duration, pitch) in [
                (0.0, 0.7, root),
                (0.75, 0.42, root),
                (1.5, 0.65, root + 7),
                (2.5, 0.45, root),
                (3.25, 0.55, root + 12),
            ] {
                project
                    .add_note(bass, start + offset, duration, pitch, 0.82)
                    .unwrap();
            }
        }

        add_drum_pattern(&mut project, drums);
        project.validate().unwrap();
        project
    }
}

fn add_drum_pattern(project: &mut Project, track: TrackId) {
    for bar in 0..4 {
        let start = bar as f64 * 4.0;
        for offset in [0.0, 1.75, 2.5] {
            project
                .add_note(track, start + offset, 0.2, 36, 0.95)
                .unwrap();
        }
        if bar % 2 == 1 {
            project.add_note(track, start + 3.5, 0.2, 36, 0.72).unwrap();
        }
        for offset in [1.0, 3.0] {
            project
                .add_note(track, start + offset, 0.2, 38, 0.86)
                .unwrap();
        }
        for step in 0..8 {
            let open = step == 7 && bar % 2 == 1;
            project
                .add_note(
                    track,
                    start + step as f64 * 0.5,
                    0.12,
                    if open { 46 } else { 42 },
                    if step % 2 == 0 { 0.55 } else { 0.36 },
                )
                .unwrap();
        }
        if bar == 3 {
            for (step, pitch) in [(0, 45), (1, 47), (2, 50)] {
                project
                    .add_note(track, start + 3.0 + step as f64 * 0.25, 0.15, pitch, 0.65)
                    .unwrap();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_has_a_name_and_valid_parameters() {
        let mut ids = std::collections::BTreeSet::new();
        let mut labels = std::collections::BTreeSet::new();
        for preset in InstrumentPreset::ALL {
            let instrument = preset.instrument();
            assert_eq!(instrument.name, preset.label());
            assert!(!preset.id().is_empty());
            assert!(!preset.description().is_empty());
            assert!(
                ids.insert(preset.id()),
                "duplicate preset ID: {}",
                preset.id()
            );
            assert!(
                labels.insert(preset.label()),
                "duplicate preset label: {}",
                preset.label()
            );
            crate::validate_instrument(&instrument).unwrap();
        }
        assert_eq!(ids.len(), 24);
    }

    #[test]
    fn demo_is_a_valid_multi_track_song() {
        let project = Project::demo();
        project.validate().unwrap();
        assert_eq!(project.tracks.len(), 4);
        assert!((project.duration_beats() - 15.92).abs() < 0.0001);
        assert_eq!(project.loop_end, 16.0);
        assert!(project.tracks.iter().all(|track| !track.notes.is_empty()));
    }
}
