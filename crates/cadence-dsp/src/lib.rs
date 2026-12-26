#![forbid(unsafe_code)]

//! Cadence's safe-Rust synthesis, mixing, and offline rendering engine.

mod effects;
mod engine;
mod envelope;
mod filter;
mod instruments;
mod oscillator;
pub mod wav;

pub use engine::{
    AudioBuffer, LiveEvent, MAX_VOICES, RENDER_BLOCK_FRAMES, RenderEngine, render_project,
};

/// Interleaved stereo is represented as one `[left, right]` frame at a time.
pub type Stereo = [f32; 2];
