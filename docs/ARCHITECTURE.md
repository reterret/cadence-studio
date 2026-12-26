# Cadence Studio architecture

## Dependency direction

```text
cadence-app  →  cadence-dsp  →  cadence-core
   UI/audio       DSP/render      song data
```

`cadence-core` has no GUI or audio-device dependency. `cadence-dsp` renders any valid core project without knowing about windows or devices. `cadence-app` owns the native stream, midir input connection, bounded MIDI queues, file dialogs, editing state, take commits, background export worker, and standalone coding-agent launcher. Physical MIDI types and agent process state never enter the serialized project format.

## Musical time and project data

- Note starts and durations are `f64` quarter-note beats, not samples.
- MIDI pitch 60 is C4; velocity is normalized to `0.0..=1.0`.
- Track and note IDs are persistent `u64` values.
- Tempo and sample rate are independent. A beat converts to frames with:

```text
frames = beats × 60 × sample_rate / tempo
```

- `.cadence` files are pretty-printed JSON with `format_version = 2`; version 1 files load through defaulted compatibility fields.
- Tracks embed their instrument and an optional loaded-base snapshot. `user_presets` stores reusable custom definitions with stable IDs; deleting a library entry does not remove a track's embedded sound.
- `Project::validate` rejects unsupported versions, invalid tempo/sample rates/loop ranges, duplicate IDs, invalid instrument parameters, non-finite timing, invalid pitches, and invalid velocities before rendering or saving.

## Shared live state

The UI owns an editable `Project`. After each UI pass, changed projects are published as a new `Arc<Project>` through `arc_swap::ArcSwap`. The audio callback loads one snapshot per device callback, so it never takes a UI lock and sees an internally consistent song.

`Transport` contains atomics for:

- playing state;
- playhead position as `f64` bits;
- an epoch counter incremented by play/pause/seek actions and audio-side loop discontinuities;
- a small state lock that serializes UI updates with audio position commits.

The UI may briefly spin for that lock; the audio callback only try-locks it and never waits. An audio block advances the playhead only when both its expected position and epoch still match, so a concurrent Stop/Seek—including a seek to the same position—cannot be overwritten by an old block. An epoch change clears voices and effect tails before rendering resumes. Normal playhead advancement does not increment the epoch. Loop wrapping validates and commits the new position and epoch, finalizes any active take, and uses the same reset path.

Computer-keyboard events travel through a `std::sync::mpsc` channel. Sends occur on the UI thread; the audio thread uses `try_recv`, never a blocking receive. Each held key stores its original track and pitch, so track/octave changes cannot redirect its NoteOff. Physical MIDI uses separate bounded `ArrayQueue` channels and fixed-size packets, detailed below.

## Render block flow

```text
load project snapshot
  → handle transport epoch
  → drain editor/computer-key live events
  → process bounded physical-MIDI commands at each render segment
  → split device buffer at loop boundaries (finalize take + advance epoch)
  → find sequencer note events in the block
  → sort by frame offset (note-off before note-on)
  → render voices into per-track buffers
  → track drive → ping-pong delay → reverb → volume/pan
  → sum tracks → DC blocker → master volume/limiter
  → publish master and per-track L/R meter peaks → convert to the device sample format
```

`RenderEngine` accumulates post-effects, post-fader, post-pan peak contribution for each track across the current device buffer, preserving those peaks across loop-wrap DSP resets. The audio callback publishes them through an `ArcSwap<MeterBank>`: the UI thread grows the bank when a project gains tracks, while the callback only loads the current bank and writes atomics. The UI applies display release, peak hold, and click-to-reset clip latches independently for each channel. No meter values are synthesized in the interface.

Note events are applied at exact frame offsets inside a block. A discontinuity between the expected and actual start beat is treated as a seek. While paused, `render_live_block` renders held voices and effect tails without reading the arrangement or advancing the playhead.

The voice table holds at most 128 voices. When full, finished voices are removed first; otherwise the oldest serial voice is stolen.

## Instrument voices

| Core kind | DSP implementation |
|---|---|
| `Synth` | PolyBLEP saw/square, sine/triangle, unison detune and pan, sub oscillator, dual ADSR, stereo TPT state-variable filters, drive |
| `Fm` | Carrier/modulator phase accumulators, feedback, modulation-index decay, amplitude ADSR, inharmonic tine transient |
| `Pluck` | Deterministic noise excitation, fractional-delay loop, damping filter, exponential decay, fast note-off damping |
| `Drums` | Pitch-enveloped sine bodies, filtered deterministic noise, metallic partials, per-articulation envelopes and panning |
| `Additive` | Six harmonic phase accumulators with per-partial levels, Nyquist skipping, amplitude ADSR, and stereo spread |

Custom presets reuse these same `InstrumentKind` payloads and the normal voice construction path; there is no separate custom-audio renderer. All random-looking excitation is deterministic and seeded from note/pitch data, so offline renders are repeatable.

## Physical MIDI input and take commits

`midir` is isolated in `cadence-app`; neither `cadence-core` nor `cadence-dsp` depends on a device backend. The callback parses complete MIDI 1.0 messages into fixed-size packets and pushes them into a bounded `ArrayQueue<AudioInput>`. Running status is not guessed. NoteOn velocity zero becomes NoteOff; sustain, All Notes Off, and All Sound Off have explicit packet kinds.

The CPAL callback drains commands before paused rendering and before every playing render segment. `RealtimeIo` owns 16×128 fixed gate slots, allocated before the stream starts. Each active gate stores its original track, optional take session/timeline, raw start beat, pitch, velocity, and key/pedal state. Physical `LiveEvent::GateNoteOn/GateNoteOff` carries a unique gate ID into `RenderEngine`, so same-pitch articulations release independently. Changing track/channel route releases all old-route gates and clears sustain before accepting new input. Editor auditions retain their separate engine-timed gate.

Completed notes travel as fixed `RawNote` values through a second bounded `ArrayQueue<RecordEvent>`. The audio producer emits all completed Note events before `TakeStopped`, preserving take order. The UI only accumulates these raw values while the session matches; it does not allocate note IDs or mutate `Project` in the audio callback.

At commit, `recording::prepare_notes` filters session/timeline/track, rejects invalid intervals, quantizes start and end independently, applies the captured loop range and minimum duration, and sorts the result. `project_after_take` inserts into a cloned `Project`; only a successful nonempty result replaces the UI project and creates one undo checkpoint. `commit_shared` publishes the new snapshot after the UI pass.

Timing and failure policy:

- Raw beats use the current segment start and the same project tempo/sample rate as the renderer. This is audio-segment resolution, **not sample-accurate external MIDI**.
- Stop/Pause/Seek is a handshake: the UI waits for `TakeStopped` before applying the pending transport action, so active notes close at the old playhead.
- The first loop wrap atomically commits the new position/epoch, closes gates at loop end, emits the stopped event, and resets the engine. A StartTake command whose captured timeline is stale is acknowledged and rejected rather than recording into the next pass. Loop overdub is not implicit.
- Device generations reject late packets. Sequence gaps and queue overflow cause an explicit input reset; reset commands retry while full rather than falsely reporting success.
- Snap, quantize, and loop range are captured at Record start. Tempo/loop editing—including Arrange ruler handles—and project replacement are guarded during a take. A rejected handle gesture stays inert until pointer release.
- Device enumeration occurs at startup and on Refresh, not in a tight UI timer. Automatic hotplug notification and backend_timestamp/CPAL clock calibration remain future work.

Unsaved custom-instrument preview uses the owned `LiveEvent::AuditionInstrument` path. It starts a normal voice with the candidate `Instrument` through an existing track's mixer/effects and never edits the project. Physical gate IDs and preview events are runtime state, not project-format changes.

## Coding-agent process isolation

`agents.rs` contains six immutable metadata records and no project/audio types. Detection and launching run on background threads and return `AgentEvent` values through `std::sync::mpsc` receivers; the egui thread only drains `try_recv`. Detection has a four-second deadline and cleans up timed-out children. Launch validates an existing directory and uses it as `Command::current_dir`, never as shell source. The command is selected only from the fixed `AgentId` table and resolved to a canonical absolute executable outside the current/selected workspace before both detection and launch; Windows verbatim prefixes are normalized only at the `cmd.exe` boundary. `app_agents.rs` owns receivers and per-card view state, so opening, closing, or switching the panel neither kills a terminal nor creates a project undo/dirty change. A successful spawn is displayed as **Terminal opened**, not as authenticated or API-connected.

## Offline export

`render_project` validates the song, computes arrangement duration plus the requested tail, and calls the same `RenderEngine::render_block` used by CPAL. `write_wav_24` writes interleaved stereo integer PCM and rejects non-finite samples. Export runs on a worker thread in the app.

A 30-minute render safety limit prevents accidental enormous allocations. Empty projects produce an empty buffer rather than a file full of silence.

## Current real-time limits

Version 0.1 is designed for small and medium sketches, not unlimited professional sessions:

- The scheduler scans all notes for each block instead of maintaining per-track sorted event cursors.
- Voice creation clones parameters and allocates some voice data on note-on.
- Event storage and newly added track state can allocate during a callback.
- Filters currently compute coefficients per sample; block-parameter interpolation and SIMD are future work.
- There is no plug-in host, sample-accurate external clock, latency compensation, or multi-client device sharing yet.
- Physical MIDI queues/gates are fixed-size, but the existing renderer still allocates on some note-on paths; bounded input does not make the whole callback hard-real-time-safe.

The next performance pass should add per-track event indices, reusable event/voice pools, parameter smoothing at control-rate intervals, and benchmarks measured against the device callback deadline.
