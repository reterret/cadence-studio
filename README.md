# Cadence Studio

Cadence Studio is a cross-platform digital audio workstation written in Rust. Version 0.1 is a **working DAW foundation**: it opens with a playable four-track demo, edits real MIDI-note data, synthesizes every sound in code, and exports the arrangement to a 24-bit stereo WAV.

It is not yet a complete FL Studio or GarageBand replacement. Physical MIDI input and quantized note recording are included; audio recording, sampling, automation, plug-ins, advanced MIDI workflows, and several professional features remain on the roadmap.

## Workspace

![Cadence Studio's persistent Arrange workspace and Piano Roll dock](docs/cadence-wide.png)

The interface uses a custom borderless desktop shell, bundled Inter/JetBrains Mono typography, and custom-painted controls around a persistent Arrange workspace. Deep navy surfaces, sky-blue navigation, and amber primary actions create a clearer hierarchy. It includes a resizable Piano Roll / Instrument / Mixer / MIDI / Agents dock with Focus mode, aligned track headers and lanes, frozen rulers and piano keys, empty-drag box selection in both timeline editors, timeline-to-Piano-Roll note reveal, 24 factory instruments, a guided custom-instrument studio, physical MIDI recording, dense-grid-safe note geometry, clear **+ Track** / **+ Note** actions, an editable note inspector, gesture-level undo, compact overflow menus, and **F1 / ?** help. [Wide](docs/cadence-wide.png), [compact](docs/cadence-compact.png), [Instrument](docs/cadence-instrument.png), [Mixer](docs/cadence-mixer.png), [Instrument library](docs/cadence-library.png), [custom creator](docs/cadence-creator.png), [MIDI](docs/cadence-midi.png), and [Agents](docs/cadence-agents.png) documentation captures are included. See [the design and verification notes](docs/DESIGN.md).

## Run

Requires Rust 1.95 or newer.

```bash
cargo run --release -p cadence-app
```

The executable is named `cadence` (`cadence.exe` on Windows). A release build is recommended because the synthesizer is DSP-intensive.

A pre-rendered [cadence-demo.wav](cadence-demo.wav) is included: 11.03 seconds, stereo 24-bit PCM at 48 kHz. Regenerate it through the same public DSP/export API with:

```bash
cargo run -p cadence-dsp --example render_demo -- cadence-demo.wav
```

Cadence uses CPAL for audio devices (WASAPI on Windows), midir for physical MIDI input, bounded crossbeam queues between the device/audio/UI threads, eframe/egui for the desktop interface, and rfd for file dialogs. All application and DSP logic is safe Rust; OS windowing, file-dialog, MIDI, and audio APIs are accessed through Rust crates.

## Included in v0.1

- **Custom desktop shell:** a unified 48 px borderless header with brand, editable project name, dirty indicator, file commands, audio health, drag/double-click window handling, minimize/maximize/close controls, a resize grip, and a generated application icon.
- **Custom visual system:** deep navy/graphite surfaces, sky-blue navigation and selection, meaningful amber transport/primary actions, variable-weight Inter and JetBrains Mono fonts, and custom buttons, sliders, faders, meters, notes, and grids. Project identity and file commands share one command header; editor tabs use a quiet segmented control and the transport uses continuous hardware-style decks.
- **Arrangement:** four-track demo, note lanes, loop range with explicit In/Out controls, ruler seeking, zooming, track colors, live per-track stereo meters in the headers, and shared-library **+ Track** creation/deletion. Drag an empty lane to box-select notes across tracks; drag a selected note to move the group as one undoable action, and Delete removes the whole selection. Clicking a timeline note opens it in Piano Roll at the same track, pitch, and time.
- **Timeline grid:** responsive note heights keep dense chords and horizontal pitch guides visible at wide and compact sizes; ruler and lane grids stay aligned while zooming and scrolling.
- **Piano roll:** **+ Note** at the playhead or double-click to add, click to audition, empty-drag box selection with group move/delete/undo, timeline-click reveal, drag to move with pitch-change retriggering, right-edge/Alt-drag resize, and right-click, Delete key, or inspector **Delete** to remove. The selected-note inspector supports precise Pitch, Start, Length, and velocity editing; empty grids explain the creation and selection paths.
- **Instruments:** 24 factory presets spanning subtractive synthesis, stereo unison, FM, Karplus–Strong strings, synthesized drums, and a six-partial additive engine. A large preset-identity banner and live waveform/ADSR parameter displays make the rack easier to scan. The guided custom studio starts from any factory family/template, exposes family-specific macros with units and reset, auditions the unsaved candidate through the selected track, and commits **Create & load** as one undoable action. Save as, Update, Rename, Delete, Load, and Add track remain available with stable IDs and per-track reset snapshots.
- **Physical MIDI:** startup/Refresh device enumeration, stable port IDs, Omni or channel-filtered input, selected-track arming, live audition, exact per-note gate identities, sustain/retrigger/panic handling, and a dedicated MIDI panel plus transport Record button.
- **Coding-agent launcher:** the **Agents** tab detects and launches **Antigravity (`agy`), Codex (`codex`), Claude Code (`claude`), OpenCode (`opencode`), Cline (`cline`), and Vibe (`vibe`)**. Choose an existing workspace, then click **Launch** to open a new interactive terminal there. Detection runs fixed `--version` commands on bounded background threads; only the six allowlisted commands can be launched. Detection and launch resolve canonical absolute executables outside the selected workspace, and workspace paths are passed as process working directories rather than shell text. Cadence never reads or stores agent credentials, and **Terminal opened** does not claim authentication or an API connection. Project, transport, and audition key presses are disabled on the Agents tab; NoteOff/Escape releases remain active to prevent stuck notes. Windows launching is verified; Linux supports common terminal emulators, while macOS currently reports the manual command instead of launching automatically.
- **MIDI recording:** raw notes are timestamped at audio-segment resolution in the CPAL callback, accumulated outside the project, then quantized independently at start/end on commit. Snap/quantize/loop range are captured at Record start; one Ctrl+Z undoes the whole take. Stop/Pause/Seek close held notes before moving, and the first loop wrap ends the take. This is not sample-accurate hardware MIDI timing.
- **Mixer:** responsive track strips with per-track volume, pan, mute, solo, drive, tempo-synced ping-pong delay, algorithmic reverb, real post-fader left/right meters with peak hold and clip LEDs, plus Master output metering and limiting. Small sessions fill the available width; dense sessions scroll without losing Master.
- **Transport:** play/pause, stop, seek, tempo from 20–300 BPM, sample-aware loop wrapping, and physical-MIDI Record.
- **Live audition:** computer-keyboard notes, physical MIDI notes, and piano-roll click/drag audition work while playing or paused. Editor note clicks, drag starts, pitch changes, velocity-lane gestures, and Up/Down nudges use an engine-timed 800 ms gate that starts the normal release automatically—even for a fast click—so no UI NoteOff is required.
- **Projects:** versioned `.cadence` JSON save/load with validation, v1 compatibility, embedded track instruments, and reusable project-local custom presets.
- **Export:** background-rendered, 24-bit stereo PCM WAV at 44.1, 48, 88.2, or 96 kHz, including a 2.5-second effects/release tail.
- **Editing:** undo/redo for note and parameter edits.
- **Guidance:** labeled Help at wide widths, **F1 / ?** shortcuts, **Ctrl/Cmd+1…5** dock navigation, **Ctrl/Cmd+L** instrument library, a centered scrollable gesture reference, contextual empty states, action-oriented status messages, and splitter tooltips.

No instrument samples or external media downloads are required. The two bundled OFL fonts and their license notices are included under `crates/cadence-app/assets/fonts/`.

## Controls

| Input | Action |
|---|---|
| Ctrl+scroll over Arrange or Piano Roll | Zoom only that editor in / out while keeping the beat under the pointer stationary |
| Space | Play / pause when a text field is not focused |
| Home | Return to beat zero |
| F1 or ? | Open the scrollable Controls & gestures reference |
| Ctrl/Cmd+1…5 | Switch Piano Roll / Instrument / Mixer / MIDI / Agents |
| Ctrl/Cmd+L | Open the instrument library |
| Ctrl/Cmd+S | Save project |
| Ctrl/Cmd+Z | Undo |
| Ctrl/Cmd+Y | Redo |
| Delete / Backspace | Delete the selected note or box selection |
| Escape | Release all live notes |
| Z S X D C V G B H N J M | Chromatic computer-keyboard octave |
| Q W E R T Y U I | Upper-octave diatonic notes |
| + Track / Library | Browse factory and project custom instruments; explicitly load or add a track |
| + Note | Add a snap-length note at the playhead, audition it, and reveal it |
| MIDI tab → Refresh / Connect | Enumerate and open a physical MIDI input; use Refresh after hot-plugging |
| MIDI tab → Arm selected track / Record take | Audition and record the selected track with the captured Snap/quantize settings |
| Transport Record | Start or stop a physical-MIDI take after the device is connected and the track is armed |
| Agents tab → Choose… / Launch | Choose an existing coding workspace and open the selected agent CLI in a new terminal |
| Agents tab → Refresh / Docs / Install | Recheck CLI versions or open the official agent documentation |
| Double-click arrangement lane | Add a note |
| Drag empty arrangement lane | Box-select notes whose drawn rectangles intersect the marquee, across tracks |
| Drag a selected arrangement note | Move the whole box selection with one undo checkpoint |
| Click an arrangement note | Open Piano Roll on that track and reveal the exact note |
| Double-click piano-roll grid | Add and audition a pitched note |
| Drag empty piano-roll grid | Box-select notes; drag a selected note to move the group |
| Click piano-roll note | Select and audition it |
| Library → + New custom | Choose a template, shape macros, Preview, then Create & load |
| Save as / Update / Rename / Delete in Instrument library | Manage reusable project custom presets; library-only edits leave existing tracks unchanged |
| Selected-note Pitch / Start / Length fields | Drag or type precise values; pitch edits audition |
| Inspector Delete | Delete the selected note or selection as one undoable action |
| Reset preset / Reset effects | Restore instrument/effect defaults as one undoable action |
| Drag piano-roll note | Move in time/pitch; audition the start and each new pitch |
| Drag note's right edge | Resize |
| Click/drag velocity lane | Edit velocity and audition the note |
| Up/Down arrow | Nudge selected note's pitch and audition the new pitch |
| Left/Right arrow | Nudge selected note's start by one snap step |
| Right-click note | Delete |
| Click arrangement ruler | Seek |
| Double-click empty header space | Maximize / restore the window |
| Drag bottom-right grip | Resize the window |

The keyboard octave controls are above the piano roll. Middle C is C4/MIDI 60.

### Drum note map

| MIDI pitch | Sound |
|---|---|
| 35–36 | Kick |
| 37 | Rim |
| 38, 40 | Snare |
| 39 | Clap |
| 42 | Closed hat |
| 45, 47, 48, 50 | Toms |
| 46 | Open hat |
| 49, 51–53, 55, 57, 59 | Crash |
| 56 | Cowbell |

## Synthesis and audio design

- PolyBLEP-corrected saw and square oscillators, plus sine and triangle waves.
- Seven-voice unison with detuning, equal-power stereo spread, and sine sub reinforcement.
- Curved ADSR envelopes and a topology-preserving state-variable low-pass/band-pass/high-pass filter.
- Feedback FM with modulation-index envelopes and an inharmonic tine transient for electric-piano and bell presets.
- Six-partial additive synthesis with per-harmonic levels, Nyquist skipping, ADSR, and stereo spread for organs and choirs.
- Fractional-delay Karplus–Strong string modeling with excitation brightness and loop damping.
- Pitch-enveloped kick/tom synthesis, filtered noise snare/clap/hats/crash, metallic oscillators, rim, and cowbell.
- Stereo ping-pong delay, six-comb/three-all-pass reverb per channel, DC blocking, and a smoothed master limiter.
- Sample-offset note-on/note-off scheduling within render blocks.
- The same `RenderEngine` drives live output and offline export, preventing export-only DSP differences.

Transport state uses atomics with validated, try-locked audio position commits and project snapshots use `ArcSwap`; a concurrent Stop/Seek cannot be overwritten by an older audio block. Physical MIDI uses bounded lock-free queues and preallocated gate slots, original-route note cleanup, and stale-take rejection; the UI commits each completed take once. Track/effect buffers are prepared before streaming. The current scheduler still scans project notes per block and allocates some voice/event data on note-on; very large sessions will need the indexed scheduler and real-time memory pool described in [the architecture guide](docs/ARCHITECTURE.md).

## Tests

```bash
cargo test --workspace
cargo check --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
```

The current suite has **109 passing tests** (81 app, 8 core, 20 DSP), and Clippy is clean with warnings denied. Native Windows smoke tests covered 1440×900 and 1080×680 layouts, compact menus, scrolling, Arrange and Piano Roll editing, timeline-to-roll reveal, the 24-preset library, guided creator Preview/Create & load/Cancel/FM switching, one-step create-and-load Undo, and click audition through the master meter. The redesigned chrome and all five dock tabs were captured at both target sizes with no egui ID-clash warnings. All six agent CLIs reported their installed versions in the UI, and scrolling reached every action. Delete and Space on the Agents tab preserved the selected note and `01.01.000` playhead. A real Codex launch from a workspace containing a fake `codex.cmd` opened the trusted npm Codex terminal; the fake script’s marker was absent, and the test terminal was closed without issuing an agent prompt. A physical **MPK mini Plus** was enumerated and connected successfully; empty-take Record start/stop and loop-boundary behavior were also checked. The final transport build completed four native Play/Stop cycles, each returning to `01.01.000`, with no egui ID-clash warnings. Actual performed-note capture still requires a hardware performance pass; synthetic packets, raw timestamps, gates, sustain, quantization, and atomic take commits are covered by device-independent tests. See [docs/DESIGN.md](docs/DESIGN.md) for exact scope and remaining limits. The documentation captures come from native Windows builds.

Tests cover project round-trips and validation, custom-preset persistence and v1 compatibility, every factory and additive instrument, oscillator/filter/envelope behavior, sample-accurate sequencer note starts, complete demo rendering, finite and bounded output, effects tails, limiting, WAV round-trips, paused live audition, unsaved-instrument preview, exact physical-gate release, MIDI parsing, sequence/generation faults, sustain, route-reroute cleanup, loop boundaries, stale Record/loop ordering, independent endpoint quantization, transport race regressions, original-route computer-key releases, atomic project insertion, stable five-tab navigation, six-agent metadata, malicious agent/terminal resolution, Windows path normalization, bounded detection output, and workspace validation. Device-independent tests do not require speakers, a microphone, or a MIDI controller.

## Workspace layout

```text
cadence-studio/
├── crates/
│   ├── cadence-core/   # Song model, validation, presets, demo, JSON persistence
│   ├── cadence-dsp/    # Oscillators, voices, effects, sequencer, offline render, WAV
│   └── cadence-app/    # egui UI, CPAL output, physical MIDI input/record, transport, files
├── docs/
│   ├── ARCHITECTURE.md
│   ├── DESIGN.md
│   ├── UX_AUDIT.md
│   └── ROADMAP.md
└── Cargo.toml
```

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for engine data flow, [docs/DESIGN.md](docs/DESIGN.md) for the interface and runtime verification, and [docs/ROADMAP.md](docs/ROADMAP.md) for the path toward full DAW parity.

## License

**Unlicense**; see [LICENSE](LICENSE). The project code and documentation are dedicated to the public domain. Bundled Inter and JetBrains Mono fonts remain licensed under the SIL Open Font License, and third-party Rust crates retain their own licenses; the font notices are preserved in `crates/cadence-app/assets/fonts/Inter-OFL.txt` and `crates/cadence-app/assets/fonts/JetBrainsMono-OFL.txt`.
