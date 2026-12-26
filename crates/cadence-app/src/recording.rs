//! Preparation and quantization of physically recorded MIDI notes.
//!
//! Times are expressed in quarter-note beats. This module is deliberately
//! independent of the audio and UI code so takes can be prepared deterministically.

/// A note as captured from a physical MIDI input, before take preparation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawNote {
    pub session_id: u64,
    pub timeline_id: u64,
    pub track_id: cadence_core::TrackId,
    pub gate_id: u64,
    pub raw_start: f64,
    pub raw_end: f64,
    pub pitch: u8,
    pub velocity: f32,
}

/// Converts the matching raw notes into sorted, playable project notes.
///
/// When `quantize` is true and `snap` is finite and positive, both endpoints
/// are independently rounded to the nearest multiple of `snap`. A quantized
/// note is at least `snap.max(MIN_NOTE_DURATION)` long; an unquantized note is
/// at least `MIN_NOTE_DURATION` long. An invalid snap disables quantization.
///
/// A loop range is valid when both endpoints are finite, its start is
/// non-negative, and its end is greater than its start. Invalid ranges are
/// ignored. Notes are clamped to a valid loop, and notes outside it or too
/// short to fit at its end are omitted.
pub fn prepare_notes(
    notes: &[RawNote],
    session_id: u64,
    timeline_id: u64,
    track_id: cadence_core::TrackId,
    snap: f64,
    quantize: bool,
    loop_range: Option<(f64, f64)>,
) -> Vec<cadence_core::Note> {
    let should_quantize = quantize && snap.is_finite() && snap > 0.0;
    let min_duration = if should_quantize {
        snap.max(cadence_core::MIN_NOTE_DURATION)
    } else {
        cadence_core::MIN_NOTE_DURATION
    };
    let loop_range = loop_range.and_then(|(start, end)| {
        (start.is_finite() && end.is_finite() && start >= 0.0 && end > start)
            .then_some((start, end))
    });

    let mut prepared: Vec<(cadence_core::Note, u64)> = notes
        .iter()
        .filter(|note| {
            note.session_id == session_id
                && note.timeline_id == timeline_id
                && note.track_id == track_id
                && note.raw_start.is_finite()
                && note.raw_end.is_finite()
                && note.raw_end >= note.raw_start
        })
        .filter_map(|note| {
            let (mut start, mut end) = if should_quantize {
                (
                    round_to_snap(note.raw_start, snap),
                    round_to_snap(note.raw_end, snap),
                )
            } else {
                (note.raw_start, note.raw_end)
            };

            // Rounding monotonic endpoints preserves their order, but finite
            // inputs can still overflow for extreme snap values.
            if !start.is_finite() || !end.is_finite() || end < start {
                return None;
            }

            if let Some((loop_start, loop_end)) = loop_range {
                // Do not turn takes entirely before or after the loop into
                // new notes on a loop boundary.
                if end <= loop_start || start >= loop_end {
                    return None;
                }
                start = start.clamp(loop_start, loop_end);
                end = end.clamp(loop_start, loop_end);
            }

            let duration = (end - start).max(min_duration);
            if let Some((_, loop_end)) = loop_range {
                // Subtracting instead of forming start + duration also avoids
                // overflow for very large, but finite, timeline positions.
                if duration > loop_end - start {
                    return None;
                }
            }

            Some((
                cadence_core::Note::new(start, duration, note.pitch, note.velocity),
                note.gate_id,
            ))
        })
        .collect();

    prepared.sort_by(|(left_note, left_gate), (right_note, right_gate)| {
        left_note
            .start
            .total_cmp(&right_note.start)
            .then_with(|| left_note.pitch.cmp(&right_note.pitch))
            .then_with(|| left_gate.cmp(right_gate))
    });

    prepared.into_iter().map(|(note, _)| note).collect()
}

fn round_to_snap(time: f64, snap: f64) -> f64 {
    (time / snap).round() * snap
}

#[cfg(test)]
mod tests {
    use super::{RawNote, prepare_notes};
    use cadence_core::{MIN_NOTE_DURATION, Note};

    const SESSION_ID: u64 = 11;
    const TIMELINE_ID: u64 = 22;
    const TRACK_ID: cadence_core::TrackId = 33;

    fn raw(gate_id: u64, raw_start: f64, raw_end: f64, pitch: u8, velocity: f32) -> RawNote {
        RawNote {
            session_id: SESSION_ID,
            timeline_id: TIMELINE_ID,
            track_id: TRACK_ID,
            gate_id,
            raw_start,
            raw_end,
            pitch,
            velocity,
        }
    }

    fn prepare(
        notes: &[RawNote],
        snap: f64,
        quantize: bool,
        loop_range: Option<(f64, f64)>,
    ) -> Vec<Note> {
        prepare_notes(
            notes,
            SESSION_ID,
            TIMELINE_ID,
            TRACK_ID,
            snap,
            quantize,
            loop_range,
        )
    }

    fn assert_close(actual: f64, expected: f64) {
        let tolerance = 1.0e-10 * expected.abs().max(1.0);
        assert!(
            (actual - expected).abs() <= tolerance,
            "expected {expected}, got {actual}"
        );
    }

    fn assert_note(note: &Note, start: f64, duration: f64, pitch: u8, velocity: f32) {
        assert_close(note.start, start);
        assert_close(note.duration, duration);
        assert_eq!(note.pitch, pitch);
        assert_close(f64::from(note.velocity), f64::from(velocity));
    }

    #[test]
    fn quantizes_start_and_end_independently() {
        // Quantizing the 0.98-beat duration instead would produce a different
        // endpoint: start 0.5, duration 1.0, end 1.5.
        let notes = [raw(1, 0.26, 1.24, 60, 0.8)];
        let prepared = prepare(&notes, 0.5, true, None);

        assert_eq!(prepared.len(), 1);
        assert_note(&prepared[0], 0.5, 0.5, 60, 0.8);
        assert_close(prepared[0].end(), 1.0);
    }

    #[test]
    fn quantization_rounds_to_nearest_with_halfway_values_rounded_up() {
        let notes = [raw(1, 0.24, 0.25, 60, 0.8), raw(2, 0.75, 1.25, 62, 0.8)];
        let prepared = prepare(&notes, 0.5, true, None);

        assert_eq!(prepared.len(), 2);
        assert_note(&prepared[0], 0.0, 0.5, 60, 0.8);
        assert_note(&prepared[1], 1.0, 0.5, 62, 0.8);
    }

    #[test]
    fn quantize_off_preserves_raw_endpoints() {
        let notes = [raw(1, 0.13, 1.27, 64, 0.7)];
        let prepared = prepare(&notes, 0.5, false, None);

        assert_eq!(prepared.len(), 1);
        assert_note(&prepared[0], 0.13, 1.14, 64, 0.7);
    }

    #[test]
    fn quantized_short_note_uses_snap_as_minimum_duration() {
        let notes = [raw(1, 0.10, 0.11, 60, 0.8)];
        let prepared = prepare(&notes, 0.25, true, None);

        assert_eq!(prepared.len(), 1);
        assert_note(&prepared[0], 0.0, 0.25, 60, 0.8);
    }

    #[test]
    fn quantized_short_note_uses_core_minimum_when_snap_is_smaller() {
        let notes = [raw(1, 0.1000, 0.1001, 60, 0.8)];
        let prepared = prepare(&notes, 0.001, true, None);

        assert_eq!(prepared.len(), 1);
        assert_note(&prepared[0], 0.1, MIN_NOTE_DURATION, 60, 0.8);
    }

    #[test]
    fn unquantized_short_note_uses_core_minimum_duration() {
        let notes = [raw(1, 0.2, 0.21, 60, 0.8)];
        let prepared = prepare(&notes, 0.5, false, None);

        assert_eq!(prepared.len(), 1);
        assert_note(&prepared[0], 0.2, MIN_NOTE_DURATION, 60, 0.8);
    }

    #[test]
    fn zero_length_interval_is_extended_to_minimum_duration() {
        let notes = [raw(1, 0.4, 0.4, 60, 0.8)];
        let prepared = prepare(&notes, 0.5, false, None);

        assert_eq!(prepared.len(), 1);
        assert_note(&prepared[0], 0.4, MIN_NOTE_DURATION, 60, 0.8);
    }

    #[test]
    fn reversed_and_non_finite_intervals_are_filtered() {
        let notes = [
            raw(1, 1.0, 0.5, 60, 0.8),
            raw(2, f64::NAN, 1.0, 60, 0.8),
            raw(3, 0.0, f64::NAN, 60, 0.8),
            raw(4, f64::INFINITY, f64::INFINITY, 60, 0.8),
            raw(5, f64::NEG_INFINITY, 1.0, 60, 0.8),
            raw(6, 0.0, f64::INFINITY, 60, 0.8),
            raw(7, 0.25, 0.75, 60, 0.8),
        ];
        let prepared = prepare(&notes, 0.5, false, None);

        assert_eq!(prepared.len(), 1);
        assert_note(&prepared[0], 0.25, 0.5, 60, 0.8);
    }

    #[test]
    fn stale_session_timeline_and_track_notes_are_filtered() {
        let mut matching = raw(1, 0.0, 1.0, 60, 0.42);
        let mut wrong_session = matching;
        wrong_session.session_id += 1;
        let mut wrong_timeline = matching;
        wrong_timeline.timeline_id += 1;
        let mut wrong_track = matching;
        wrong_track.track_id += 1;
        matching.gate_id = 9;

        let notes = [wrong_session, wrong_timeline, wrong_track, matching];
        let prepared = prepare(&notes, 0.5, false, None);

        assert_eq!(prepared.len(), 1);
        assert_note(&prepared[0], 0.0, 1.0, 60, 0.42);
    }

    #[test]
    fn notes_are_clamped_to_loop_boundaries() {
        let notes = [raw(1, 0.5, 2.0, 60, 0.8), raw(2, 2.5, 4.0, 62, 0.8)];
        let prepared = prepare(&notes, 0.5, false, Some((1.0, 3.0)));

        assert_eq!(prepared.len(), 2);
        assert_note(&prepared[0], 1.0, 1.0, 60, 0.8);
        assert_note(&prepared[1], 2.5, 0.5, 62, 0.8);
    }

    #[test]
    fn notes_outside_loop_or_unable_to_fit_at_its_end_are_omitted() {
        let notes = [
            raw(1, -2.0, -1.0, 60, 0.8),
            raw(2, 2.0, 3.0, 60, 0.8),
            raw(3, 0.999, 1.0, 60, 0.8),
            raw(4, 0.2, 0.4, 60, 0.8),
        ];
        let prepared = prepare(&notes, 0.5, false, Some((0.0, 1.0)));

        assert_eq!(prepared.len(), 1);
        assert_note(&prepared[0], 0.2, 0.2, 60, 0.8);
    }

    #[test]
    fn loop_shorter_than_minimum_duration_omits_notes() {
        let notes = [raw(1, 0.001, 0.002, 60, 0.8)];
        let prepared = prepare(&notes, 0.5, false, Some((0.0, MIN_NOTE_DURATION / 2.0)));

        assert!(prepared.is_empty());
    }

    #[test]
    fn quantized_minimum_duration_is_also_enforced_inside_loop() {
        let notes = [raw(1, 0.01, 0.02, 60, 0.8)];
        let prepared = prepare(&notes, 0.25, true, Some((0.0, 0.2)));

        assert!(prepared.is_empty());
    }

    #[test]
    fn invalid_loop_ranges_are_ignored() {
        let notes = [raw(1, 0.2, 0.4, 60, 0.8)];
        let invalid_ranges = [
            (2.0, 1.0),
            (1.0, 1.0),
            (f64::NAN, 1.0),
            (0.0, f64::INFINITY),
            (-2.0, -1.0),
        ];

        for range in invalid_ranges {
            let prepared = prepare(&notes, 0.5, false, Some(range));
            assert_eq!(prepared.len(), 1, "range {range:?} should be ignored");
            assert_note(&prepared[0], 0.2, 0.2, 60, 0.8);
        }
    }

    #[test]
    fn velocity_uses_note_new_clamping_and_non_finite_fallback() {
        let notes = [
            raw(1, 0.0, 1.0, 60, -1.0),
            raw(2, 0.0, 1.0, 60, 0.0),
            raw(3, 0.0, 1.0, 60, 0.5),
            raw(4, 0.0, 1.0, 60, 2.0),
            raw(5, 0.0, 1.0, 60, f32::NAN),
            raw(6, 0.0, 1.0, 60, f32::INFINITY),
        ];
        let prepared = prepare(&notes, 0.5, false, None);
        let velocities: Vec<f32> = prepared.iter().map(|note| note.velocity).collect();

        assert_eq!(velocities, vec![0.01, 0.01, 0.5, 1.0, 0.8, 0.8]);
    }

    #[test]
    fn pitch_is_clamped_by_note_new() {
        let notes = [raw(1, 0.0, 1.0, 200, 0.8), raw(2, 0.0, 1.0, 60, 0.8)];
        let prepared = prepare(&notes, 0.5, false, None);

        assert_eq!(prepared.len(), 2);
        assert_eq!(prepared[0].pitch, 60);
        assert_eq!(prepared[1].pitch, 127);
    }

    #[test]
    fn results_are_sorted_by_start_then_pitch_then_gate_id() {
        let notes = [
            raw(30, 1.0, 2.0, 60, 0.30),
            raw(20, 0.0, 1.0, 64, 0.40),
            raw(10, 0.0, 1.0, 60, 0.50),
            raw(7, 0.0, 1.0, 60, 0.70),
            raw(5, 0.0, 1.0, 60, 0.60),
        ];
        let prepared = prepare(&notes, 0.5, false, None);
        let velocities: Vec<f32> = prepared.iter().map(|note| note.velocity).collect();
        let pitches: Vec<u8> = prepared.iter().map(|note| note.pitch).collect();

        assert_eq!(velocities, vec![0.60, 0.70, 0.50, 0.40, 0.30]);
        assert_eq!(pitches, vec![60, 60, 60, 64, 60]);
        assert_close(prepared[4].start, 1.0);
    }

    #[test]
    fn invalid_snap_disables_quantization_without_producing_non_finite_notes() {
        let notes = [raw(1, 0.13, 0.27, 60, 0.8)];

        for snap in [0.0, -0.5, f64::NAN, f64::INFINITY] {
            let prepared = prepare(&notes, snap, true, None);
            assert_eq!(prepared.len(), 1, "snap {snap:?}");
            assert_note(&prepared[0], 0.13, 0.14, 60, 0.8);
            assert!(prepared[0].start.is_finite());
            assert!(prepared[0].duration.is_finite());
        }
    }
}
