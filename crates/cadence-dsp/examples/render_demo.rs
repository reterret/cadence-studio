#![forbid(unsafe_code)]

use cadence_core::Project;
use cadence_dsp::{render_project, wav::write_wav_24};

fn main() -> Result<(), String> {
    let output = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "cadence-demo.wav".to_string());
    let project = Project::demo();
    let sample_rate = project.sample_rate;
    let buffer = render_project(&project, sample_rate, 2.5)?;
    write_wav_24(&output, &buffer)?;
    println!(
        "Rendered {} ({:.2}s, {} Hz, stereo 24-bit, peak {:.3})",
        output,
        buffer.duration_seconds(),
        buffer.sample_rate(),
        buffer.peak()
    );
    Ok(())
}
