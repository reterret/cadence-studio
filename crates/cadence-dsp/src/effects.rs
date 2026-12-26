use crate::Stereo;

pub struct PingPongDelay {
    left: Vec<f32>,
    right: Vec<f32>,
    write_index: usize,
}

impl PingPongDelay {
    pub fn new(sample_rate: u32) -> Self {
        let length = (sample_rate.max(8_000) as usize * 4 + 4).next_power_of_two();
        Self {
            left: vec![0.0; length],
            right: vec![0.0; length],
            write_index: 0,
        }
    }

    pub fn reset(&mut self) {
        self.left.fill(0.0);
        self.right.fill(0.0);
        self.write_index = 0;
    }

    pub fn process_at_rate(
        &mut self,
        input: Stereo,
        delay_seconds: f32,
        sample_rate: f32,
        feedback: f32,
        mix: f32,
    ) -> Stereo {
        let max_delay = self.left.len() as f32 - 3.0;
        let delay = (delay_seconds * sample_rate.max(1.0)).clamp(1.0, max_delay);
        self.process_samples(input, delay, feedback, mix)
    }

    fn process_samples(
        &mut self,
        input: Stereo,
        delay_samples: f32,
        feedback: f32,
        mix: f32,
    ) -> Stereo {
        let length = self.left.len();
        let delayed_left = read_linear(&self.left, self.write_index, delay_samples);
        let delayed_right = read_linear(&self.right, self.write_index, delay_samples);
        let feedback = feedback.clamp(0.0, 0.92);
        self.left[self.write_index] = input[0] + delayed_right * feedback;
        self.right[self.write_index] = input[1] + delayed_left * feedback;
        self.write_index = (self.write_index + 1) % length;
        let mix = mix.clamp(0.0, 1.0);
        let dry = 1.0 - mix;
        [
            input[0] * dry + delayed_left * mix,
            input[1] * dry + delayed_right * mix,
        ]
    }
}

fn read_linear(buffer: &[f32], write_index: usize, delay: f32) -> f32 {
    let length = buffer.len();
    let position = (write_index as f32 - delay).rem_euclid(length as f32);
    let first = position.floor() as usize % length;
    let second = (first + 1) % length;
    let fraction = position - position.floor();
    buffer[first] * (1.0 - fraction) + buffer[second] * fraction
}

#[derive(Clone)]
struct Comb {
    buffer: Vec<f32>,
    index: usize,
    store: f32,
}

impl Comb {
    fn new(length: usize) -> Self {
        Self {
            buffer: vec![0.0; length.max(1)],
            index: 0,
            store: 0.0,
        }
    }

    fn reset(&mut self) {
        self.buffer.fill(0.0);
        self.index = 0;
        self.store = 0.0;
    }

    fn process(&mut self, input: f32, feedback: f32, damping: f32) -> f32 {
        let output = self.buffer[self.index];
        self.store = output * (1.0 - damping) + self.store * damping;
        self.buffer[self.index] = input + self.store * feedback;
        self.index = (self.index + 1) % self.buffer.len();
        output
    }
}

#[derive(Clone)]
struct AllPass {
    buffer: Vec<f32>,
    index: usize,
}

impl AllPass {
    fn new(length: usize) -> Self {
        Self {
            buffer: vec![0.0; length.max(1)],
            index: 0,
        }
    }

    fn reset(&mut self) {
        self.buffer.fill(0.0);
        self.index = 0;
    }

    fn process(&mut self, input: f32) -> f32 {
        let buffered = self.buffer[self.index];
        let output = buffered - input;
        self.buffer[self.index] = input + buffered * 0.5;
        self.index = (self.index + 1) % self.buffer.len();
        output
    }
}

/// A stereo Schroeder/Freeverb-style algorithmic room with six comb filters
/// and three all-pass diffusers per channel.
pub struct Reverb {
    comb_left: [Comb; 6],
    comb_right: [Comb; 6],
    all_pass_left: [AllPass; 3],
    all_pass_right: [AllPass; 3],
}

impl Reverb {
    pub fn new(sample_rate: u32) -> Self {
        let scale = sample_rate.max(8_000) as f32 / 44_100.0;
        const COMB_TUNING: [usize; 6] = [1_116, 1_188, 1_277, 1_356, 1_422, 1_491];
        const AP_TUNING: [usize; 3] = [556, 441, 341];
        let comb = |offset: usize| {
            std::array::from_fn(|index| {
                Comb::new(((COMB_TUNING[index] + offset) as f32 * scale) as usize)
            })
        };
        let all_pass = |offset: usize| {
            std::array::from_fn(|index| {
                AllPass::new(((AP_TUNING[index] + offset) as f32 * scale) as usize)
            })
        };
        Self {
            comb_left: comb(0),
            comb_right: comb(23),
            all_pass_left: all_pass(0),
            all_pass_right: all_pass(23),
        }
    }

    pub fn reset(&mut self) {
        for comb in &mut self.comb_left {
            comb.reset();
        }
        for comb in &mut self.comb_right {
            comb.reset();
        }
        for all_pass in &mut self.all_pass_left {
            all_pass.reset();
        }
        for all_pass in &mut self.all_pass_right {
            all_pass.reset();
        }
    }

    pub fn process(&mut self, input: Stereo, mix: f32, size: f32) -> Stereo {
        let mix = mix.clamp(0.0, 1.0);
        if mix <= 0.0 {
            return input;
        }
        let feedback = 0.76 + size.clamp(0.0, 1.0) * 0.2;
        let damping = 0.22;
        let left_input = (input[0] + input[1] * 0.35) * 0.12;
        let right_input = (input[1] + input[0] * 0.35) * 0.12;
        let mut left = 0.0;
        let mut right = 0.0;
        for comb in &mut self.comb_left {
            left += comb.process(left_input, feedback, damping);
        }
        for comb in &mut self.comb_right {
            right += comb.process(right_input, feedback, damping);
        }
        left /= self.comb_left.len() as f32;
        right /= self.comb_right.len() as f32;
        for all_pass in &mut self.all_pass_left {
            left = all_pass.process(left);
        }
        for all_pass in &mut self.all_pass_right {
            right = all_pass.process(right);
        }
        let dry = 1.0 - mix * 0.65;
        [
            input[0] * dry + left * mix * 1.4,
            input[1] * dry + right * mix * 1.4,
        ]
    }
}

pub struct MasterBus {
    previous_x: Stereo,
    previous_y: Stereo,
    detector: f32,
    gain: f32,
}

impl MasterBus {
    pub fn new() -> Self {
        Self {
            previous_x: [0.0; 2],
            previous_y: [0.0; 2],
            detector: 0.0,
            gain: 1.0,
        }
    }

    pub fn reset(&mut self) {
        self.previous_x = [0.0; 2];
        self.previous_y = [0.0; 2];
        self.detector = 0.0;
        self.gain = 1.0;
    }

    pub fn process(&mut self, input: Stereo, volume: f32, limiter: bool) -> Stereo {
        let mut output = [0.0; 2];
        for channel in 0..2 {
            // Remove subsonic DC without touching the musical low end.
            let x = input[channel] * volume.clamp(0.0, 2.0);
            let y = x - self.previous_x[channel] + 0.995 * self.previous_y[channel];
            self.previous_x[channel] = x;
            self.previous_y[channel] = y;
            output[channel] = y;
        }
        let peak = output[0].abs().max(output[1].abs());
        if peak > self.detector {
            self.detector = peak;
        } else {
            self.detector *= 0.9995;
        }
        if limiter {
            let target = if self.detector > 0.86 {
                0.86 / self.detector.max(0.0001)
            } else {
                1.0
            };
            let smoothing = if target < self.gain { 0.35 } else { 0.025 };
            self.gain += (target - self.gain) * smoothing;
            for sample in &mut output {
                *sample = soft_clip(*sample * self.gain);
            }
        } else {
            self.gain = 1.0;
            for sample in &mut output {
                *sample = sample.clamp(-1.0, 1.0);
            }
        }
        output
    }
}

impl Default for MasterBus {
    fn default() -> Self {
        Self::new()
    }
}

fn soft_clip(sample: f32) -> f32 {
    const KNEE: f32 = 0.85;
    let absolute = sample.abs();
    if absolute <= KNEE {
        sample
    } else {
        sample.signum() * (KNEE + (1.0 - KNEE) * ((absolute - KNEE) / (1.0 - KNEE)).tanh())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delay_and_reverb_have_audio_tails() {
        let mut delay = PingPongDelay::new(48_000);
        let mut reverb = Reverb::new(48_000);
        let mut tail_energy = 0.0;
        for index in 0..30_000 {
            let input = if index == 0 { [0.8, 0.6] } else { [0.0; 2] };
            let delayed = delay.process_at_rate(input, 0.05, 48_000.0, 0.5, 0.8);
            let reverberated = reverb.process(delayed, 0.7, 0.8);
            if index > 2_500 {
                tail_energy += reverberated[0].abs() + reverberated[1].abs();
            }
            assert!(reverberated[0].is_finite() && reverberated[1].is_finite());
        }
        assert!(tail_energy > 0.001);
    }

    #[test]
    fn limiter_keeps_extreme_input_bounded() {
        let mut master = MasterBus::new();
        for _ in 0..10_000 {
            let output = master.process([20.0, -20.0], 2.0, true);
            assert!(output[0].is_finite() && output[1].is_finite());
            assert!(output[0].abs() <= 1.0 && output[1].abs() <= 1.0);
        }
    }
}
