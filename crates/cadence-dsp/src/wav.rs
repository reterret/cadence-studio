use crate::AudioBuffer;
use std::path::Path;

/// Writes interleaved stereo as a 24-bit integer PCM WAV.
pub fn write_wav_24(path: impl AsRef<Path>, buffer: &AudioBuffer) -> Result<(), String> {
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: buffer.sample_rate(),
        bits_per_sample: 24,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path.as_ref(), spec)
        .map_err(|error| format!("could not create WAV: {error}"))?;
    for frame in buffer.frames() {
        for &sample in frame {
            if !sample.is_finite() {
                return Err("refusing to export non-finite audio".into());
            }
            let value = (sample.clamp(-1.0, 1.0) * 8_388_607.0).round() as i32;
            writer
                .write_sample(value)
                .map_err(|error| format!("could not write WAV: {error}"))?;
        }
    }
    writer
        .finalize()
        .map_err(|error| format!("could not finalize WAV: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_round_trip_preserves_rate_channels_and_length() {
        let frames = (0..1_000)
            .map(|index| {
                let sample = (index as f32 * 0.03).sin() * 0.5;
                [sample, -sample]
            })
            .collect();
        let buffer = AudioBuffer::from_frames(44_100, frames);
        let path = std::env::temp_dir().join("cadence_wav_round_trip.wav");
        write_wav_24(&path, &buffer).unwrap();
        let mut reader = hound::WavReader::open(&path).unwrap();
        assert_eq!(reader.spec().sample_rate, 44_100);
        assert_eq!(reader.spec().channels, 2);
        assert_eq!(reader.spec().bits_per_sample, 24);
        assert_eq!(reader.samples::<i32>().count(), 2_000);
        let _ = std::fs::remove_file(path);
    }
}
