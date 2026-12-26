use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Transport state shared by the UI and audio callback. Position reads stay
/// lock-free. UI updates use a tiny spin lock; the audio callback only
/// try-locks it and abandons a stale position write rather than waiting.
pub struct Transport {
    playing: AtomicBool,
    position_bits: AtomicU64,
    epoch: AtomicU64,
    state_lock: AtomicBool,
}

struct StateGuard<'a> {
    lock: &'a AtomicBool,
}

impl Drop for StateGuard<'_> {
    fn drop(&mut self) {
        self.lock.store(false, Ordering::Release);
    }
}

impl Transport {
    pub fn new() -> Self {
        Self {
            playing: AtomicBool::new(false),
            position_bits: AtomicU64::new(0.0_f64.to_bits()),
            epoch: AtomicU64::new(0),
            state_lock: AtomicBool::new(false),
        }
    }

    fn lock(&self) -> StateGuard<'_> {
        loop {
            match self.state_lock.compare_exchange_weak(
                false,
                true,
                Ordering::Acquire,
                Ordering::Relaxed,
            ) {
                Ok(_) => {
                    return StateGuard {
                        lock: &self.state_lock,
                    };
                }
                Err(_) => std::hint::spin_loop(),
            }
        }
    }

    fn try_lock(&self) -> Option<StateGuard<'_>> {
        self.state_lock
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .ok()
            .map(|_| StateGuard {
                lock: &self.state_lock,
            })
    }

    pub fn is_playing(&self) -> bool {
        self.playing.load(Ordering::Acquire)
    }

    pub fn set_playing(&self, playing: bool) {
        let _guard = self.lock();
        if self.playing.swap(playing, Ordering::AcqRel) != playing {
            self.epoch.fetch_add(1, Ordering::AcqRel);
        }
    }

    pub fn position(&self) -> f64 {
        f64::from_bits(self.position_bits.load(Ordering::Acquire))
    }

    pub fn seek(&self, position: f64) {
        let _guard = self.lock();
        self.epoch.fetch_add(1, Ordering::AcqRel);
        self.store_position(position);
    }

    /// Commit one audio-rendered block only if neither the position nor the
    /// transport epoch changed while that block was being rendered. In
    /// particular, a same-position Seek still changes the epoch and wins.
    pub(crate) fn advance_position(
        &self,
        expected_position: f64,
        new_position: f64,
        expected_epoch: u64,
    ) -> bool {
        let Some(_guard) = self.try_lock() else {
            return false;
        };
        if self.epoch.load(Ordering::Acquire) != expected_epoch
            || self.position_bits.load(Ordering::Acquire) != expected_position.to_bits()
        {
            return false;
        }
        self.store_position(new_position);
        true
    }

    /// Atomically validate and commit an audio-side loop wrap. The epoch
    /// increment invalidates record events from the preceding loop pass.
    pub(crate) fn wrap_position(
        &self,
        expected_position: f64,
        loop_start: f64,
        expected_epoch: u64,
    ) -> bool {
        let Some(_guard) = self.try_lock() else {
            return false;
        };
        if self.epoch.load(Ordering::Acquire) != expected_epoch
            || self.position_bits.load(Ordering::Acquire) != expected_position.to_bits()
        {
            return false;
        }
        self.epoch.fetch_add(1, Ordering::AcqRel);
        self.store_position(loop_start);
        true
    }

    fn store_position(&self, position: f64) {
        let position = if position.is_finite() {
            position.max(0.0)
        } else {
            0.0
        };
        self.position_bits
            .store(position.to_bits(), Ordering::Release);
    }

    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }
}

impl Default for Transport {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Barrier};

    #[test]
    fn transport_seek_play_and_audio_advance_update_atomics() {
        let transport = Transport::new();
        assert_eq!(transport.position(), 0.0);
        transport.seek(4.5);
        assert_eq!(transport.position(), 4.5);
        let epoch = transport.epoch();
        transport.set_playing(true);
        assert!(transport.is_playing());
        assert!(transport.epoch() > epoch);

        let epoch = transport.epoch();
        assert!(transport.advance_position(4.5, 8.25, epoch));
        assert_eq!(transport.position(), 8.25);
        assert_eq!(transport.epoch(), epoch);
    }

    #[test]
    fn stale_audio_advance_cannot_overwrite_same_position_seek_or_stop() {
        let transport = Transport::new();
        transport.set_playing(true);
        transport.seek(4.0);
        let epoch = transport.epoch();

        // Seeking to the current position is still a discontinuity. This is
        // the ABA case that a position-only compare-and-swap would miss.
        transport.seek(4.0);
        assert!(!transport.advance_position(4.0, 4.5, epoch));
        assert_eq!(transport.position(), 4.0);

        let epoch = transport.epoch();
        transport.set_playing(false);
        transport.seek(0.0);
        assert!(!transport.advance_position(4.0, 4.5, epoch));
        assert_eq!(transport.position(), 0.0);
        assert!(!transport.is_playing());
    }

    #[test]
    fn concurrent_audio_commit_and_same_position_seek_leave_seek_position() {
        for _ in 0..64 {
            let transport = Arc::new(Transport::new());
            transport.set_playing(true);
            let epoch = transport.epoch();
            let barrier = Arc::new(Barrier::new(2));
            let audio_transport = Arc::clone(&transport);
            let audio_barrier = Arc::clone(&barrier);
            let audio = std::thread::spawn(move || {
                audio_barrier.wait();
                audio_transport.advance_position(0.0, 0.5, epoch);
            });
            barrier.wait();
            transport.seek(0.0);
            audio.join().unwrap();
            assert_eq!(transport.position(), 0.0);
        }
    }

    #[test]
    fn loop_wrap_is_atomic_and_advances_the_epoch() {
        let transport = Transport::new();
        transport.set_playing(true);
        transport.seek(3.5);
        let epoch = transport.epoch();
        assert!(transport.wrap_position(3.5, 0.0, epoch));
        assert_eq!(transport.position(), 0.0);
        assert_eq!(transport.epoch(), epoch + 1);
        assert!(!transport.wrap_position(0.0, 0.0, epoch));
        assert_eq!(transport.position(), 0.0);
    }
}
