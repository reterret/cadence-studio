use cadence_core::FilterMode;
use std::f32::consts::PI;

/// TPT (topology-preserving transform) state-variable filter.
///
/// This structure preserves behavior under nonlinear state and avoids the
/// parameter-dependent delay of a naive chamberlin filter.
#[derive(Clone, Copy, Debug, Default)]
pub struct StateVariableFilter {
    ic1eq: f32,
    ic2eq: f32,
}

impl StateVariableFilter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn process(
        &mut self,
        input: f32,
        cutoff: f32,
        resonance: f32,
        mode: FilterMode,
        sample_rate: f32,
    ) -> f32 {
        let nyquist_safe = sample_rate.max(2.0) * 0.45;
        let cutoff = cutoff.clamp(10.0, nyquist_safe);
        let g = (PI * cutoff / sample_rate.max(2.0)).tan();
        let q = 0.707 + resonance.clamp(0.0, 1.0) * 7.0;
        let k = 1.0 / q;
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;

        let v0 = input;
        let v3 = v0 - self.ic2eq;
        let v1 = a1 * self.ic1eq + a2 * v3;
        let v2 = self.ic2eq + a2 * self.ic1eq + a3 * v3;
        self.ic1eq = 2.0 * v1 - self.ic1eq;
        self.ic2eq = 2.0 * v2 - self.ic2eq;

        match mode {
            FilterMode::LowPass => v2,
            FilterMode::BandPass => v1,
            FilterMode::HighPass => v0 - k * v1 - v2,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    fn rms_after_settling(frequency: f32) -> f32 {
        let mut filter = StateVariableFilter::new();
        let mut sum = 0.0;
        let mut count = 0;
        for index in 0..8_192 {
            let input = (TAU * frequency * index as f32 / 48_000.0).sin();
            let output = filter.process(input, 500.0, 0.1, FilterMode::LowPass, 48_000.0);
            assert!(output.is_finite());
            if index >= 4_096 {
                sum += output * output;
                count += 1;
            }
        }
        (sum / count as f32).sqrt()
    }

    #[test]
    fn low_pass_attenuates_high_frequencies() {
        let low = rms_after_settling(100.0);
        let high = rms_after_settling(8_000.0);
        assert!(low > 0.5, "low-band RMS was {low}");
        assert!(high < low * 0.1, "low={low}, high={high}");
    }
}
