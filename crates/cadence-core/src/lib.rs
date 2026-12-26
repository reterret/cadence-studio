#![forbid(unsafe_code)]

//! Cadence's persistent song model and instrument preset library.
//!
//! The core crate has no audio-device or GUI dependencies. Times are stored in
//! quarter-note beats so projects remain independent of tempo and sample rate.

mod presets;
mod project;

pub use presets::InstrumentPreset;
pub use project::*;
