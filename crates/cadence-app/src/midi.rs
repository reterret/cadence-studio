//! Fixed-size physical-MIDI messages shared by the device callback, audio
//! callback, and UI. No Project, String, lock, or allocation crosses these
//! real-time queue boundaries.

use crate::recording::RawNote;
use cadence_core::TrackId;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MidiPortInfo {
    pub id: String,
    pub name: String,
}

pub const MIDI_CHANNELS: usize = 16;
pub const MIDI_PITCHES: usize = 128;
pub const MIDI_GATE_SLOTS: usize = MIDI_CHANNELS * MIDI_PITCHES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MidiPacketKind {
    NoteOn,
    NoteOff,
    Sustain,
    AllNotesOff,
    AllSoundOff,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MidiPacket {
    pub generation: u64,
    pub sequence: u64,
    /// Zero-based MIDI channel (0..=15).
    pub channel: u8,
    pub kind: MidiPacketKind,
    /// Pitch for notes, controller number for control change.
    pub data1: u8,
    /// Velocity or controller value (0..=127).
    pub data2: u8,
}

impl MidiPacket {
    pub fn pitch(self) -> u8 {
        self.data1.min(127)
    }

    pub fn velocity(self) -> f32 {
        f32::from(self.data2.min(127)) / 127.0
    }

    pub fn controller_value(self) -> u8 {
        self.data2
    }
}

/// Parse one complete MIDI 1.0 channel message. Running status is deliberately
/// unsupported: midir supplies complete messages on the targeted desktop
/// backends, and accepting a bare data byte here could create phantom notes.
pub fn parse_midi_packet(generation: u64, sequence: u64, bytes: &[u8]) -> Option<MidiPacket> {
    if bytes.len() < 2 {
        return None;
    }
    let status = bytes[0];
    if status < 0x80 {
        return None;
    }
    let channel = status & 0x0f;
    let (kind, data1, data2) = match status & 0xf0 {
        0x80 if bytes.len() >= 3 => (MidiPacketKind::NoteOff, bytes[1], bytes[2]),
        0x90 if bytes.len() >= 3 && bytes[2] > 0 => (MidiPacketKind::NoteOn, bytes[1], bytes[2]),
        0x90 if bytes.len() >= 3 => (MidiPacketKind::NoteOff, bytes[1], 0),
        0xb0 if bytes.len() >= 3 => match bytes[1] {
            64 => (MidiPacketKind::Sustain, bytes[1], bytes[2]),
            120 => (MidiPacketKind::AllSoundOff, bytes[1], bytes[2]),
            123 => (MidiPacketKind::AllNotesOff, bytes[1], bytes[2]),
            _ => return None,
        },
        _ => return None,
    };
    Some(MidiPacket {
        generation,
        sequence,
        channel,
        kind,
        data1: data1.min(127),
        data2: data2.min(127),
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputRoute {
    pub track_id: Option<TrackId>,
    /// Zero-based channel filter; None is Omni.
    pub channel: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResetReason {
    User,
    Disconnect,
    Overflow,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AudioInput {
    Midi(MidiPacket),
    SetRoute {
        route: InputRoute,
        generation: u64,
    },
    StartTake {
        session_id: u64,
        timeline_id: u64,
        track_id: TrackId,
        channel: Option<u8>,
        generation: u64,
    },
    StopTake {
        session_id: u64,
        generation: u64,
    },
    Reset {
        generation: u64,
        reason: ResetReason,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TakeStopReason {
    User,
    Loop,
    Disconnect,
    Overflow,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RecordEvent {
    Note(RawNote),
    TakeStopped {
        session_id: u64,
        reason: TakeStopReason,
    },
}

pub fn gate_index(channel: u8, pitch: u8) -> usize {
    usize::from(channel.min(15)) * MIDI_PITCHES + usize::from(pitch.min(127))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_on_zero_velocity_is_note_off() {
        let packet = parse_midi_packet(4, 9, &[0x92, 64, 0]).unwrap();
        assert_eq!(packet.kind, MidiPacketKind::NoteOff);
        assert_eq!(packet.channel, 2);
        assert_eq!(packet.pitch(), 64);
        assert_eq!(packet.generation, 4);
        assert_eq!(packet.sequence, 9);
    }

    #[test]
    fn parses_notes_sustain_and_panic_messages() {
        let on = parse_midi_packet(1, 1, &[0x90, 60, 127]).unwrap();
        assert_eq!(on.kind, MidiPacketKind::NoteOn);
        assert_eq!(on.velocity(), 1.0);
        let sustain = parse_midi_packet(1, 2, &[0xb0, 64, 127]).unwrap();
        assert_eq!(sustain.kind, MidiPacketKind::Sustain);
        assert_eq!(sustain.data1, 64);
        assert_eq!(
            parse_midi_packet(1, 3, &[0xb0, 123, 0]).unwrap().kind,
            MidiPacketKind::AllNotesOff
        );
        assert_eq!(
            parse_midi_packet(1, 4, &[0xb0, 120, 0]).unwrap().kind,
            MidiPacketKind::AllSoundOff
        );
    }

    #[test]
    fn malformed_realtime_and_running_status_bytes_are_ignored() {
        for bytes in [
            &[][..],
            &[0x90][..],
            &[0x90, 60][..],
            &[60, 100][..],
            &[0xf8][..],
            &[0xb0, 20, 100][..],
        ] {
            assert_eq!(parse_midi_packet(1, 1, bytes), None, "{bytes:?}");
        }
    }

    #[test]
    fn gate_indices_cover_every_channel_and_pitch() {
        assert_eq!(gate_index(0, 0), 0);
        assert_eq!(gate_index(1, 0), 128);
        assert_eq!(gate_index(15, 127), MIDI_GATE_SLOTS - 1);
    }
}
