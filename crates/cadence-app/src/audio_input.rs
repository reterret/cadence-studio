//! Audio-side physical MIDI gates and raw take events.
//!
//! Queues and gate storage are allocated before the CPAL stream starts. The
//! callback only pops fixed-size commands, updates fixed gate slots, starts or
//! releases voices, and pushes fixed-size raw record events.

use crate::midi::{
    AudioInput, InputRoute, MIDI_CHANNELS, MIDI_GATE_SLOTS, MidiPacket, MidiPacketKind,
    RecordEvent, ResetReason, TakeStopReason, gate_index,
};
use crate::recording::RawNote;
use crate::transport::Transport;
use cadence_core::{Project, TrackId};
use cadence_dsp::{LiveEvent, RenderEngine};
use crossbeam_queue::ArrayQueue;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const INPUT_CAPACITY: usize = 1_024;
const RECORD_CAPACITY: usize = 4_096;

#[derive(Clone, Copy, Debug, Default)]
struct ActiveGate {
    used: bool,
    gate_id: u64,
    channel: u8,
    pitch: u8,
    track_id: TrackId,
    session_id: Option<u64>,
    timeline_id: u64,
    raw_start: f64,
    velocity: f32,
    key_down: bool,
}

#[derive(Clone, Copy, Debug)]
struct ActiveTake {
    session_id: u64,
    timeline_id: u64,
    track_id: TrackId,
}

struct InputState {
    gates: Vec<ActiveGate>,
    route: InputRoute,
    generation: u64,
    next_gate_id: u64,
    last_sequence: u64,
    sustain: [bool; MIDI_CHANNELS],
    take: Option<ActiveTake>,
}

impl Default for InputState {
    fn default() -> Self {
        Self {
            gates: vec![ActiveGate::default(); MIDI_GATE_SLOTS],
            route: InputRoute::default(),
            generation: 0,
            next_gate_id: 1,
            last_sequence: 0,
            sustain: [false; MIDI_CHANNELS],
            take: None,
        }
    }
}

pub struct RealtimeIo {
    input_queue: Arc<ArrayQueue<AudioInput>>,
    record_queue: Arc<ArrayQueue<RecordEvent>>,
    record_overflow: Arc<AtomicBool>,
    state: InputState,
}

impl Default for RealtimeIo {
    fn default() -> Self {
        Self::new(
            Arc::new(ArrayQueue::new(INPUT_CAPACITY)),
            Arc::new(ArrayQueue::new(RECORD_CAPACITY)),
            Arc::new(AtomicBool::new(false)),
        )
    }
}

impl RealtimeIo {
    pub fn new(
        input_queue: Arc<ArrayQueue<AudioInput>>,
        record_queue: Arc<ArrayQueue<RecordEvent>>,
        record_overflow: Arc<AtomicBool>,
    ) -> Self {
        Self {
            input_queue,
            record_queue,
            record_overflow,
            state: InputState::default(),
        }
    }

    pub fn process_pending(
        &mut self,
        engine: &mut RenderEngine,
        project: &Project,
        transport: &Transport,
        beat: f64,
    ) {
        while let Some(command) = self.input_queue.pop() {
            self.process_one(command, engine, project, transport, beat);
        }
    }

    /// End the current take at an audio-side boundary and release every
    /// physical gate. The stopped event follows all completed Note events in
    /// the single-producer record queue.
    pub fn finish_take(
        &mut self,
        engine: &mut RenderEngine,
        project: &Project,
        reason: TakeStopReason,
        end_beat: f64,
    ) {
        let take = self.state.take;
        self.release_all_gates(engine, project, end_beat);
        self.state.sustain.fill(false);
        self.state.take = None;
        if let Some(take) = take {
            self.emit_record(RecordEvent::TakeStopped {
                session_id: take.session_id,
                reason,
            });
        }
    }

    fn emit_record(&self, event: RecordEvent) {
        if self.record_queue.push(event).is_err() {
            self.record_overflow.store(true, Ordering::Release);
        }
    }

    fn process_one(
        &mut self,
        command: AudioInput,
        engine: &mut RenderEngine,
        project: &Project,
        transport: &Transport,
        beat: f64,
    ) {
        match command {
            AudioInput::Midi(packet) => {
                self.process_packet(packet, engine, project, transport, beat)
            }
            AudioInput::SetRoute { route, generation } => {
                if generation != self.state.generation {
                    self.reset_input(engine, project, generation, ResetReason::Disconnect, beat);
                } else if self.state.route != route {
                    // A NoteOff or sustain release belongs to the route on
                    // which its NoteOn arrived. Close every old gate before
                    // changing either the track or channel filter so a late
                    // pedal-up on the old channel can never leave a voice on.
                    self.finish_take(engine, project, TakeStopReason::User, beat);
                }
                self.state.route = route;
            }
            AudioInput::StartTake {
                session_id,
                timeline_id,
                track_id,
                channel,
                generation,
            } => {
                if generation != self.state.generation {
                    self.reset_input(engine, project, generation, ResetReason::Disconnect, beat);
                }
                if timeline_id != transport.epoch() {
                    // The UI captured this ID before a seek or loop wrap won
                    // the race. Acknowledge the session so the UI can clear
                    // it, but never record into the new timeline pass.
                    self.emit_record(RecordEvent::TakeStopped {
                        session_id,
                        reason: TakeStopReason::User,
                    });
                    return;
                }
                let route = InputRoute {
                    track_id: Some(track_id),
                    channel,
                };
                if self.state.take.is_some() || self.state.route != route {
                    self.finish_take(engine, project, TakeStopReason::User, beat);
                }
                self.state.route = route;
                self.state.take = Some(ActiveTake {
                    session_id,
                    timeline_id,
                    track_id,
                });
            }
            AudioInput::StopTake {
                session_id,
                generation,
            } => {
                if generation == self.state.generation
                    && self
                        .state
                        .take
                        .is_some_and(|take| take.session_id == session_id)
                {
                    self.finish_take(engine, project, TakeStopReason::User, beat);
                }
            }
            AudioInput::Reset { generation, reason } => {
                self.reset_input(engine, project, generation, reason, beat);
            }
        }
    }

    fn reset_input(
        &mut self,
        engine: &mut RenderEngine,
        project: &Project,
        generation: u64,
        reason: ResetReason,
        beat: f64,
    ) {
        let stop_reason = match reason {
            ResetReason::User => TakeStopReason::User,
            ResetReason::Disconnect => TakeStopReason::Disconnect,
            ResetReason::Overflow => TakeStopReason::Overflow,
        };
        self.finish_take(engine, project, stop_reason, beat);
        self.state.generation = generation;
        self.state.last_sequence = 0;
        self.state.sustain.fill(false);
    }

    fn process_packet(
        &mut self,
        packet: MidiPacket,
        engine: &mut RenderEngine,
        project: &Project,
        transport: &Transport,
        beat: f64,
    ) {
        if packet.generation != self.state.generation {
            return;
        }
        if self.state.last_sequence != 0
            && packet.sequence > self.state.last_sequence.saturating_add(1)
        {
            self.reset_input(
                engine,
                project,
                packet.generation,
                ResetReason::Overflow,
                beat,
            );
        }
        self.state.last_sequence = packet.sequence;

        match packet.kind {
            MidiPacketKind::NoteOn => {
                if self
                    .state
                    .route
                    .channel
                    .is_some_and(|channel| channel != packet.channel)
                {
                    return;
                }
                let Some(track_id) = self.state.route.track_id else {
                    return;
                };
                let index = gate_index(packet.channel, packet.pitch());
                if self.state.gates[index].used {
                    self.release_gate(index, engine, project, beat);
                }
                let gate_id = self.state.next_gate_id;
                self.state.next_gate_id = self.state.next_gate_id.wrapping_add(1).max(1);
                engine.handle_live_event(
                    project,
                    LiveEvent::GateNoteOn {
                        gate_id,
                        track_id,
                        pitch: packet.pitch(),
                        velocity: packet.velocity(),
                    },
                );
                let session = self.state.take.and_then(|take| {
                    (transport.is_playing() && take.track_id == track_id).then_some(take)
                });
                self.state.gates[index] = ActiveGate {
                    used: true,
                    gate_id,
                    channel: packet.channel,
                    pitch: packet.pitch(),
                    track_id,
                    session_id: session.map(|take| take.session_id),
                    timeline_id: session.map_or(0, |take| take.timeline_id),
                    raw_start: beat,
                    velocity: packet.velocity(),
                    key_down: true,
                };
            }
            MidiPacketKind::NoteOff => {
                let index = gate_index(packet.channel, packet.pitch());
                if !self.state.gates[index].used {
                    return;
                }
                if self.state.sustain[usize::from(packet.channel.min(15))] {
                    self.state.gates[index].key_down = false;
                    return;
                }
                self.release_gate(index, engine, project, beat);
            }
            MidiPacketKind::Sustain => {
                if self
                    .state
                    .route
                    .channel
                    .is_some_and(|channel| channel != packet.channel)
                {
                    return;
                }
                let channel = usize::from(packet.channel.min(15));
                let enabled = packet.controller_value() >= 64;
                self.state.sustain[channel] = enabled;
                if !enabled {
                    for index in 0..self.state.gates.len() {
                        let gate = self.state.gates[index];
                        if gate.used && gate.channel == packet.channel && !gate.key_down {
                            self.release_gate(index, engine, project, beat);
                        }
                    }
                }
            }
            MidiPacketKind::AllNotesOff | MidiPacketKind::AllSoundOff => {
                for index in 0..self.state.gates.len() {
                    if self.state.gates[index].used
                        && self.state.gates[index].channel == packet.channel
                    {
                        self.release_gate(index, engine, project, beat);
                    }
                }
            }
        }
    }

    fn release_all_gates(&mut self, engine: &mut RenderEngine, project: &Project, beat: f64) {
        for index in 0..self.state.gates.len() {
            if self.state.gates[index].used {
                self.release_gate(index, engine, project, beat);
            }
        }
    }

    fn release_gate(
        &mut self,
        index: usize,
        engine: &mut RenderEngine,
        project: &Project,
        end_beat: f64,
    ) {
        let gate = self.state.gates[index];
        if !gate.used {
            return;
        }
        self.state.gates[index].used = false;
        engine.handle_live_event(
            project,
            LiveEvent::GateNoteOff {
                gate_id: gate.gate_id,
            },
        );
        if let (Some(session_id), Some(take)) = (gate.session_id, self.state.take)
            && take.session_id == session_id
            && gate.raw_start.is_finite()
            && end_beat.is_finite()
            && end_beat >= gate.raw_start
        {
            self.emit_record(RecordEvent::Note(RawNote {
                session_id,
                timeline_id: gate.timeline_id,
                track_id: gate.track_id,
                gate_id: gate.gate_id,
                raw_start: gate.raw_start,
                raw_end: end_beat,
                pitch: gate.pitch,
                velocity: gate.velocity,
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadence_core::InstrumentPreset;

    fn project() -> Project {
        let mut project = Project::new("MIDI input test");
        project.add_track(InstrumentPreset::SupersawLead.instrument());
        project
    }

    fn start_take(
        io: &mut RealtimeIo,
        engine: &mut RenderEngine,
        project: &Project,
        transport: &Transport,
        beat: f64,
    ) {
        let track_id = project.tracks[0].id;
        io.input_queue
            .push(AudioInput::StartTake {
                session_id: 7,
                timeline_id: transport.epoch(),
                track_id,
                channel: None,
                generation: 1,
            })
            .unwrap();
        io.process_pending(engine, project, transport, beat);
    }

    fn packet(sequence: u64, kind: MidiPacketKind, pitch: u8, value: u8) -> AudioInput {
        AudioInput::Midi(MidiPacket {
            generation: 1,
            sequence,
            channel: 0,
            kind,
            data1: pitch,
            data2: value,
        })
    }

    #[test]
    fn paused_input_auditions_without_recording_or_advancing_transport() {
        let project = project();
        let transport = Transport::new();
        transport.seek(2.5);
        let mut engine = RenderEngine::new(8_000);
        let mut io = RealtimeIo::default();
        start_take(&mut io, &mut engine, &project, &transport, 2.5);
        io.input_queue
            .push(packet(1, MidiPacketKind::NoteOn, 60, 100))
            .unwrap();
        io.process_pending(&mut engine, &project, &transport, 2.5);
        let mut output = vec![[0.0; 2]; 128];
        engine.render_live_block(&project, 128, &mut output);
        assert!(engine.peak() > 0.0);
        assert_eq!(transport.position(), 2.5);
        io.input_queue
            .push(packet(2, MidiPacketKind::NoteOff, 60, 0))
            .unwrap();
        io.process_pending(&mut engine, &project, &transport, 2.5);
        assert!(io.record_queue.pop().is_none());
    }

    #[test]
    fn playing_input_emits_raw_start_and_end_then_stopped() {
        let project = project();
        let transport = Transport::new();
        transport.set_playing(true);
        let mut engine = RenderEngine::new(8_000);
        let mut io = RealtimeIo::default();
        start_take(&mut io, &mut engine, &project, &transport, 4.0);
        io.input_queue
            .push(packet(1, MidiPacketKind::NoteOn, 64, 96))
            .unwrap();
        io.process_pending(&mut engine, &project, &transport, 4.0);
        io.input_queue
            .push(packet(2, MidiPacketKind::NoteOff, 64, 0))
            .unwrap();
        io.process_pending(&mut engine, &project, &transport, 4.5);
        let Some(RecordEvent::Note(note)) = io.record_queue.pop() else {
            panic!("missing raw note");
        };
        assert_eq!(note.raw_start, 4.0);
        assert_eq!(note.raw_end, 4.5);
        assert_eq!(note.pitch, 64);
        assert_eq!(note.session_id, 7);
        assert_eq!(note.timeline_id, transport.epoch());
        io.input_queue
            .push(AudioInput::StopTake {
                session_id: 7,
                generation: 1,
            })
            .unwrap();
        io.process_pending(&mut engine, &project, &transport, 4.5);
        assert_eq!(
            io.record_queue.pop(),
            Some(RecordEvent::TakeStopped {
                session_id: 7,
                reason: TakeStopReason::User,
            })
        );
    }

    #[test]
    fn sustain_defers_note_off_until_pedal_release() {
        let project = project();
        let transport = Transport::new();
        transport.set_playing(true);
        let mut engine = RenderEngine::new(8_000);
        let mut io = RealtimeIo::default();
        start_take(&mut io, &mut engine, &project, &transport, 1.0);
        for (sequence, kind, value, beat) in [
            (1, MidiPacketKind::NoteOn, 100, 1.0),
            (2, MidiPacketKind::Sustain, 127, 1.1),
            (3, MidiPacketKind::NoteOff, 0, 1.2),
        ] {
            io.input_queue
                .push(packet(sequence, kind, 60, value))
                .unwrap();
            io.process_pending(&mut engine, &project, &transport, beat);
        }
        assert!(io.record_queue.pop().is_none());
        io.input_queue
            .push(packet(4, MidiPacketKind::Sustain, 64, 0))
            .unwrap();
        io.process_pending(&mut engine, &project, &transport, 1.5);
        let Some(RecordEvent::Note(note)) = io.record_queue.pop() else {
            panic!("sustain release did not finish the note");
        };
        assert_eq!(note.raw_end, 1.5);
    }

    #[test]
    fn start_take_from_before_a_loop_wrap_is_rejected_and_acknowledged() {
        let project = project();
        let transport = Transport::new();
        transport.set_playing(true);
        transport.seek(3.5);
        let stale_timeline = transport.epoch();
        assert!(transport.wrap_position(3.5, 0.0, stale_timeline));
        let mut engine = RenderEngine::new(8_000);
        let mut io = RealtimeIo::default();
        io.input_queue
            .push(AudioInput::StartTake {
                session_id: 7,
                timeline_id: stale_timeline,
                track_id: project.tracks[0].id,
                channel: None,
                generation: 1,
            })
            .unwrap();
        io.process_pending(&mut engine, &project, &transport, 0.0);
        assert!(io.state.take.is_none());
        assert_eq!(
            io.record_queue.pop(),
            Some(RecordEvent::TakeStopped {
                session_id: 7,
                reason: TakeStopReason::User,
            })
        );

        // Notes in the new pass may audition, but they cannot join the stale
        // session or produce record events.
        io.input_queue
            .push(packet(1, MidiPacketKind::NoteOn, 60, 100))
            .unwrap();
        io.process_pending(&mut engine, &project, &transport, 0.25);
        io.input_queue
            .push(packet(2, MidiPacketKind::NoteOff, 60, 0))
            .unwrap();
        io.process_pending(&mut engine, &project, &transport, 0.5);
        assert!(io.record_queue.pop().is_none());
    }

    #[test]
    fn channel_reroute_releases_sustained_gates_and_ends_the_take() {
        let project = project();
        let transport = Transport::new();
        transport.set_playing(true);
        let mut engine = RenderEngine::new(8_000);
        let mut io = RealtimeIo::default();
        start_take(&mut io, &mut engine, &project, &transport, 1.0);
        for (sequence, kind, value, beat) in [
            (1, MidiPacketKind::NoteOn, 100, 1.0),
            (2, MidiPacketKind::Sustain, 127, 1.1),
            (3, MidiPacketKind::NoteOff, 0, 1.2),
        ] {
            io.input_queue
                .push(packet(sequence, kind, 60, value))
                .unwrap();
            io.process_pending(&mut engine, &project, &transport, beat);
        }
        let index = gate_index(0, 60);
        assert!(io.state.gates[index].used);
        assert!(!io.state.gates[index].key_down);
        assert!(io.state.sustain[0]);

        io.input_queue
            .push(AudioInput::SetRoute {
                route: InputRoute {
                    track_id: Some(project.tracks[0].id),
                    channel: Some(1),
                },
                generation: 1,
            })
            .unwrap();
        io.process_pending(&mut engine, &project, &transport, 1.5);
        assert!(!io.state.gates[index].used);
        assert!(!io.state.sustain[0]);
        let Some(RecordEvent::Note(note)) = io.record_queue.pop() else {
            panic!("reroute did not close the sustained note");
        };
        assert_eq!(note.raw_end, 1.5);
        assert_eq!(
            io.record_queue.pop(),
            Some(RecordEvent::TakeStopped {
                session_id: 7,
                reason: TakeStopReason::User,
            })
        );

        // The old channel's pedal-up is now filtered, but there is no old
        // gate left for it to strand.
        io.input_queue
            .push(packet(4, MidiPacketKind::Sustain, 64, 0))
            .unwrap();
        io.process_pending(&mut engine, &project, &transport, 1.75);
        assert!(io.state.gates.iter().all(|gate| !gate.used));
        assert!(io.record_queue.pop().is_none());
    }

    #[test]
    fn loop_boundary_closes_at_loop_end_and_stops_the_take() {
        let project = project();
        let transport = Transport::new();
        transport.set_playing(true);
        let mut engine = RenderEngine::new(8_000);
        let mut io = RealtimeIo::default();
        start_take(&mut io, &mut engine, &project, &transport, 3.5);
        io.input_queue
            .push(packet(1, MidiPacketKind::NoteOn, 60, 100))
            .unwrap();
        io.process_pending(&mut engine, &project, &transport, 3.5);
        io.finish_take(&mut engine, &project, TakeStopReason::Loop, 4.0);
        let Some(RecordEvent::Note(note)) = io.record_queue.pop() else {
            panic!("missing loop-boundary note");
        };
        assert_eq!(note.raw_start, 3.5);
        assert_eq!(note.raw_end, 4.0);
        assert_eq!(
            io.record_queue.pop(),
            Some(RecordEvent::TakeStopped {
                session_id: 7,
                reason: TakeStopReason::Loop,
            })
        );
    }

    #[test]
    fn stale_generations_and_sequence_gaps_are_not_silent() {
        let project = project();
        let transport = Transport::new();
        transport.set_playing(true);
        let mut engine = RenderEngine::new(8_000);
        let mut io = RealtimeIo::default();
        start_take(&mut io, &mut engine, &project, &transport, 0.0);
        io.input_queue
            .push(packet(1, MidiPacketKind::NoteOn, 60, 100))
            .unwrap();
        io.process_pending(&mut engine, &project, &transport, 0.0);
        io.input_queue
            .push(packet(4, MidiPacketKind::NoteOff, 60, 0))
            .unwrap();
        io.process_pending(&mut engine, &project, &transport, 0.25);
        let Some(RecordEvent::Note(note)) = io.record_queue.pop() else {
            panic!("the gate active before the gap should be completed");
        };
        assert_eq!(note.raw_end, 0.25);
        assert_eq!(
            io.record_queue.pop(),
            Some(RecordEvent::TakeStopped {
                session_id: 7,
                reason: TakeStopReason::Overflow,
            })
        );

        let mut stale = packet(5, MidiPacketKind::NoteOn, 62, 100);
        let AudioInput::Midi(packet) = &mut stale else {
            unreachable!()
        };
        packet.generation = 99;
        io.input_queue.push(stale).unwrap();
        io.process_pending(&mut engine, &project, &transport, 0.5);
        assert!(!io.state.gates[gate_index(0, 62)].used);
    }
}
