#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Idle,
    Attack,
    Decay,
    Sustain,
    Release,
}

/// Click-free ADSR with curved attack, decay, and release segments.
#[derive(Clone, Copy, Debug)]
pub struct Adsr {
    stage: Stage,
    value: f32,
    stage_time: f64,
    release_start: f32,
}

impl Adsr {
    pub fn new() -> Self {
        Self {
            stage: Stage::Idle,
            value: 0.0,
            stage_time: 0.0,
            release_start: 0.0,
        }
    }

    pub fn note_on(&mut self) {
        self.stage = Stage::Attack;
        self.stage_time = 0.0;
        self.value = 0.0;
        self.release_start = 0.0;
    }

    pub fn note_off(&mut self) {
        if self.stage != Stage::Idle && self.stage != Stage::Release {
            self.release_start = self.value;
            self.stage = Stage::Release;
            self.stage_time = 0.0;
        }
    }

    pub fn next(
        &mut self,
        attack: f32,
        decay: f32,
        sustain: f32,
        release: f32,
        sample_rate: f32,
    ) -> f32 {
        let dt = 1.0 / f64::from(sample_rate.max(1.0));
        let sustain = sustain.clamp(0.0, 1.0);
        self.stage_time += dt;
        match self.stage {
            Stage::Idle => self.value = 0.0,
            Stage::Attack => {
                let length = f64::from(attack.max(0.001));
                let t = (self.stage_time / length).clamp(0.0, 1.0);
                self.value = (t * t * (3.0 - 2.0 * t)) as f32;
                if t >= 1.0 - 1e-9 {
                    self.value = 1.0;
                    self.stage = Stage::Decay;
                    self.stage_time = 0.0;
                }
            }
            Stage::Decay => {
                let length = f64::from(decay.max(0.001));
                let t = (self.stage_time / length).clamp(0.0, 1.0);
                let remaining = 1.0 - t;
                self.value = sustain + (1.0 - sustain) * (remaining * remaining) as f32;
                if t >= 1.0 - 1e-9 {
                    self.value = sustain;
                    self.stage = Stage::Sustain;
                    self.stage_time = 0.0;
                }
            }
            Stage::Sustain => self.value = sustain,
            Stage::Release => {
                let length = f64::from(release.max(0.005));
                let t = (self.stage_time / length).clamp(0.0, 1.0);
                let remaining = 1.0 - t;
                self.value = self.release_start * (remaining * remaining) as f32;
                if t >= 1.0 - 1e-9 {
                    self.value = 0.0;
                    self.stage = Stage::Idle;
                }
            }
        }
        self.value
    }

    pub fn is_idle(self) -> bool {
        self.stage == Stage::Idle
    }

    #[cfg(test)]
    pub fn value(self) -> f32 {
        self.value
    }
}

impl Default for Adsr {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_enters_sustain_and_releases_to_idle() {
        let mut envelope = Adsr::new();
        envelope.note_on();
        for _ in 0..4_800 {
            envelope.next(0.01, 0.05, 0.4, 0.1, 48_000.0);
        }
        assert!((envelope.value() - 0.4).abs() < 0.0001);
        envelope.note_off();
        // 0.1_f32 is slightly longer than 4,800 samples at 48 kHz.
        for _ in 0..4_801 {
            envelope.next(0.01, 0.05, 0.4, 0.1, 48_000.0);
        }
        assert!(envelope.is_idle());
        assert_eq!(envelope.value(), 0.0);
    }

    #[test]
    fn release_starts_from_the_current_level() {
        let mut envelope = Adsr::new();
        envelope.note_on();
        for _ in 0..24 {
            envelope.next(0.01, 0.1, 0.5, 0.1, 48_000.0);
        }
        let before = envelope.value();
        envelope.note_off();
        let after = envelope.next(0.01, 0.1, 0.5, 0.1, 48_000.0);
        assert!(after <= before);
        assert!(after > 0.0);
    }
}
