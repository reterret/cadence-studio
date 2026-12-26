use cadence_core::Waveform;
use std::f64::consts::TAU;

/// A phase accumulator with PolyBLEP correction for saw and square waves.
#[derive(Clone, Copy, Debug)]
pub struct Oscillator {
    phase: f64,
}

impl Oscillator {
    pub fn new() -> Self {
        Self { phase: 0.0 }
    }

    pub fn with_phase(phase: f64) -> Self {
        Self {
            phase: phase.rem_euclid(1.0),
        }
    }

    pub fn next(&mut self, waveform: Waveform, frequency: f32, sample_rate: f32) -> f32 {
        if sample_rate <= 0.0 || frequency <= 0.0 {
            return 0.0;
        }
        let frequency = frequency.min(sample_rate * 0.49);
        let dt = f64::from(frequency / sample_rate);
        let phase = self.phase;
        let value = match waveform {
            Waveform::Sine => (TAU * phase).sin() as f32,
            Waveform::Triangle => (1.0 - 4.0 * (phase - 0.5).abs()) as f32,
            Waveform::Saw => {
                (2.0 * phase - 1.0 - f64::from(poly_blep(phase as f32, dt as f32))) as f32
            }
            Waveform::Square => {
                let raw = if phase < 0.5 { 1.0 } else { -1.0 };
                (raw + f64::from(poly_blep(phase as f32, dt as f32))
                    - f64::from(poly_blep(((phase + 0.5) % 1.0) as f32, dt as f32)))
                    as f32
            }
        };
        self.phase = (phase + dt).rem_euclid(1.0);
        value
    }
}

impl Default for Oscillator {
    fn default() -> Self {
        Self::new()
    }
}

/// Second-order polynomial correction around a band-limited step.
pub fn poly_blep(t: f32, dt: f32) -> f32 {
    if dt <= 0.0 || dt >= 0.5 {
        return 0.0;
    }
    if t < dt {
        let x = t / dt;
        x + x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oscillators_stay_finite_and_bounded() {
        for waveform in Waveform::ALL {
            let mut oscillator = Oscillator::new();
            for index in 0..8_192 {
                let frequency = 40.0 + (index % 2_000) as f32;
                let sample = oscillator.next(waveform, frequency, 48_000.0);
                assert!(sample.is_finite());
                assert!(sample.abs() < 1.5, "{waveform:?} produced {sample}");
            }
        }
    }

    #[test]
    fn phase_is_deterministic() {
        let mut a = Oscillator::with_phase(0.25);
        let mut b = Oscillator::with_phase(0.25);
        for _ in 0..128 {
            assert_eq!(
                a.next(Waveform::Saw, 440.0, 48_000.0),
                b.next(Waveform::Saw, 440.0, 48_000.0)
            );
        }
    }
}
