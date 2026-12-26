use crate::Stereo;
use crate::effects::{MasterBus, PingPongDelay, Reverb};
use crate::instruments::Voice;
use cadence_core::{Instrument, NoteId, Project, TrackId};
use std::collections::HashMap;
use std::f32::consts::PI;

pub const MAX_VOICES: usize = 128;
pub const RENDER_BLOCK_FRAMES: usize = 128;
const MAX_RENDER_SECONDS: u64 = 30 * 60;

#[derive(Clone, Debug, PartialEq)]
pub enum LiveEvent {
    NoteOn {
        track_id: TrackId,
        pitch: u8,
        velocity: f32,
    },
    NoteOff {
        track_id: TrackId,
        pitch: u8,
    },
    /// Physical MIDI input with an exact articulation identity.
    GateNoteOn {
        gate_id: u64,
        track_id: TrackId,
        pitch: u8,
        velocity: f32,
    },
    GateNoteOff {
        gate_id: u64,
    },
    /// Editor audition with an engine-timed gate, so even a fast click sounds.
    Audition {
        track_id: TrackId,
        pitch: u8,
        velocity: f32,
        duration_seconds: f32,
    },
    /// Audition an unsaved instrument through a track's mixer and effects.
    /// The project remains unchanged; this is used by the custom creator.
    AuditionInstrument {
        track_id: TrackId,
        instrument: Instrument,
        pitch: u8,
        velocity: f32,
        duration_seconds: f32,
    },
    AllNotesOff,
}

#[derive(Clone, Copy, Debug)]
enum EventKind {
    NoteOn {
        track_index: usize,
        note_index: usize,
    },
    NoteOff {
        note_id: NoteId,
    },
}

#[derive(Clone, Copy, Debug)]
struct BlockEvent {
    frame: usize,
    /// Note-off events sort before note-on events at the same frame.
    order: u8,
    kind: EventKind,
}

struct TrackState {
    delay: PingPongDelay,
    reverb: Reverb,
}

impl TrackState {
    fn new(sample_rate: u32) -> Self {
        Self {
            delay: PingPongDelay::new(sample_rate),
            reverb: Reverb::new(sample_rate),
        }
    }

    fn reset(&mut self) {
        self.delay.reset();
        self.reverb.reset();
    }
}

/// Stateful polyphonic renderer shared by the device callback and offline export.
///
/// Call `prepare` before entering a real-time callback. Subsequent blocks reuse
/// their voice and track buffers; no files, locks, or network resources are used.
pub struct RenderEngine {
    sample_rate: u32,
    voices: Vec<Voice>,
    next_serial: u64,
    track_states: HashMap<TrackId, TrackState>,
    track_buffers: Vec<Vec<Stereo>>,
    /// Peak contribution of each track since the current meter window began.
    /// Indexed like `project.tracks`; IDs are published by the app alongside
    /// these values so track reordering cannot misattribute a meter.
    track_peaks: Vec<Stereo>,
    master: MasterBus,
    last_block_end: Option<f64>,
    peak: f32,
}

impl RenderEngine {
    pub fn new(sample_rate: u32) -> Self {
        let sample_rate = sample_rate.clamp(8_000, 384_000);
        Self {
            sample_rate,
            voices: Vec::with_capacity(MAX_VOICES),
            next_serial: 1,
            track_states: HashMap::new(),
            track_buffers: Vec::new(),
            track_peaks: Vec::new(),
            master: MasterBus::new(),
            last_block_end: None,
            peak: 0.0,
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Allocates all track buffers and effect states before real-time use.
    pub fn prepare(&mut self, project: &Project, block_frames: usize) {
        self.track_buffers
            .resize_with(project.tracks.len(), Vec::new);
        for buffer in &mut self.track_buffers {
            buffer.resize(block_frames.max(1), [0.0; 2]);
        }
        self.track_peaks.resize(project.tracks.len(), [0.0; 2]);
        for track in &project.tracks {
            self.track_states
                .entry(track.id)
                .or_insert_with(|| TrackState::new(self.sample_rate));
        }
    }

    /// Clears voices and effect tails, for example after a seek or loop wrap.
    pub fn reset(&mut self) {
        self.reset_dsp();
        self.reset_meter();
    }

    fn reset_dsp(&mut self) {
        self.voices.clear();
        for state in self.track_states.values_mut() {
            state.reset();
        }
        self.master.reset();
        self.last_block_end = None;
    }

    /// Start a new meter window without clearing voices or effect tails.
    /// The realtime callback calls this once per device buffer, then reads
    /// the accumulated master and per-track peaks after rendering it.
    pub fn reset_meter(&mut self) {
        self.peak = 0.0;
        self.track_peaks.fill([0.0; 2]);
    }

    /// Reset DSP state at a realtime discontinuity while preserving peaks
    /// already accumulated for the current device buffer.
    pub fn reset_preserving_meter(&mut self) {
        self.reset_dsp();
    }

    pub fn active_voices(&self) -> usize {
        self.voices.len()
    }

    pub fn peak(&self) -> f32 {
        self.peak
    }

    /// Post-effects, post-fader, post-pan peak contribution for each track,
    /// indexed like `project.tracks`.
    pub fn track_peaks(&self) -> &[Stereo] {
        &self.track_peaks
    }

    /// Renders the sequencer for one block. `start_beat` must advance by exactly
    /// the previous block's length; any discontinuity is treated as a seek.
    pub fn render_block(
        &mut self,
        project: &Project,
        start_beat: f64,
        frames: usize,
        output: &mut [Stereo],
    ) {
        self.render_block_inner(project, start_beat, frames, output, false);
    }

    /// Realtime variant that preserves meter peaks accumulated earlier in the
    /// same device buffer across a seek or loop-wrap DSP reset.
    pub fn render_block_realtime(
        &mut self,
        project: &Project,
        start_beat: f64,
        frames: usize,
        output: &mut [Stereo],
    ) {
        self.render_block_inner(project, start_beat, frames, output, true);
    }

    fn render_block_inner(
        &mut self,
        project: &Project,
        start_beat: f64,
        frames: usize,
        output: &mut [Stereo],
        preserve_meter: bool,
    ) {
        let frames = frames.min(output.len());
        let beats_per_frame = f64::from(project.tempo.max(1.0)) / (60.0 * self.sample_rate as f64);
        let end_beat = start_beat + frames as f64 * beats_per_frame;
        let discontinuous = self
            .last_block_end
            .is_none_or(|expected| (expected - start_beat).abs() > 0.000_001);
        if discontinuous {
            if preserve_meter {
                self.reset_preserving_meter();
            } else {
                self.reset();
            }
        }
        self.prepare(project, frames.max(RENDER_BLOCK_FRAMES));
        self.render_internal(project, start_beat, frames, output, true);
        self.last_block_end = Some(end_beat);
    }

    /// Renders held keyboard voices and effect tails without advancing or
    /// triggering the arrangement. Used while the transport is paused.
    pub fn render_live_block(&mut self, project: &Project, frames: usize, output: &mut [Stereo]) {
        let frames = frames.min(output.len());
        self.prepare(project, frames.max(RENDER_BLOCK_FRAMES));
        self.render_internal(project, 0.0, frames, output, false);
    }

    pub fn handle_live_event(&mut self, project: &Project, event: LiveEvent) {
        match event {
            LiveEvent::NoteOn {
                track_id,
                pitch,
                velocity,
            } => self.start_live_voice(project, track_id, pitch, velocity, None),
            LiveEvent::GateNoteOn {
                gate_id,
                track_id,
                pitch,
                velocity,
            } => self.start_gated_voice(project, gate_id, track_id, pitch, velocity),
            LiveEvent::GateNoteOff { gate_id } => {
                for voice in &mut self.voices {
                    if voice.live && voice.gate_id == gate_id {
                        voice.note_off();
                    }
                }
            }
            LiveEvent::Audition {
                track_id,
                pitch,
                velocity,
                duration_seconds,
            } => self.start_live_voice(project, track_id, pitch, velocity, Some(duration_seconds)),
            LiveEvent::AuditionInstrument {
                track_id,
                instrument,
                pitch,
                velocity,
                duration_seconds,
            } => {
                if let Some(track_index) =
                    project.tracks.iter().position(|track| track.id == track_id)
                {
                    self.start_instrument_voice(
                        track_id,
                        track_index,
                        0,
                        &instrument,
                        pitch,
                        velocity,
                        Some(duration_seconds),
                    );
                }
            }
            LiveEvent::NoteOff { track_id, pitch } => {
                for voice in &mut self.voices {
                    if voice.live
                        && !voice.audition
                        && voice.track_id == track_id
                        && voice.pitch == pitch
                    {
                        voice.note_off();
                    }
                }
            }
            LiveEvent::AllNotesOff => {
                for voice in &mut self.voices {
                    voice.release_samples = None;
                    voice.note_off();
                }
            }
        }
    }

    fn start_gated_voice(
        &mut self,
        project: &Project,
        gate_id: u64,
        track_id: TrackId,
        pitch: u8,
        velocity: f32,
    ) {
        let Some(track_index) = project.tracks.iter().position(|track| track.id == track_id) else {
            return;
        };
        let instrument = &project.tracks[track_index].instrument;
        self.start_instrument_voice(
            track_id,
            track_index,
            gate_id,
            instrument,
            pitch,
            velocity,
            None,
        );
    }

    fn start_live_voice(
        &mut self,
        project: &Project,
        track_id: TrackId,
        pitch: u8,
        velocity: f32,
        audition_seconds: Option<f32>,
    ) {
        let Some(track_index) = project.tracks.iter().position(|track| track.id == track_id) else {
            return;
        };
        let instrument = &project.tracks[track_index].instrument;
        self.start_instrument_voice(
            track_id,
            track_index,
            0,
            instrument,
            pitch,
            velocity,
            audition_seconds,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn start_instrument_voice(
        &mut self,
        track_id: TrackId,
        track_index: usize,
        gate_id: u64,
        instrument: &Instrument,
        pitch: u8,
        velocity: f32,
        audition_seconds: Option<f32>,
    ) {
        if audition_seconds.is_some() {
            // One editor audition per track: release the previous timed voice
            // smoothly instead of stacking clicks while dragging across pitches.
            for voice in &mut self.voices {
                if voice.audition && voice.track_id == track_id {
                    voice.release_samples = None;
                    voice.note_off();
                }
            }
        }
        let mut voice = Voice::new_live(
            track_id,
            track_index,
            pitch.min(127),
            velocity,
            instrument,
            self.sample_rate as f32,
        );
        voice.gate_id = gate_id;
        if let Some(seconds) = audition_seconds {
            voice.audition = true;
            let samples = (seconds.clamp(0.01, 2.0) * self.sample_rate as f32).round() as u64;
            voice.release_samples = Some(samples.max(1));
        }
        self.push_voice(voice);
    }

    fn push_voice(&mut self, mut voice: Voice) {
        voice.serial = self.next_serial;
        self.next_serial = self.next_serial.wrapping_add(1).max(1);
        if self.voices.len() >= MAX_VOICES {
            if let Some(index) = self.voices.iter().position(|voice| voice.is_finished()) {
                self.voices.remove(index);
            } else if let Some((index, _)) = self
                .voices
                .iter()
                .enumerate()
                .min_by_key(|(_, voice)| voice.serial)
            {
                self.voices.remove(index);
            }
        }
        self.voices.push(voice);
    }

    fn apply_event(&mut self, project: &Project, event: BlockEvent) {
        match event.kind {
            EventKind::NoteOn {
                track_index,
                note_index,
            } => {
                let Some(track) = project.tracks.get(track_index) else {
                    return;
                };
                let Some(note) = track.notes.get(note_index) else {
                    return;
                };
                let voice = Voice::new(
                    note,
                    track.id,
                    track_index,
                    &track.instrument,
                    self.sample_rate as f32,
                );
                self.push_voice(voice);
            }
            EventKind::NoteOff { note_id } => {
                for voice in &mut self.voices {
                    if !voice.live && voice.note_id == note_id {
                        voice.note_off();
                    }
                }
            }
        }
    }

    fn render_internal(
        &mut self,
        project: &Project,
        start_beat: f64,
        frames: usize,
        output: &mut [Stereo],
        schedule: bool,
    ) {
        output.fill([0.0; 2]);
        if frames == 0 {
            return;
        }
        if project.tracks.is_empty() {
            self.peak = 0.0;
            self.track_peaks.clear();
            return;
        }
        self.track_buffers
            .resize_with(project.tracks.len(), Vec::new);
        self.track_peaks.resize(project.tracks.len(), [0.0; 2]);
        for buffer in &mut self.track_buffers {
            buffer.resize(frames, [0.0; 2]);
            buffer.fill([0.0; 2]);
        }

        let mut events = if schedule {
            self.events_for_block(project, start_beat, frames)
        } else {
            Vec::new()
        };
        events.sort_by_key(|event| (event.frame, event.order));

        if schedule {
            for voice in &mut self.voices {
                if !voice.live && voice.end_beat.is_some_and(|end| end <= start_beat) {
                    // Also releases a voice whose note was deleted during playback.
                    voice.note_off();
                }
            }
        }

        let mut event_index = 0;
        for frame in 0..frames {
            while event_index < events.len() && events[event_index].frame == frame {
                self.apply_event(project, events[event_index]);
                event_index += 1;
            }

            let mut voice_index = 0;
            while voice_index < self.voices.len() {
                let voice = &mut self.voices[voice_index];
                let valid_track = project
                    .tracks
                    .get(voice.track_index)
                    .is_some_and(|track| track.id == voice.track_id);
                if !valid_track {
                    self.voices.swap_remove(voice_index);
                    continue;
                }
                let track_index = voice.track_index;
                let sample = voice.next();
                let release_now = if let Some(remaining) = voice.release_samples.as_mut() {
                    *remaining = (*remaining).saturating_sub(1);
                    *remaining == 0
                } else {
                    false
                };
                if release_now {
                    voice.release_samples = None;
                    voice.note_off();
                }
                if let Some(sample) = sample {
                    let buffer = &mut self.track_buffers[track_index][frame];
                    buffer[0] += sample[0];
                    buffer[1] += sample[1];
                    voice_index += 1;
                } else {
                    self.voices.swap_remove(voice_index);
                }
            }
        }
        while event_index < events.len() {
            self.apply_event(project, events[event_index]);
            event_index += 1;
        }

        self.mix_project(project, frames, output);
    }

    fn events_for_block(
        &self,
        project: &Project,
        start_beat: f64,
        frames: usize,
    ) -> Vec<BlockEvent> {
        let beats_per_frame = f64::from(project.tempo.max(1.0)) / (60.0 * self.sample_rate as f64);
        let block_end = start_beat + frames as f64 * beats_per_frame;
        let mut events = Vec::new();
        for (track_index, track) in project.tracks.iter().enumerate() {
            for (note_index, note) in track.notes.iter().enumerate() {
                if note.start >= start_beat && note.start < block_end {
                    let frame = (((note.start - start_beat) / beats_per_frame).floor() as isize)
                        .clamp(0, frames.saturating_sub(1) as isize)
                        as usize;
                    events.push(BlockEvent {
                        frame,
                        order: 1,
                        kind: EventKind::NoteOn {
                            track_index,
                            note_index,
                        },
                    });
                }
                let note_end = note.end();
                if note_end > start_beat && note_end <= block_end {
                    let frame = (((note_end - start_beat) / beats_per_frame).ceil() as isize)
                        .clamp(0, frames as isize) as usize;
                    events.push(BlockEvent {
                        frame,
                        order: 0,
                        kind: EventKind::NoteOff { note_id: note.id },
                    });
                }
            }
        }
        events
    }

    fn mix_project(&mut self, project: &Project, frames: usize, output: &mut [Stereo]) {
        let any_solo = project.tracks.iter().any(|track| track.solo);
        for (frame, output_frame) in output.iter_mut().enumerate().take(frames) {
            let mut mix = [0.0; 2];
            for (track_index, track) in project.tracks.iter().enumerate() {
                if track.mute || (any_solo && !track.solo) {
                    if let Some(peaks) = self.track_peaks.get_mut(track_index) {
                        *peaks = [0.0; 2];
                    }
                    continue;
                }
                let input = self.track_buffers[track_index][frame];
                let drive = track.effects.drive.clamp(0.0, 1.0);
                let driven = if drive > 0.0 {
                    let gain = 1.0 + drive * 5.0;
                    [
                        (input[0] * gain).tanh() / gain.tanh(),
                        (input[1] * gain).tanh() / gain.tanh(),
                    ]
                } else {
                    input
                };
                let state = self
                    .track_states
                    .entry(track.id)
                    .or_insert_with(|| TrackState::new(self.sample_rate));
                let delay_seconds = track.effects.delay_beats.max(0.01) * 60.0 / project.tempo;
                let delayed = state.delay.process_at_rate(
                    driven,
                    delay_seconds,
                    self.sample_rate as f32,
                    track.effects.feedback,
                    track.effects.delay_mix,
                );
                let reverberated = state.reverb.process(
                    delayed,
                    track.effects.reverb_mix,
                    track.effects.reverb_size,
                );
                let angle = (track.pan.clamp(-1.0, 1.0) + 1.0) * PI * 0.25;
                let volume = track.volume.clamp(0.0, 1.5);
                let panned = [
                    reverberated[0] * angle.cos() * volume,
                    reverberated[1] * angle.sin() * volume,
                ];
                if let Some(peaks) = self.track_peaks.get_mut(track_index) {
                    peaks[0] = peaks[0].max(panned[0].abs());
                    peaks[1] = peaks[1].max(panned[1].abs());
                }
                mix[0] += panned[0];
                mix[1] += panned[1];
            }
            let sample = self
                .master
                .process(mix, project.master_volume, project.master_limiter);
            *output_frame = sample;
            self.peak = self.peak.max(sample[0].abs()).max(sample[1].abs());
        }
    }
}

#[derive(Clone, Debug)]
pub struct AudioBuffer {
    sample_rate: u32,
    frames: Vec<Stereo>,
}

impl AudioBuffer {
    pub fn from_frames(sample_rate: u32, frames: Vec<Stereo>) -> Self {
        Self {
            sample_rate: sample_rate.clamp(8_000, 384_000),
            frames,
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn frames(&self) -> &[[f32; 2]] {
        &self.frames
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    pub fn duration_seconds(&self) -> f64 {
        self.frames.len() as f64 / f64::from(self.sample_rate.max(1))
    }

    pub fn peak(&self) -> f32 {
        self.frames.iter().fold(0.0_f32, |peak, frame| {
            peak.max(frame[0].abs()).max(frame[1].abs())
        })
    }

    pub fn interleaved(&self) -> Vec<f32> {
        let mut samples = Vec::with_capacity(self.frames.len() * 2);
        for frame in &self.frames {
            samples.push(frame[0]);
            samples.push(frame[1]);
        }
        samples
    }
}

/// Renders the complete arrangement once, plus an effects/release tail.
pub fn render_project(
    project: &Project,
    sample_rate: u32,
    tail_seconds: f32,
) -> Result<AudioBuffer, String> {
    project.validate().map_err(|error| error.to_string())?;
    let sample_rate = sample_rate.clamp(8_000, 384_000);
    let duration_beats = project.duration_beats();
    if duration_beats <= 0.0 {
        return Ok(AudioBuffer {
            sample_rate,
            frames: Vec::new(),
        });
    }
    let seconds =
        duration_beats * 60.0 / f64::from(project.tempo) + f64::from(tail_seconds.max(0.0));
    if seconds > MAX_RENDER_SECONDS as f64 {
        return Err(format!(
            "render exceeds the {MAX_RENDER_SECONDS} second safety limit"
        ));
    }
    let total_frames = (seconds * f64::from(sample_rate)).ceil() as usize;
    let mut frames = vec![[0.0; 2]; total_frames];
    let mut engine = RenderEngine::new(sample_rate);
    engine.prepare(project, RENDER_BLOCK_FRAMES);
    let beats_per_frame = f64::from(project.tempo) / (60.0 * f64::from(sample_rate));
    for (block_index, block) in frames.chunks_mut(RENDER_BLOCK_FRAMES).enumerate() {
        let start_beat = (block_index * RENDER_BLOCK_FRAMES) as f64 * beats_per_frame;
        engine.render_block(project, start_beat, block.len(), block);
    }
    Ok(AudioBuffer {
        sample_rate,
        frames,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadence_core::{InstrumentKind, InstrumentPreset, SynthParams};

    fn tiny_project() -> Project {
        let mut project = Project::new("DSP test");
        project.tempo = 120.0;
        project.master_volume = 0.8;
        let track = project.add_track(InstrumentPreset::SupersawLead.instrument());
        project.track_mut(track).unwrap().effects.reverb_mix = 0.0;
        project.track_mut(track).unwrap().effects.delay_mix = 0.0;
        if let InstrumentKind::Synth(SynthParams {
            release, attack, ..
        }) = &mut project.track_mut(track).unwrap().instrument.kind
        {
            *attack = 0.001;
            *release = 0.02;
        }
        project.add_note(track, 0.5, 0.25, 60, 0.9).unwrap();
        project
    }

    #[test]
    fn note_on_is_sample_accurate() {
        let project = tiny_project();
        let sample_rate = 8_000;
        let buffer = render_project(&project, sample_rate, 0.05).unwrap();
        let expected_frame = 2_000; // 0.5 beats at 120 BPM and 8 kHz.
        let before: f32 = buffer.frames()[..expected_frame - 4]
            .iter()
            .map(|frame| frame[0].abs() + frame[1].abs())
            .sum();
        let after: f32 = buffer.frames()[expected_frame..expected_frame + 100]
            .iter()
            .map(|frame| frame[0].abs() + frame[1].abs())
            .sum();
        assert_eq!(before, 0.0);
        assert!(after > 0.001, "note did not start at the expected frame");
    }

    #[test]
    fn live_notes_render_while_paused() {
        let project = tiny_project();
        let track_id = project.tracks[0].id;
        let mut engine = RenderEngine::new(8_000);
        engine.prepare(&project, 128);
        engine.handle_live_event(
            &project,
            LiveEvent::NoteOn {
                track_id,
                pitch: 64,
                velocity: 0.9,
            },
        );
        let mut output = vec![[0.0; 2]; 256];
        engine.render_live_block(&project, 256, &mut output);
        assert!(engine.peak() > 0.0001);
        engine.handle_live_event(
            &project,
            LiveEvent::NoteOff {
                track_id,
                pitch: 64,
            },
        );
    }

    #[test]
    fn physical_gate_off_releases_only_the_matching_same_pitch_voice() {
        let project = tiny_project();
        let track_id = project.tracks[0].id;
        let mut engine = RenderEngine::new(8_000);
        engine.prepare(&project, 128);
        for gate_id in [41, 42] {
            engine.handle_live_event(
                &project,
                LiveEvent::GateNoteOn {
                    gate_id,
                    track_id,
                    pitch: 64,
                    velocity: 0.9,
                },
            );
        }
        engine.handle_live_event(&project, LiveEvent::GateNoteOff { gate_id: 41 });
        for _ in 0..4 {
            let mut block = vec![[0.0; 2]; 1_024];
            engine.render_live_block(&project, block.len(), &mut block);
        }
        assert_eq!(
            engine.active_voices(),
            1,
            "the wrong same-pitch gate was released"
        );
        engine.handle_live_event(&project, LiveEvent::GateNoteOff { gate_id: 42 });
        for _ in 0..4 {
            let mut block = vec![[0.0; 2]; 1_024];
            engine.render_live_block(&project, block.len(), &mut block);
        }
        assert_eq!(engine.active_voices(), 0);
    }

    #[test]
    fn timed_audition_sounds_and_releases_without_ui_note_off() {
        let project = tiny_project();
        let track_id = project.tracks[0].id;
        let mut engine = RenderEngine::new(8_000);
        engine.prepare(&project, 128);
        engine.handle_live_event(
            &project,
            LiveEvent::Audition {
                track_id,
                pitch: 64,
                velocity: 0.9,
                duration_seconds: 0.02,
            },
        );
        let mut output = vec![[0.0; 2]; 64];
        engine.render_live_block(&project, 64, &mut output);
        assert!(engine.peak() > 0.0001, "audition was silent");
        assert_eq!(engine.active_voices(), 1);

        // No NoteOff is sent: the engine must finish the gate and release itself.
        for _ in 0..4 {
            let mut block = vec![[0.0; 2]; 1_024];
            engine.render_live_block(&project, block.len(), &mut block);
        }
        assert_eq!(engine.active_voices(), 0, "audition voice got stuck");
    }

    #[test]
    fn unsaved_instrument_preview_uses_the_candidate_without_mutating_the_project() {
        let mut project = tiny_project();
        let track_id = project.tracks[0].id;
        if let InstrumentKind::Synth(params) =
            &mut project.track_mut(track_id).unwrap().instrument.kind
        {
            params.volume = 0.0; // The loaded track sound would be silent.
        }
        let original = project.clone();
        let mut candidate = InstrumentPreset::SoftFlute.instrument();
        if let InstrumentKind::Synth(params) = &mut candidate.kind {
            params.attack = 0.001;
            params.release = 0.02;
            params.volume = 0.8;
        }
        let mut engine = RenderEngine::new(8_000);
        engine.prepare(&project, 128);
        engine.handle_live_event(
            &project,
            LiveEvent::AuditionInstrument {
                track_id,
                instrument: candidate,
                pitch: 64,
                velocity: 0.9,
                duration_seconds: 0.08,
            },
        );
        let mut output = vec![[0.0; 2]; 256];
        engine.render_live_block(&project, 256, &mut output);
        assert!(engine.peak() > 0.0001, "candidate preview was silent");
        assert_eq!(project, original, "preview mutated the saved project");
    }

    #[test]
    fn track_meter_is_post_fader_and_stereo() {
        let mut project = tiny_project();
        let track_id = project.tracks[0].id;
        {
            let track = project.track_mut(track_id).unwrap();
            track.volume = 0.5;
            track.pan = 1.0;
            track.effects.reverb_mix = 0.0;
            track.effects.delay_mix = 0.0;
        }
        project.master_volume = 1.0;
        project.master_limiter = false;
        let mut engine = RenderEngine::new(8_000);
        engine.handle_live_event(
            &project,
            LiveEvent::NoteOn {
                track_id,
                pitch: 64,
                velocity: 0.9,
            },
        );
        let mut output = vec![[0.0; 2]; 256];
        engine.render_live_block(&project, 256, &mut output);

        let peaks = engine.track_peaks();
        assert_eq!(peaks.len(), 1);
        assert!(peaks[0][1] > 0.0001, "right channel did not meter");
        assert!(
            peaks[0][0] < peaks[0][1] * 0.001,
            "hard-right pan leaked into the left meter: {peaks:?}"
        );

        project.track_mut(track_id).unwrap().volume = 0.0;
        engine.reset_meter();
        engine.render_live_block(&project, 256, &mut output);
        assert_eq!(engine.track_peaks()[0], [0.0; 2]);
    }

    #[test]
    fn muted_track_has_no_meter_or_master_peak() {
        let mut project = tiny_project();
        let track_id = project.tracks[0].id;
        project.track_mut(track_id).unwrap().mute = true;
        let mut engine = RenderEngine::new(8_000);
        engine.handle_live_event(
            &project,
            LiveEvent::NoteOn {
                track_id,
                pitch: 64,
                velocity: 0.9,
            },
        );
        let mut output = vec![[0.0; 2]; 256];
        engine.render_live_block(&project, 256, &mut output);
        assert_eq!(engine.track_peaks()[0], [0.0; 2]);
        assert_eq!(engine.peak(), 0.0);
    }

    #[test]
    fn complete_demo_is_finite_and_bounded() {
        let project = Project::demo();
        let buffer = render_project(&project, 8_000, 0.1).unwrap();
        assert!(!buffer.is_empty());
        assert!(buffer.peak() > 0.001);
        assert!(buffer.peak() <= 1.0);
        assert!(
            buffer
                .frames()
                .iter()
                .all(|frame| frame[0].is_finite() && frame[1].is_finite())
        );
    }

    #[test]
    fn empty_project_renders_an_empty_buffer() {
        let buffer = render_project(&Project::new("Empty"), 48_000, 2.0).unwrap();
        assert!(buffer.is_empty());
    }
}
