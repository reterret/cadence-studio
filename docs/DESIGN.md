## Design direction

Cadence uses a custom deep-navy/graphite workspace rather than stock egui chrome. Amber is reserved for transport/loop and primary actions, sky blue for navigation/focus/selection, violet for Solo, muted gold for Mute, and warning red for Record/destructive states. Track colors remain identifiers rather than large filled surfaces. Softer radii, raised controls, hairline separators, custom vector controls, and monospace numeric readouts give the app its own visual language. It is intentionally a dark-room tool; there is no partially configured light theme.

The desktop shell is custom:

- A unified borderless **48 px header** with the brand, editable project name, dirty indicator, New/Open/Save, Export/Undo/Redo or compact **More**, audio health, Help, a quiet drag band, double-click maximize/restore, and full-height vector window controls.
- A bottom-right resize grip and generated 64×64 RGBA application icon.
- Bundled **Inter Variable** and **JetBrains Mono Variable** fonts with real weight axes and preserved OFL notices.
- Custom buttons, Record control, sliders, transport controls, tabs, toggles, notes, grids, faders, pan controls, meters, and window controls.

## Workspace and action hierarchy

- **Fixed chrome:** 48 px unified header, 64 px transport, and 24 px status bar. Secondary file actions move into **More** at compact widths. The transport and pinned Master use continuous segmented decks rather than competing cards; Play is neutral at rest and amber only while playing. Export is secondary to Play; Record has a persistent red identity and a compact icon-only form.
- **Persistent Arrange:** track headers and lanes share row geometry and vertical scroll. The ruler is frozen vertically and headers horizontally. Headers include live post-fader L/R meters with clip LEDs, and lanes carry matching track-color rails. Empty-drag marquee selection spans tracks, selected-note dragging moves the group with one undo checkpoint, and Delete removes the selection. Notes outside the 36–84 Arrange overview get explicit warning markers instead of appearing as ordinary clamped notes; clicking a marker reveals its real pitch in Piano Roll. Stronger bar/beat/subdivision tokens and defined note edges keep dense chords readable without changing their geometry.
- **Resizable editor dock:** **Piano Roll / Instrument / Mixer / MIDI / Agents** uses a padded segmented navigation control with a deep selection surface and explicit tab-to-panel ID scopes. **Ctrl/Cmd+1…5** switches panels, **Ctrl/Cmd+L** opens the instrument library. The splitter preserves a useful editor minimum, repeated track context is removed from the strip, and **Focus** expands the active editor to the full workspace. **Split view** restores Arrange. First launch defaults to a 400 px dock at wide size and 300 px at compact size, leaving more room for Arrange; the user's splitter position is preserved afterward.
- **Piano Roll:** frozen 72 px keys and 28 px ruler, 22 px rows, independent grid scrolling, a dedicated selection/navigation action bar, contextual note inspector, and velocity lane. **+ Note** remains visible in compact mode. Click/drag audition, pitch-change retriggering, double-click creation, right-edge/Alt-drag resize, box selection, group editing, exact timeline reveal, and gesture-level undo are preserved.
- **Dense-note behavior:** creation hit testing uses drawn geometry while move/resize uses expanded targets. Overlapping targets resolve by nearest drawn center with deterministic paint-order ties. At 45 px/beat and 1/64 snap, adjacent starts are only 2.8125 px apart and remain covered by regression tests.
- **Velocity:** simultaneous notes use separate onset-centered stems rather than overlapping duration bars. Hit testing chooses the nearest stem, unselected stems are quieter than primary notes, and the 0/50/100% scale stays in the frozen key gutter.
- **Instrument:** a 76 px identity banner makes the preset name the panel title, with its track, source badge, family, description, and preset actions in clear hierarchy. Labeled synthesis/Track Effects modules retain responsive one/two/three-column layout, units, reset affordances, and edited state. Oscillator and Envelope cards add live waveform and ADSR displays drawn from the actual parameters—not simulated audio analysis.
- **Mixer:** responsive track strips flex to fill small sessions and clamp/scroll for dense projects, with dB/pan readouts, M/S, effects, real post-fader L/R meters, peak hold, click-to-reset clip LEDs, and pinned Master. The renderer measures the actual track contribution; no placeholder meter animation is used. The UI-resized `ArcSwap<MeterBank>` grows with the project without allocating in the audio callback.
- **MIDI:** a padded, height-responsive panel keeps device, route, arm, quantize, and Record actions reachable at 1080×680. Numbered section bands clarify Input device → Input route → Record → How it works; wide docks center a bounded panel instead of leaving a right void, and changing dock panels resets the MIDI scroll position so the title is visible again.
- **Editing:** gesture-level undo, dirty state, shortcut isolation, arrow-key nudging, box-select/group editing, delete confirmation for nonempty tracks, and an in-app help window.

## Guided custom instrument studio

The factory catalog contains **24 presets** across subtractive, FM, physical-model, drum, and additive synthesis. The seven additions are **Analog Brass, Soft Flute, FM Marimba, FM Reed, Bass String, Additive Strings, and Music Box**. Every preset has a unique ID/label, valid parameters, and a finite non-silent DSP rendering test.

**Library → + New custom** now follows one focused workflow:

```text
Choose family + factory template
  → edit name and family-specific macros
  → Preview the unsaved candidate
  → Create & load, or Cancel back to the library
```

- Template changes reset sound parameters but preserve a user-edited name. Default names are unique and case-insensitive duplicates are avoided.
- Synth, FM, Pluck, Drums, and Additive pages expose relevant controls with units. Double-clicking a value restores the selected template's setting.
- **Preview** sends an owned `Instrument` through `LiveEvent::AuditionInstrument`. It renders the candidate through the selected track's mixer/effects without changing the project. A regression test makes the loaded track instrument silent and proves the candidate still sounds. Preview requires at least one track.
- **Create & load** inserts the preset and loads it into the selected track or a new track in one project transaction and one undo checkpoint. Native verification confirmed that one Ctrl+Z reverses the entire action.
- **Cancel** discards the draft and returns to the library. Opening the creator hides the library so two windows cannot compete for input.
- Save as, Update, Rename, and Delete retain stable project-local IDs and embedded track copies. Library-only Update/Rename explicitly leaves existing tracks unchanged, and track-based Update preserves the current library name rather than restoring an older embedded name.
- Factory inference uses actual instrument snapshots rather than name alone. The project format remains **v2**, with v1 compatibility.

Custom presets are project-local rather than a global asset manager with import/export. Press **Ctrl+S** to write them to the `.cadence` file.

## Physical MIDI and recording

The **MIDI** tab provides startup/Refresh enumeration, stable opaque port IDs, Connect/Disconnect, Omni or channel filter, selected-track arm, quantize/grid display, and Record take. The transport also exposes Record. Physical notes audition while paused; starting a take starts the transport.

```text
midir callback
  → bounded ArrayQueue<AudioInput>
  → CPAL render-segment input processing
  → 2,048 fixed gate slots + exact gate IDs → RenderEngine
  → bounded ArrayQueue<RecordEvent>
  → UI raw take → endpoint quantization → one Project checkpoint
  → ArcSwap project snapshot
```

- NoteOn velocity zero is NoteOff. Sustain CC64 defers release until pedal-up; repeated NoteOn retriggers the old gate; All Notes Off and All Sound Off release their channels.
- NoteOff uses the route captured at NoteOn, not the current selection. Physical gate IDs prevent same-pitch channels/retriggers from releasing the wrong voice; route changes release old gates and clear sustain. Computer-key releases likewise retain their original track/pitch.
- Raw start/end beats are captured at **audio-segment resolution**, not claimed as sample-accurate hardware timing. Start and end are quantized independently on commit using the Snap/quantize/loop range captured at Record start.
- The UI accumulates raw notes without mutating the project. A valid take is inserted into a cloned project and committed once; empty, stale, overflowed, or missing-track takes do not create an undo entry.
- Stop/Pause/Seek requests wait for the audio-side stopped event before moving the playhead, so held notes close at the old position. Audio position commits validate both position and epoch, preventing an older block from overwriting a concurrent Stop/Seek. The first loop wrap finalizes at loop end, advances the transport generation, and ends the take; a stale Record start is rejected rather than crossing into the next pass.
- Connection generations reject late packets from old devices. Input/record overflow triggers an explicit reset rather than silently dropping NoteOff events. Reset commands retry while a queue is full.
- Tempo, loop controls (including Arrange ruler handles), Undo/Redo, project replacement, track deletion, save, and the custom Close button are guarded during a take. A loop-handle drag rejected during recording stays inert until pointer release. Escape resets physical input without disconnecting the device.

Use **Refresh** after hot-plugging. Automatic hotplug notification, MIDI learn, count-in, punch in/out, loop overdub, Standard MIDI File import/export, and sample-accurate timestamp calibration remain future work.

## Coding-agent launcher

The **Agents** dock provides one-click launchers for **Antigravity, Codex, Claude Code, OpenCode, Cline, and Vibe**. It is deliberately separate from the song, undo stack, audio engine, and MIDI recording state.

```text
Agents tab
  → choose an existing workspace folder
  → fixed allowlisted command + explicit Launch click
  → background thread → new interactive terminal at that working directory
  → channel event → per-card status + status-bar message
```

- The only commands are `agy`, `codex`, `claude`, `opencode`, `cline`, and `vibe`. Official HTTPS documentation is available from every card.
- Detection runs each fixed `--version` command concurrently with a four-second deadline, independent 16 KiB stdout/stderr limits, and process-tree cleanup (Windows `taskkill /T/F`; Unix process groups). The UI never waits on a child process, and **Refresh** is disabled while a detection batch is active.
- Workspace paths are validated as existing directories and supplied through `Command::current_dir`; they are never interpolated into shell source. No arbitrary command field, credential storage, token handling, or automatic agent prompt exists. Malicious-workspace regression tests prove fake workspace/current-directory agent and terminal executables are rejected.
- Windows detection and launch use canonical absolute executable paths, including npm `.cmd` shims; bare command names are never resolved through the selected workspace. Launch uses `cmd.exe start` with a nested `cmd.exe /K`, keeping the new terminal open after the CLI exits. Linux resolves both the agent and each terminal emulator to canonical absolute paths with the same workspace/current-directory exclusions. macOS disables **Launch** and shows the manual command rather than claiming automatic launching.
- **Terminal opened** reports only that the terminal process spawned. It does not claim that the agent is authenticated, connected, or ready. Sign-in and API keys remain in the agent itself.
- Project save/undo/redo, transport, note deletion/nudging, and audition presses are disabled on the Agents tab. Escape and NoteOff releases remain active so external-tool work cannot edit the song or leave a stuck voice.
- Every card and the scroll area has a stable ID scope. Cards use three columns at wide widths, two at compact widths, and scrolling keeps every Launch/Docs action reachable.

## Runtime issues found and fixed

Earlier window captures exposed duplicate egui IDs, collapsed rows, bottom-aligned editors, dead space, and over-wide mixer strips. The implementation retains these root-cause fixes:

1. Unique `ScrollArea` ID salts and stable scopes for repeated regions; ID-clash warnings remain enabled.
2. Full-height regions use `horizontal_top` or explicit layouts, not egui 0.37 `horizontal` with its 24 px initial height.
3. Rulers shrink on their disabled axis; fixed regions consume their full allocated geometry.
4. Mixer labels and strip widths are bounded.
5. Piano Roll opens near the track's notes and supports exact one-shot reveal; explicit reveals pause **Roll follow** so the next playing frame cannot scroll away.
6. The Piano Roll action bar uses separate bounded copy/control regions; an earlier nested right-to-left layout hid its selection count and gesture hint in the native capture.
7. Active Record uses a dark warning tint and bright text; the first native active-state capture exposed insufficient contrast from an inverted color mix.
8. Off-range Arrange notes, dense short-note creation, chord velocity stems, and compact editor minimums have explicit geometry and regression coverage.
9. Mixer strip widths reserve the scrollbar/gutter so compact sessions do not clip the last strip; MIDI scroll resets on panel changes, and all modal windows share the same non-collapsible frame.

## Verification performed

Final source checks:

- `cargo fmt --all -- --check` — clean.
- `cargo check --workspace` — clean.
- `cargo test --workspace` — **109 passed, 0 failed** (81 app, 8 core, 20 DSP).
- `cargo clippy --workspace --all-targets -- -D warnings` — clean.
- `cargo build -p cadence-app` — successful; the final binary was relaunched for native captures.

Native Windows verification at **1440×900** and **1080×680** included:

- Wide/compact Arrange, Piano Roll, Instrument, and Mixer captures with no egui ID-clash warnings in the process log. The unified 48 px header, segmented transport decks, 40 px five-tab strip, instrument identity banner, live waveform/ADSR previews, compact scrolling, and responsive mixer strips/pinned Master were inspected natively at 1440×900 and 1080×680.
- The full-app refresh adds live Arrange-header and Mixer L/R meters, stronger grid/note edges, shared modal frames, and keyboard dock/library navigation. Compact 1080×680 Mixer captures verify all four demo strips fit beside Master with the scrollbar reserve; dense projects retain horizontal scrolling.
- All six agent cards reported the correct installed versions (Antigravity 1.5.31, Codex 0.177.1, Claude Code 2.1.296, OpenCode 2.5.1, Cline 3.0.77, Vibe 3.2.9). Scrolling reached every card action.
- Delete and Space on Agents preserved the selected Piano Roll note and the `01.01.000` playhead. A real Codex launch from a workspace containing a fake `codex.cmd` opened the trusted npm Codex terminal and changed the card to **Terminal opened**; the fake script’s marker was absent. The test terminal/process tree was closed without issuing a prompt.
- Piano Roll note selection and paused audition through the master meter; compact inspector units, selection count, Clear/Delete, frozen velocity scale, and separate chord stems.
- Previous Arrange/Piano Roll marquee, group move/delete/undo, exact note reveal, zoom/grid alignment, and compact menu checks remain covered by the current source and geometry tests.
- Library search/filter and the expanded catalog; guided creator Preview with meter response and stopped transport; Create & load; one-step Undo; Cancel returning to the library; and FM template/macro switching at compact size.
- A physical **MPK mini Plus** was found at startup and connected successfully. Empty-take Record start/stop kept transport playing after Stop, produced the correct active contrast, and committed no notes. A separate loop-boundary empty take ended with the correct no-valid-notes status.
- The final transport build completed four native Play/Stop cycles at 1440×900. Every Stop returned to `01.01.000`; the process log contained no egui ID-clash warnings.
- No performed-note hardware capture is claimed. Synthetic tests cover packet parsing, raw start/end timestamps, exact gates, retrigger/sustain/panic behavior, route reroutes, stale generations, sequence gaps, loop boundaries, stale Record/loop ordering, transport races, quantization, and atomic project insertion.

| View | Capture |
|---|---|
| Wide Arrange + Piano Roll | [cadence-wide.png](cadence-wide.png) |
| Compact 1080×680 window | [cadence-compact.png](cadence-compact.png) |
| Instrument modules | [cadence-instrument.png](cadence-instrument.png) |
| Mixer and pinned Master | [cadence-mixer.png](cadence-mixer.png) |
| Factory/custom instrument library | [cadence-library.png](cadence-library.png) |
| Guided custom creator (FM, compact) | [cadence-creator.png](cadence-creator.png) |
| MIDI panel with connected MPK mini Plus | [cadence-midi.png](cadence-midi.png) |
| Compact MIDI panel | [cadence-midi-compact.png](cadence-midi-compact.png) |
| Six coding-agent launchers | [cadence-agents.png](cadence-agents.png) |

## Remaining gaps

These are smoke tests, not a full AT-01–AT-13 acceptance matrix or subjective listening QA. Export/delete dialogs and every shortcut were not retested in this round. Actual performed-note MIDI capture, unplug/reconnect behavior, exclusive-device contention, latency, and long-duration hardware soak tests still require a physical performance matrix. Only the shared Windows terminal-launch path was exercised with Codex; the other five agents were version-detected but not launched. Linux launching was not runtime-verified, and macOS disables automatic launching in favor of the displayed manual command.

MIDI timing is audio-segment resolution, not sample-accurate. Hotplugging requires Refresh, one input device is supported, and advanced recording/MIDI-file workflows remain on the roadmap. Creator preview requires a track. Factory browser candidates do not yet have the same dry preview as the custom draft. Custom presets remain project-local.

Focus mode temporarily removes the Arrange overview. Arrange has no follow-playhead mode; **Roll follow** is explicitly Piano-Roll-only. There is no right-click context menu, light theme, or global preset import/export. Visible Delete and keyboard alternatives remain available. The scheduler/voice allocator real-time limits are documented in [ARCHITECTURE.md](ARCHITECTURE.md).
