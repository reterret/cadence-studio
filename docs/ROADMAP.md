# Roadmap

No dates are promised. Each milestone should keep the current project format readable and the offline/live DSP paths identical.

## Milestone 0.2 — Advanced performance and recording

Basic physical MIDI device selection, live audition, exact-gate input, sustain handling, and quantized take recording are included in v0.1. Remaining work:

- Automatic hot-plug handling, MIDI learn, multi-client routing, and sample-accurate clock calibration.
- MIDI note recording with count-in, punch in/out, loop overdub, and takes/comping.
- Metronome with accent patterns and a dedicated output level.
- Note repeat, chord tools, scale highlighting, and step sequencing.
- Standard MIDI file import/export.
- More robust undo grouping for continuous slider drags.

## Milestone 0.3 — Audio and sampling

- Mono/stereo audio recording and waveform clips.
- Multi-sample instruments with root-note mapping, looping, velocity layers, and release samples.
- WAV/AIFF/FLAC import through Rust decoders.
- Clip gain, fades, trim, slip, nudge, and non-destructive edits.
- Time stretching and pitch shifting with offline quality modes.
- Sampler instruments converted from recordings.

## Milestone 0.4 — Automation and plug-ins

- Per-track and per-instrument automation lanes with multiple curve modes.
- Plug-in delay reporting and latency compensation.
- CLAP hosting through a Rust host layer; evaluate VST3/AU separately by platform.
- Plug-in preset state inside versioned project archives.
- Sidechain routing and flexible bus sends.

## Milestone 0.5 — Professional mixer and instruments

- Oversampled nonlinear processing and additional filter/oscillator models.
- Wavetable editor and multi-sample wavetable oscillators.
- Continue the factory library beyond the current 24 presets, including additional orchestral strings, winds, brass, and drum machines. The guided project-local custom studio is already included.
- Mid/side processing, spectral analysis, loudness metering, and reference-level calibration.
- Surround/multichannel buses after the stereo path is fully validated.

## Performance and reliability work (continuous)

- Per-track sorted event cursors instead of whole-project scans.
- Real-time memory pools for voices and events; no note-on allocation in the callback.
- Control-rate parameter interpolation and SIMD for oscillators/filters.
- Callback-deadline benchmarks at 32/64/128/256 frames and 44.1/48/96 kHz.
- Long-duration soak tests, device unplug/reconnect tests, and malformed-project fuzzing.
- Atomic project saves and crash recovery.
- Accessibility, keyboard-only editing, touch support, and UI automation tests.

## Full-parity non-goals for v0.1

Cadence v0.1 does not yet claim FL Studio/GarageBand feature parity. Basic physical MIDI input and quantized note recording are included with documented timing limits. Audio recording, sampling, automation, plug-in hosting, time stretching, advanced MIDI workflows, and comping remain engineering milestones above, not hidden or simulated features.
