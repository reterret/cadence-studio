//! Lock-free publication of real audio meter readings to the UI thread.
//!
//! The audio callback owns the renderer and publishes one consistent snapshot
//! per device buffer. The UI reads atomics only; it never locks the audio
//! thread or asks the renderer for mutable access.

use cadence_core::{Project, TrackId};
use cadence_dsp::Stereo;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeterSample {
    pub track_id: TrackId,
    /// Post-effects, post-fader, post-pan left/right contribution.
    pub levels: Stereo,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeterSnapshot {
    pub master: f32,
    pub tracks: Vec<MeterSample>,
}

impl MeterSnapshot {
    pub fn levels_for(&self, track_id: TrackId) -> Option<Stereo> {
        self.tracks
            .iter()
            .find(|sample| sample.track_id == track_id)
            .map(|sample| sample.levels)
    }
}

struct MeterSlot {
    track_id: AtomicU64,
    left: AtomicU32,
    right: AtomicU32,
}

impl MeterSlot {
    fn new() -> Self {
        Self {
            track_id: AtomicU64::new(0),
            left: AtomicU32::new(0.0_f32.to_bits()),
            right: AtomicU32::new(0.0_f32.to_bits()),
        }
    }

    fn clear(&self) {
        self.track_id.store(0, Ordering::Relaxed);
        self.left.store(0.0_f32.to_bits(), Ordering::Relaxed);
        self.right.store(0.0_f32.to_bits(), Ordering::Relaxed);
    }
}

/// A single-writer/multi-reader meter bank. `sequence` is a seqlock: odd
/// means the audio callback is publishing, and even means a stable snapshot.
/// No mutex or allocation is needed in the real-time callback.
pub struct MeterBank {
    slots: Box<[MeterSlot]>,
    master: AtomicU32,
    count: AtomicUsize,
    sequence: AtomicU64,
}

impl MeterBank {
    pub fn new() -> Self {
        Self::with_capacity(16)
    }

    /// Create a bank with room for the current project. The UI grows this
    /// bank between project changes; the audio callback only reads atomics.
    pub fn with_capacity(capacity: usize) -> Self {
        let slots = (0..capacity.max(1))
            .map(|_| MeterSlot::new())
            .collect::<Vec<_>>()
            .into_boxed_slice();
        Self {
            slots,
            master: AtomicU32::new(0.0_f32.to_bits()),
            count: AtomicUsize::new(0),
            sequence: AtomicU64::new(0),
        }
    }

    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    /// Publish the renderer's peaks for one device buffer. Track IDs, rather
    /// than array positions alone, are published so reordered or replaced
    /// projects cannot display another track's level.
    pub fn publish(&self, master: f32, project: &Project, track_peaks: &[Stereo]) {
        // The audio callback is the only writer. Odd/even sequence values let
        // the UI retry instead of observing a partially updated slot.
        self.sequence.fetch_add(1, Ordering::AcqRel);
        self.master
            .store(finite_level(master).to_bits(), Ordering::Relaxed);

        let count = project.tracks.len().min(self.slots.len());
        let previous = self.count.swap(count, Ordering::Relaxed);
        for (index, slot) in self.slots.iter().enumerate().take(count) {
            let levels = track_peaks.get(index).copied().unwrap_or([0.0; 2]);
            slot.track_id
                .store(project.tracks[index].id, Ordering::Relaxed);
            slot.left
                .store(finite_level(levels[0]).to_bits(), Ordering::Relaxed);
            slot.right
                .store(finite_level(levels[1]).to_bits(), Ordering::Relaxed);
        }
        if previous > count {
            for slot in &self.slots[count..previous.min(self.slots.len())] {
                slot.clear();
            }
        }

        self.sequence.fetch_add(1, Ordering::Release);
    }

    /// Read a stable snapshot. A writer can continuously publish, so the
    /// fallback is a fresh atomic read rather than blocking the UI thread.
    pub fn snapshot(&self) -> MeterSnapshot {
        for _ in 0..64 {
            let (sequence, snapshot) = self.read_snapshot();
            if sequence & 1 != 0 {
                std::hint::spin_loop();
                continue;
            }
            if self.sequence.load(Ordering::Acquire) == sequence {
                return snapshot;
            }
        }
        self.read_snapshot().1
    }

    fn read_snapshot(&self) -> (u64, MeterSnapshot) {
        let sequence = self.sequence.load(Ordering::Acquire);
        let count = self.count.load(Ordering::Relaxed).min(self.slots.len());
        let master = f32::from_bits(self.master.load(Ordering::Relaxed));
        let mut tracks = Vec::with_capacity(count);
        for slot in &self.slots[..count] {
            let track_id = slot.track_id.load(Ordering::Relaxed);
            if track_id == 0 {
                continue;
            }
            tracks.push(MeterSample {
                track_id,
                levels: [
                    f32::from_bits(slot.left.load(Ordering::Relaxed)),
                    f32::from_bits(slot.right.load(Ordering::Relaxed)),
                ],
            });
        }
        (sequence, MeterSnapshot { master, tracks })
    }
}

impl Default for MeterBank {
    fn default() -> Self {
        Self::new()
    }
}

fn finite_level(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadence_core::Instrument;

    #[test]
    fn publishes_track_ids_and_independent_stereo_levels() {
        let mut project = Project::new("Meter test");
        let first = project.add_track(Instrument::default());
        let second = project.add_track(Instrument::default());
        let bank = MeterBank::with_capacity(4);
        bank.publish(0.5, &project, &[[0.25, 0.5], [0.75, 1.0]]);

        let snapshot = bank.snapshot();
        assert_eq!(snapshot.master, 0.5);
        assert_eq!(snapshot.levels_for(first), Some([0.25, 0.5]));
        assert_eq!(snapshot.levels_for(second), Some([0.75, 1.0]));
        assert_eq!(snapshot.tracks.len(), 2);
    }

    #[test]
    fn removed_tracks_do_not_leave_stale_samples() {
        let mut project = Project::new("Meter test");
        let first = project.add_track(Instrument::default());
        let second = project.add_track(Instrument::default());
        let bank = MeterBank::with_capacity(4);
        bank.publish(0.5, &project, &[[0.25, 0.5], [0.75, 1.0]]);

        project.tracks.remove(0);
        bank.publish(0.0, &project, &[[0.0, 0.0]]);
        let snapshot = bank.snapshot();
        assert_eq!(snapshot.levels_for(first), None);
        assert_eq!(snapshot.levels_for(second), Some([0.0, 0.0]));
        assert_eq!(snapshot.tracks.len(), 1);
    }

    #[test]
    fn adding_tracks_publishes_the_new_slot() {
        let mut project = Project::new("Meter test");
        project.add_track(Instrument::default());
        let bank = MeterBank::with_capacity(4);
        bank.publish(0.0, &project, &[[0.25, 0.5]]);

        let added = project.add_track(Instrument::default());
        bank.publish(0.0, &project, &[[0.25, 0.5], [0.75, 1.0]]);
        assert_eq!(bank.snapshot().levels_for(added), Some([0.75, 1.0]));
    }

    #[test]
    fn non_finite_levels_are_published_as_zero() {
        let mut project = Project::new("Meter test");
        project.add_track(Instrument::default());
        let bank = MeterBank::with_capacity(2);
        bank.publish(f32::NAN, &project, &[[f32::INFINITY, f32::NEG_INFINITY]]);
        let snapshot = bank.snapshot();
        assert_eq!(snapshot.master, 0.0);
        assert_eq!(snapshot.tracks[0].levels, [0.0, 0.0]);
    }
}
