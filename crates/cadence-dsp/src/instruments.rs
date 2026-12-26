use crate::Stereo;
use crate::envelope::Adsr;
use crate::filter::StateVariableFilter;
use crate::oscillator::Oscillator;
use cadence_core::{
    AdditiveParams, DrumParams, FilterMode, FmParams, Instrument, InstrumentKind, Note, NoteId,
    PluckParams, SynthParams, TrackId, Waveform, midi_to_hz,
};
use std::f32::consts::{PI, TAU};

pub(crate) struct Voice {
    pub serial: u64,
    pub note_id: NoteId,
    /// Physical-input articulation identity. Zero means legacy/editor input.
    pub gate_id: u64,
    pub track_id: TrackId,
    pub track_index: usize,
    pub pitch: u8,
    pub end_beat: Option<f64>,
    pub live: bool,
    /// Timed editor audition, released by the engine without a UI callback.
    pub audition: bool,
    pub release_samples: Option<u64>,
    kind: VoiceKind,
}

impl Voice {
    pub fn new(
        note: &Note,
        track_id: TrackId,
        track_index: usize,
        instrument: &Instrument,
        sample_rate: f32,
    ) -> Self {
        Self::build(
            note.id,
            track_id,
            track_index,
            note.pitch,
            note.velocity,
            Some(note.end()),
            false,
            instrument,
            sample_rate,
        )
    }

    pub fn new_live(
        track_id: TrackId,
        track_index: usize,
        pitch: u8,
        velocity: f32,
        instrument: &Instrument,
        sample_rate: f32,
    ) -> Self {
        Self::build(
            0,
            track_id,
            track_index,
            pitch,
            velocity,
            None,
            true,
            instrument,
            sample_rate,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn build(
        note_id: NoteId,
        track_id: TrackId,
        track_index: usize,
        pitch: u8,
        velocity: f32,
        end_beat: Option<f64>,
        live: bool,
        instrument: &Instrument,
        sample_rate: f32,
    ) -> Self {
        let kind = match &instrument.kind {
            InstrumentKind::Synth(params) => VoiceKind::Synth(SynthVoice::new(
                params.clone(),
                pitch,
                velocity,
                note_id,
                sample_rate,
            )),
            InstrumentKind::Fm(params) => {
                VoiceKind::Fm(FmVoice::new(params.clone(), pitch, velocity, sample_rate))
            }
            InstrumentKind::Pluck(params) => VoiceKind::Pluck(PluckVoice::new(
                params.clone(),
                pitch,
                velocity,
                note_id,
                sample_rate,
            )),
            InstrumentKind::Drums(params) => {
                VoiceKind::Drums(DrumVoice::new(params.clone(), pitch, velocity, sample_rate))
            }
            InstrumentKind::Additive(params) => VoiceKind::Additive(AdditiveVoice::new(
                params.clone(),
                pitch,
                velocity,
                sample_rate,
            )),
        };
        Self {
            serial: 0,
            note_id,
            gate_id: 0,
            track_id,
            track_index,
            pitch,
            end_beat,
            live,
            audition: false,
            release_samples: None,
            kind,
        }
    }

    pub fn next(&mut self) -> Option<Stereo> {
        self.kind.next()
    }

    pub fn note_off(&mut self) {
        self.kind.note_off();
    }

    pub fn is_finished(&self) -> bool {
        self.kind.is_finished()
    }
}

enum VoiceKind {
    Synth(SynthVoice),
    Fm(FmVoice),
    Pluck(PluckVoice),
    Drums(DrumVoice),
    Additive(AdditiveVoice),
}

impl VoiceKind {
    fn next(&mut self) -> Option<Stereo> {
        match self {
            Self::Synth(voice) => voice.next(),
            Self::Fm(voice) => voice.next(),
            Self::Pluck(voice) => voice.next(),
            Self::Drums(voice) => voice.next(),
            Self::Additive(voice) => voice.next(),
        }
    }

    fn note_off(&mut self) {
        match self {
            Self::Synth(voice) => voice.note_off(),
            Self::Fm(voice) => voice.note_off(),
            Self::Pluck(voice) => voice.note_off(),
            Self::Drums(_) => {}
            Self::Additive(voice) => voice.note_off(),
        }
    }

    fn is_finished(&self) -> bool {
        match self {
            Self::Synth(voice) => voice.finished,
            Self::Fm(voice) => voice.finished,
            Self::Pluck(voice) => voice.finished,
            Self::Drums(voice) => voice.finished,
            Self::Additive(voice) => voice.finished,
        }
    }
}

struct SynthVoice {
    params: SynthParams,
    oscillators: Vec<Oscillator>,
    pans: Vec<f32>,
    sub: Oscillator,
    amplitude: Adsr,
    filter_envelope: Adsr,
    filter_left: StateVariableFilter,
    filter_right: StateVariableFilter,
    frequency: f32,
    velocity: f32,
    sample_rate: f32,
    finished: bool,
}

impl SynthVoice {
    fn new(
        params: SynthParams,
        pitch: u8,
        velocity: f32,
        note_id: NoteId,
        sample_rate: f32,
    ) -> Self {
        let count = params.unison.clamp(1, 7) as usize;
        let mut oscillators = Vec::with_capacity(count);
        let mut pans = Vec::with_capacity(count);
        for index in 0..count {
            let fraction = if count > 1 {
                index as f32 / (count - 1) as f32 - 0.5
            } else {
                0.0
            };
            let phase = (note_id as f64 * 0.618_033_988_75 + index as f64 * 0.381_966_011_25)
                .rem_euclid(1.0);
            oscillators.push(Oscillator::with_phase(phase));
            pans.push((fraction * 2.0 * params.stereo_spread).clamp(-1.0, 1.0));
        }
        let mut amplitude = Adsr::new();
        let mut filter_envelope = Adsr::new();
        amplitude.note_on();
        filter_envelope.note_on();
        Self {
            params,
            oscillators,
            pans,
            sub: Oscillator::new(),
            amplitude,
            filter_envelope,
            filter_left: StateVariableFilter::new(),
            filter_right: StateVariableFilter::new(),
            frequency: midi_to_hz(pitch),
            velocity: velocity.clamp(0.0, 1.0),
            sample_rate,
            finished: false,
        }
    }

    fn next(&mut self) -> Option<Stereo> {
        if self.finished {
            return None;
        }
        let p = &self.params;
        let amplitude =
            self.amplitude
                .next(p.attack, p.decay, p.sustain, p.release, self.sample_rate);
        let filter_envelope = self.filter_envelope.next(
            p.attack,
            p.decay * 0.7,
            p.sustain,
            p.release,
            self.sample_rate,
        );
        if self.amplitude.is_idle() {
            self.finished = true;
            return None;
        }

        let count = self.oscillators.len();
        let normalization = 0.42 / (count as f32).sqrt();
        let drive = 1.0 + p.drive.clamp(0.0, 1.0) * 5.0;
        let drive_normalization = 1.0 / drive.tanh();
        let mut left = 0.0;
        let mut right = 0.0;
        for index in 0..count {
            let fraction = if count > 1 {
                index as f32 / (count - 1) as f32 - 0.5
            } else {
                0.0
            };
            let cents = fraction * p.detune;
            let frequency = self.frequency * 2.0_f32.powf(cents / 1200.0);
            let sample = self.oscillators[index].next(p.waveform, frequency, self.sample_rate)
                * normalization;
            let driven = (sample * drive).tanh() * drive_normalization;
            let angle = (self.pans[index] + 1.0) * PI * 0.25;
            left += driven * angle.cos();
            right += driven * angle.sin();
        }
        if p.sub_level > 0.0 {
            let sub = self
                .sub
                .next(Waveform::Sine, self.frequency * 0.5, self.sample_rate)
                * p.sub_level.clamp(0.0, 1.0)
                * 0.5;
            left += sub * 0.707;
            right += sub * 0.707;
        }

        let envelope_octaves = p.filter_env * filter_envelope * (0.65 + self.velocity * 0.35);
        let cutoff = p.cutoff * 2.0_f32.powf(envelope_octaves);
        left = self
            .filter_left
            .process(left, cutoff, p.resonance, p.filter_mode, self.sample_rate);
        right =
            self.filter_right
                .process(right, cutoff, p.resonance, p.filter_mode, self.sample_rate);
        let level = amplitude * self.velocity.powf(1.6) * p.volume.clamp(0.0, 1.5);
        Some([left * level, right * level])
    }

    fn note_off(&mut self) {
        self.amplitude.note_off();
        self.filter_envelope.note_off();
    }
}

struct FmVoice {
    params: FmParams,
    amplitude: Adsr,
    carrier_phase: f64,
    modulator_phase: f64,
    tine_phase: f64,
    previous: f32,
    time: f32,
    frequency: f32,
    velocity: f32,
    sample_rate: f32,
    pan: f32,
    finished: bool,
}

impl FmVoice {
    fn new(params: FmParams, pitch: u8, velocity: f32, sample_rate: f32) -> Self {
        let mut amplitude = Adsr::new();
        amplitude.note_on();
        Self {
            params,
            amplitude,
            carrier_phase: 0.0,
            modulator_phase: 0.0,
            tine_phase: 0.0,
            previous: 0.0,
            time: 0.0,
            frequency: midi_to_hz(pitch),
            velocity: velocity.clamp(0.0, 1.0),
            sample_rate,
            pan: (f32::from(pitch % 12) / 11.0 - 0.5) * 0.16,
            finished: false,
        }
    }

    fn next(&mut self) -> Option<Stereo> {
        if self.finished {
            return None;
        }
        let p = &self.params;
        let amplitude =
            self.amplitude
                .next(p.attack, p.decay, p.sustain, p.release, self.sample_rate);
        if self.amplitude.is_idle() {
            self.finished = true;
            return None;
        }
        let dt = 1.0 / self.sample_rate.max(1.0);
        let modulator = (TAU as f64 * self.modulator_phase
            + f64::from(self.previous * p.feedback.clamp(0.0, 0.8) * 3.0))
        .sin() as f32;
        let index = p.index.max(0.0) * (-self.time / p.index_decay.max(0.01)).exp();
        let carrier = (TAU as f64 * self.carrier_phase + f64::from(index * modulator)).sin() as f32;
        let tine =
            (TAU as f64 * self.tine_phase).sin() as f32 * (-self.time / 0.075).exp() * p.tine;
        let sample = (carrier + tine) * amplitude * self.velocity.powf(1.4) * p.volume * 0.55;
        self.previous = carrier;
        self.time += dt;
        self.carrier_phase = (self.carrier_phase + f64::from(self.frequency * dt)).rem_euclid(1.0);
        self.modulator_phase = (self.modulator_phase
            + f64::from(self.frequency * p.ratio.max(0.01) * dt))
        .rem_euclid(1.0);
        self.tine_phase = (self.tine_phase + f64::from(self.frequency * 7.03 * dt)).rem_euclid(1.0);
        let angle = (self.pan + 1.0) * PI * 0.25;
        Some([sample * angle.cos(), sample * angle.sin()])
    }

    fn note_off(&mut self) {
        self.amplitude.note_off();
    }
}

struct PluckVoice {
    params: PluckParams,
    buffer: Vec<f32>,
    write_index: usize,
    delay_samples: f32,
    previous: f32,
    feedback: f32,
    damping: f32,
    time: f32,
    velocity: f32,
    sample_rate: f32,
    release_samples: Option<usize>,
    finished: bool,
}

impl PluckVoice {
    fn new(
        params: PluckParams,
        pitch: u8,
        velocity: f32,
        note_id: NoteId,
        sample_rate: f32,
    ) -> Self {
        let frequency = midi_to_hz(pitch).max(20.0);
        let delay_samples = sample_rate / frequency;
        let length = (delay_samples.ceil() as usize + 4).clamp(8, sample_rate as usize);
        let mut buffer = vec![0.0; length];
        let mut random = noise_seed(note_id, pitch);
        let brightness = params.brightness.clamp(0.03, 0.98);
        let mut filtered = 0.0;
        for sample in &mut buffer {
            let noise = next_noise(&mut random);
            filtered += brightness * (noise - filtered);
            *sample = filtered;
        }
        let decay = params.decay.clamp(0.05, 20.0);
        Self {
            feedback: (-6.907_755 / (decay * sample_rate.max(1.0))).exp(),
            damping: params.damping.clamp(0.0, 0.85),
            params,
            buffer,
            write_index: 0,
            delay_samples,
            previous: 0.0,
            time: 0.0,
            velocity: velocity.clamp(0.0, 1.0),
            sample_rate,
            release_samples: None,
            finished: false,
        }
    }

    fn read_delayed(&self, extra_delay: f32) -> f32 {
        let length = self.buffer.len();
        let read =
            (self.write_index as f32 - self.delay_samples - extra_delay).rem_euclid(length as f32);
        let first = read.floor() as usize % length;
        let second = (first + 1) % length;
        let fraction = read - read.floor();
        self.buffer[first] * (1.0 - fraction) + self.buffer[second] * fraction
    }

    fn next(&mut self) -> Option<Stereo> {
        if self.finished {
            return None;
        }
        let sample = self.read_delayed(0.0);
        let right = self.read_delayed(0.35);
        let filter_amount = self.damping * 0.5;
        let filtered = sample * (1.0 - filter_amount) + self.previous * filter_amount;
        self.previous = sample;
        self.buffer[self.write_index] = filtered * self.feedback;
        self.write_index = (self.write_index + 1) % self.buffer.len();
        self.time += 1.0 / self.sample_rate.max(1.0);

        if let Some(samples) = &mut self.release_samples {
            *samples = samples.saturating_sub(1);
            if *samples == 0 {
                self.finished = true;
            }
        }
        if self.time > self.params.decay.clamp(0.05, 20.0) * 1.5 + 0.5 {
            self.finished = true;
        }
        let level = self.velocity.powf(1.3) * self.params.volume * 0.72;
        Some([sample * level, right * level * 0.96])
    }

    fn note_off(&mut self) {
        self.damping = self.damping.max(0.65);
        self.release_samples = Some((self.sample_rate * 0.12) as usize);
    }
}

struct AdditiveVoice {
    params: AdditiveParams,
    phases: [f64; 6],
    amplitude: Adsr,
    frequency: f32,
    velocity: f32,
    sample_rate: f32,
    finished: bool,
}

impl AdditiveVoice {
    fn new(params: AdditiveParams, pitch: u8, velocity: f32, sample_rate: f32) -> Self {
        let mut amplitude = Adsr::new();
        amplitude.note_on();
        Self {
            params,
            phases: [0.0; 6],
            amplitude,
            frequency: midi_to_hz(pitch),
            velocity: velocity.clamp(0.0, 1.0),
            sample_rate,
            finished: false,
        }
    }

    fn next(&mut self) -> Option<Stereo> {
        if self.finished {
            return None;
        }
        let p = &self.params;
        let amplitude =
            self.amplitude
                .next(p.attack, p.decay, p.sustain, p.release, self.sample_rate);
        if self.amplitude.is_idle() {
            self.finished = true;
            return None;
        }
        let dt = 1.0 / self.sample_rate.max(1.0);
        let normalization = 0.7
            / p.harmonics
                .iter()
                .map(|level| level.abs())
                .sum::<f32>()
                .max(1.0);
        let mut left = 0.0;
        let mut right = 0.0;
        for index in 0..p.harmonics.len() {
            let harmonic = index + 1;
            let frequency = self.frequency * harmonic as f32;
            // Avoid aliasing and unnecessary work for partials above Nyquist.
            if frequency >= self.sample_rate * 0.45 {
                continue;
            }
            let phase = &mut self.phases[index];
            let sample = ((TAU as f64) * *phase).sin() as f32
                * p.harmonics[index].clamp(0.0, 1.0)
                * normalization;
            let pan = (index as f32 / (p.harmonics.len() - 1) as f32 - 0.5)
                * p.stereo_spread.clamp(0.0, 1.0)
                * 0.5;
            let angle = (pan + 1.0) * PI * 0.25;
            left += sample * angle.cos();
            right += sample * angle.sin();
            *phase = (*phase + f64::from(frequency * dt)).rem_euclid(1.0);
        }
        let level = amplitude * self.velocity.powf(1.35) * p.volume.clamp(0.0, 1.5) * 0.7;
        Some([left * level, right * level])
    }

    fn note_off(&mut self) {
        self.amplitude.note_off();
    }
}

#[derive(Clone, Copy)]
enum DrumKind {
    Kick,
    Snare,
    Clap,
    Hat { open: bool },
    Tom { frequency: f32 },
    Rim,
    Cowbell,
    Crash,
}

struct DrumVoice {
    kind: DrumKind,
    params: DrumParams,
    filter: StateVariableFilter,
    filter_mode: FilterMode,
    phase: f32,
    metal_phases: Vec<f32>,
    random: u32,
    time: f32,
    duration: f32,
    velocity: f32,
    sample_rate: f32,
    pan: f32,
    finished: bool,
}

impl DrumVoice {
    fn new(params: DrumParams, pitch: u8, velocity: f32, sample_rate: f32) -> Self {
        let kind = match pitch {
            35 | 36 => DrumKind::Kick,
            38 | 40 => DrumKind::Snare,
            39 => DrumKind::Clap,
            42 => DrumKind::Hat { open: false },
            46 => DrumKind::Hat { open: true },
            45 | 47 | 48 | 50 => DrumKind::Tom {
                frequency: midi_to_hz(pitch) * 1.5,
            },
            37 => DrumKind::Rim,
            56 => DrumKind::Cowbell,
            49 | 51 | 52 | 53 | 55 | 57 | 59 => DrumKind::Crash,
            0..=34 => DrumKind::Kick,
            41 | 43 | 44 => DrumKind::Tom {
                frequency: midi_to_hz(pitch),
            },
            _ => DrumKind::Hat { open: false },
        };
        let decay = params.decay.clamp(0.1, 4.0);
        let duration = match kind {
            DrumKind::Kick => 0.8 * decay + 0.1,
            DrumKind::Snare => 0.65 * decay + 0.08,
            DrumKind::Clap => 0.55 * decay + 0.08,
            DrumKind::Hat { open: false } => 0.42 * decay + 0.03,
            DrumKind::Hat { open: true } => 2.8 * decay + 0.1,
            DrumKind::Tom { .. } => 1.1 * decay + 0.08,
            DrumKind::Rim => 0.18,
            DrumKind::Cowbell => 0.65 * decay + 0.05,
            DrumKind::Crash => 4.5 * decay + 0.2,
        };
        let filter_mode = match kind {
            DrumKind::Snare | DrumKind::Clap | DrumKind::Rim | DrumKind::Cowbell => {
                FilterMode::BandPass
            }
            DrumKind::Hat { .. } | DrumKind::Crash => FilterMode::HighPass,
            _ => FilterMode::LowPass,
        };
        let pan = match kind {
            DrumKind::Hat { .. } => 0.16,
            DrumKind::Rim => -0.18,
            DrumKind::Tom { .. } => (f32::from(pitch) - 47.0) / 30.0,
            _ => 0.0,
        };
        Self {
            kind,
            params,
            filter: StateVariableFilter::new(),
            filter_mode,
            phase: 0.0,
            metal_phases: vec![0.0; 6],
            random: noise_seed(pitch as u64, pitch),
            time: 0.0,
            duration,
            velocity: velocity.clamp(0.0, 1.0),
            sample_rate,
            pan: pan.clamp(-0.6, 0.6),
            finished: false,
        }
    }

    fn next(&mut self) -> Option<Stereo> {
        if self.finished {
            return None;
        }
        if self.time >= self.duration {
            self.finished = true;
            return None;
        }
        let dt = 1.0 / self.sample_rate.max(1.0);
        let t = self.time;
        let decay = self.params.decay.clamp(0.1, 4.0);
        let tone = self.params.tone.clamp(0.0, 1.0);
        let noise = next_noise(&mut self.random);
        let mut sample = match self.kind {
            DrumKind::Kick => {
                let frequency = 43.0 + tone * 18.0 + 125.0 * (-t * 24.0).exp();
                self.phase = (self.phase + frequency * dt).rem_euclid(1.0);
                let body = (TAU * self.phase).sin() * (-t / (0.3 * decay)).exp();
                let click = noise * (-t / 0.012).exp() * (0.12 + tone * 0.2);
                (body * 1.25 + click).tanh()
            }
            DrumKind::Snare => {
                self.phase = (self.phase + (175.0 + tone * 55.0) * dt).rem_euclid(1.0);
                let filtered = self.filter.process(
                    noise,
                    1_500.0 + tone * 2_800.0,
                    0.35,
                    self.filter_mode,
                    self.sample_rate,
                );
                filtered * (-t / (0.17 * decay)).exp() * 1.8
                    + (TAU * self.phase).sin() * (-t / (0.085 * decay)).exp() * 0.38
            }
            DrumKind::Clap => {
                let filtered = self.filter.process(
                    noise,
                    1_100.0 + tone * 1_800.0,
                    0.5,
                    self.filter_mode,
                    self.sample_rate,
                );
                let mut envelope = (-t / (0.2 * decay)).exp() * 0.32;
                for offset in [0.0, 0.018, 0.036] {
                    if t >= offset {
                        let local = t - offset;
                        envelope += (-local / 0.012).exp() * 0.75;
                    }
                }
                filtered * envelope * 2.2
            }
            DrumKind::Hat { open } => {
                let metal = self.metal(noise, 260.0 + tone * 190.0, dt);
                let filtered = self.filter.process(
                    noise * 0.7 + metal * 0.3,
                    5_200.0 + tone * 2_500.0,
                    0.25,
                    self.filter_mode,
                    self.sample_rate,
                );
                let tau = if open { 0.42 * decay } else { 0.055 * decay };
                filtered * (-t / tau).exp() * 1.5
            }
            DrumKind::Tom { frequency } => {
                let modulated = frequency * (1.0 + 0.55 * (-t * 18.0).exp());
                self.phase = (self.phase + modulated * dt).rem_euclid(1.0);
                (TAU * self.phase).sin() * (-t / (0.3 * decay)).exp()
                    + noise * (-t / 0.01).exp() * 0.08
            }
            DrumKind::Rim => {
                self.phase = (self.phase + (1_650.0 + tone * 350.0) * dt).rem_euclid(1.0);
                let filtered =
                    self.filter
                        .process(noise, 1_800.0, 0.65, self.filter_mode, self.sample_rate);
                ((TAU * self.phase).sin() * 0.45 + filtered) * (-t / 0.035).exp()
            }
            DrumKind::Cowbell => {
                self.phase = (self.phase + 540.0 * dt).rem_euclid(1.0);
                let second = (TAU * self.phase * 1.48).sin();
                let first = if (TAU * self.phase).sin() >= 0.0 {
                    0.5
                } else {
                    -0.5
                };
                let raw = first + if second >= 0.0 { 0.5 } else { -0.5 };
                self.filter.process(
                    raw,
                    1_800.0 + tone * 1_500.0,
                    0.55,
                    self.filter_mode,
                    self.sample_rate,
                ) * (-t / (0.14 * decay)).exp()
                    * 1.8
            }
            DrumKind::Crash => {
                let metal = self.metal(noise, 310.0 + tone * 170.0, dt);
                let filtered = self.filter.process(
                    noise * 0.65 + metal * 0.35,
                    4_200.0 + tone * 2_000.0,
                    0.2,
                    self.filter_mode,
                    self.sample_rate,
                );
                filtered * (-t / (1.25 * decay)).exp() * 1.25
            }
        };
        sample *= self.velocity.powf(1.45) * self.params.volume * 0.72;
        self.time += dt;
        let angle = (self.pan + 1.0) * PI * 0.25;
        Some([sample * angle.cos(), sample * angle.sin()])
    }

    fn metal(&mut self, noise: f32, base: f32, dt: f32) -> f32 {
        const RATIOS: [f32; 6] = [2.0, 3.17, 4.41, 5.73, 6.79, 8.11];
        let mut sum = noise * 0.08;
        for (phase, ratio) in self.metal_phases.iter_mut().zip(RATIOS) {
            *phase = (*phase + base * ratio * dt).rem_euclid(1.0);
            sum += (TAU * *phase).sin() / RATIOS.len() as f32;
        }
        sum
    }
}

fn noise_seed(note_id: NoteId, pitch: u8) -> u32 {
    (note_id as u32)
        .wrapping_mul(1_664_525)
        .wrapping_add(u32::from(pitch).wrapping_mul(1_013_904_223))
        .wrapping_add(0x9E37_79B9)
}

fn next_noise(state: &mut u32) -> f32 {
    *state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    (*state >> 8) as f32 / 8_388_608.0 - 1.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadence_core::InstrumentPreset;

    #[test]
    fn every_instrument_renders_finite_non_silent_audio() {
        for preset in InstrumentPreset::ALL {
            let instrument = preset.instrument();
            let pitch = if matches!(instrument.kind, InstrumentKind::Drums(_)) {
                36
            } else {
                60
            };
            let note = Note {
                id: 7,
                start: 0.0,
                duration: 0.25,
                pitch,
                velocity: 0.9,
            };
            let mut voice = Voice::new(&note, 1, 0, &instrument, 48_000.0);
            let mut energy = 0.0;
            for index in 0..9_600 {
                if index == 4_800 {
                    voice.note_off();
                }
                if let Some(sample) = voice.next() {
                    assert!(sample[0].is_finite() && sample[1].is_finite());
                    energy += sample[0].abs() + sample[1].abs();
                }
            }
            assert!(energy > 0.001, "{} was silent", preset.label());
        }
    }

    #[test]
    fn released_synth_voice_finishes() {
        let instrument = InstrumentPreset::AnalogPad.instrument();
        let note = Note {
            id: 1,
            start: 0.0,
            duration: 0.1,
            pitch: 60,
            velocity: 0.8,
        };
        let mut voice = Voice::new(&note, 1, 0, &instrument, 48_000.0);
        for _ in 0..1_000 {
            voice.next();
        }
        voice.note_off();
        for _ in 0..100_000 {
            if voice.next().is_none() {
                break;
            }
        }
        assert!(voice.is_finished());
    }

    #[test]
    fn additive_voice_is_finite_and_releases() {
        let instrument = InstrumentPreset::TonewheelOrgan.instrument();
        let note = Note {
            id: 9,
            start: 0.0,
            duration: 0.1,
            pitch: 60,
            velocity: 0.8,
        };
        let mut voice = Voice::new(&note, 1, 0, &instrument, 48_000.0);
        for _ in 0..1_000 {
            if let Some(sample) = voice.next() {
                assert!(sample[0].is_finite() && sample[1].is_finite());
            }
        }
        voice.note_off();
        for _ in 0..100_000 {
            if voice.next().is_none() {
                break;
            }
        }
        assert!(voice.is_finished());
    }
}
