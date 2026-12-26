# Cadence Studio — DAW UX audit

> **Historical audit:** this review drove the redesign, but its line references and concurrent-source notice describe an earlier snapshot. The implemented workspace and final runtime verification are documented in [DESIGN.md](DESIGN.md).

## 1. Executive assessment

**Verdict: this is a working prototype with a generic admin-dashboard shell, not yet a professional DAW interface.** The main problem is not the dark color palette. It is the workspace model: Arrange, Piano Roll, Instrument, and Mixer are mutually exclusive tabs; track headers are detached from the arrangement; rulers and piano keys scroll away; and the transport, project actions, and status messages compete for the same chrome.

The README calls v0.1 a “working DAW foundation”; the interface should reflect that scope by behaving like a musical workspace rather than a settings application. A professional result needs a persistent time/track context, direct manipulation with predictable hit targets, readable mixer metering, and keyboard behavior that does not conflict with note audition.

This is a **static, read-only source review** of `crates/cadence-app/src/app.rs`, `theme.rs`, `main.rs`, and `README.md`. No runtime UI, audio-device, or export test was run for this audit; the acceptance tests below are proposed checks for the actual egui application. Line references describe the reviewed source.

> **Concurrent-source notice:** the initial read found a 45-line `theme.rs`; during final verification it had changed externally to a 235-line, 10,190-byte graphite/amber theme. The 1,414-line `app.rs`, 28-line `main.rs`, and 118-line `README.md` retained their original sizes, but `app.rs` still imports `ACCENT_SECOND`, `PANEL_ALT`, and `theme::BACKGROUND`, which are absent from the newer theme. The final tree was therefore a mixed, not-yet-integrated snapshot. This audit preserves the findings from the original app/theme snapshot and adds a newer-theme addendum in P1-10; revalidate line references and rendered colors after the concurrent work settles. This subagent made no source edits and did not revert the external change.

### Non-negotiable preservation constraint

Do not “simplify” the product by removing existing functionality. In particular, retain an accessible path for:

- New/Open/Save, WAV export, undo/redo, project naming, and audio-device status.
- Track creation/deletion/renaming, track colors, mute/solo, and volume.
- Arrangement note-lane addition/selection/deletion, ruler seeking, loop range, and zoom.
- Piano-roll addition, move, right-edge resize, right-click/Delete removal, velocity editing, every existing snap value, octave controls, and live computer-keyboard audition.
- Every preset in `InstrumentPreset::ALL`, every exposed instrument parameter, and track drive/delay/reverb controls.
- Mixer volume, pan, mute/solo, effects, master volume, limiter, meter, and every export sample-rate/tail option.

Moving, docking, relabeling, or adding a control is acceptable; deleting a capability is not. Use standard DAW conventions—transport, bar/beat ruler, track headers, piano keys, faders, and meters—with original egui-drawn icons and an original visual treatment. Do not copy proprietary icons, images, or other assets.

## 2. Prioritized findings

Priority meaning: **P0** blocks or misleads a basic DAW workflow; **P1** causes substantial editing, readability, or accessibility friction; **P2** is consistency and feedback work that should follow the structural fixes.

### P0-1 — The tabbed center destroys musical context

**Evidence:** `app.rs:26-32` defines four exclusive tabs; `show_center` at `app.rs:616-636` renders only one. Changing tabs also clears `note_drag` at line 626.

**Problem:** A user cannot watch the arrangement while editing notes, see the selected instrument while mixing, or keep the mixer visible while auditioning a part. The selected track is primarily represented by a small dot in a separate panel, so the editor can feel disconnected from the music. This is the largest information-architecture problem.

**Required direction:** Make Arrange the persistent main workspace. Put Piano Roll in a resizable bottom dock or focused editor with a visible arrangement overview; make Instrument a selected-track inspector; make Mixer a full-width dock or focused view with a clear route back. At wide sizes, show Arrange + Piano Roll + Instrument together. If tabs remain at compact sizes, they must switch only the contextual editor—not erase all musical context—and must preserve selection, scroll, drag, and undo state.

### P0-2 — Track headers and arrangement lanes are not aligned

**Evidence:** the track list is an independent vertical `ScrollArea` (`app.rs:536-603`), while arrangement lanes use fixed `ARRANGE_LANE_H = 72` (`app.rs:19-20`, `652-705`) inside a separate two-axis `ScrollArea` (`668-671`). Track cards contain variable-height text fields, labels, and sliders (`558-597`).

**Problem:** There is no shared row geometry or vertical scroll offset. A header can describe a different lane after scrolling, and the arrangement ruler scrolls out of view vertically. Selecting only the colored `●` (`561-567`) gives a tiny target and does not select the whole row. This violates a basic DAW spatial convention.

**Required direction:** Use one track-row model for both views: 72 px rows at wide sizes, 64 px compact rows, 8 px internal vertical padding, a 4 px color strip, and the same row order everywhere. Keep the header column fixed during horizontal grid scrolling and synchronize vertical scrolling between headers and lanes. Keep the ruler fixed during vertical scrolling. Select the entire header row and highlight the corresponding lane; retain the existing name, instrument, M/S, volume, color, add, and delete functions.

### P0-3 — Piano-roll references scroll away and short-note hit testing is ambiguous

**Evidence:** the piano roll allocates one canvas containing keys, ruler, and grid (`app.rs:879-888`), then scrolls both axes (`885-888`). The key column is 64 px and the ruler 24 px (`21-24`). Notes have a minimum drawn width of 4 px (`1370-1379`), while `roll_hit` treats the last 7 px as the resize zone (`1382-1388`).

**Problem:** Horizontal scrolling can hide the piano keys; vertical scrolling can hide the ruler. The full canvas is 906 px tall before the app’s transport, status, and toolbars, so the minimum 1080×680 window shows only a fraction of the 49 rows. A note narrower than 7 px is entirely a resize target, making move versus resize unpredictable. There is no cursor or handle feedback to explain the mode.

**Required direction:** Separate fixed references from the scrolling grid: 72 px key column, 28 px ruler, and a grid that scrolls independently. Use 20 px rows by default and 16 px only as a compact option. Preserve true musical note geometry for drawing, but use a separate hit rectangle expanded to at least 24×20 px; use an explicit edge handle/cursor and an alternative resize gesture for very short notes rather than letting the whole note become a resize zone. Keep double-click add, drag move, right-edge resize, right-click/Delete removal, snapping, and octave controls.

### P0-4 — Shortcut handling can conflict with live notes and text editing

**Evidence:** `handle_shortcuts` returns whenever `egui_wants_keyboard_input()` is true (`app.rs:322-325`), then unconditionally calls `handle_live_keys` at line 363. `KEY_MAP` includes Z, S, Y, and other shortcut keys (`366-389`) without checking command/Ctrl/Alt modifiers. The README promises Ctrl/Cmd+S/Z/Y (`README.md:43-47`).

**Problem:** A command shortcut can also produce a live note, and Save/Undo/Redo can be suppressed while a text field wants keyboard input. The current early return is appropriate for unmodified Space in a text field, but it is too broad for global file/edit commands. Custom painted canvases also have no visible keyboard-focus model or keyboard alternative for note navigation.

**Required direction:** Separate global commands, text-editing commands, and unmodified audition input. Handle Save/Undo/Redo deliberately when text is focused; suppress audition whenever a command/Ctrl/Alt modifier is held or a shortcut was consumed; retain the text-field guard for Space and note keys. Make the canvas focusable, show a 2 px focus ring, and add arrow-key note navigation/nudging plus an accessible context-menu alternative to right-click. Preserve every documented shortcut and the existing chromatic/diatonic key map.

### P1-5 — Transport hierarchy is overloaded and changes height

**Evidence:** `show_transport` uses two `horizontal_wrapped` rows (`app.rs:437-533`). The first mixes brand, Play/Pause, Stop, tempo, position, loop, master volume, and meter; the second mixes file actions, undo/redo, project name, export state, and device status. Play/Pause changes text width (`441-447`), and the master slider hides its value while the meter is a 90 px horizontal `ProgressBar` (`487-488`).

**Problem:** Wrapping makes the top panel height dependent on width and content. File management looks as important as playing music, the primary transport action is not visually dominant, and long status/device text can cause another wrap. Raw `L`/`R` loop numbers and a fixed four-beat position calculation do not explain their musical units. A single horizontal progress bar is not a useful professional master meter.

**Required direction:** Use a fixed 32 px project/menu bar plus a fixed 56 px transport bar; never use wrapping to resolve insufficient width. At 1080 px, move secondary actions into a labeled overflow menu rather than changing transport height. Use a fixed 72×32 px Play/Pause button, 40×32 px Stop, 132×32 px monospace position display, 96×32 px tempo control, 64×32 px Loop toggle, 88×32 px loop-start/end controls, and a 120×32 px master control with a compact meter. Keep New/Open/Save/Export/Undo/Redo and device status reachable. Show bar/beat/tick and time-signature context, label loop points in bar/beat form with exact beat values available on hover/edit, and give the master meter a dB scale, peak/clip indication, and a corresponding readable mixer meter.

### P1-6 — Arrangement editing hides its pitch and time model

**Evidence:** arrangement interaction is limited to double-click add, right-click delete, selection, and ruler click (`app.rs:747-805`). `arrange_note_rect` maps pitches into a 52 px vertical range and clamps outside values (`1338-1345`); `arrange_pitch_at` similarly produces only the clamped range (`1364-1367`). Notes are 10 px high with a 4 px minimum width. The loop fill is white alpha 7 (`682`), and the grid has only beat/bar lines (`684-703`).

**Problem:** The user cannot predict what pitch a double-click will create, and notes outside the invisible range collapse onto the same edges. There is no visible snap subdivision, pitch guide, note detail, ruler drag/scrub, loop handle, or playhead-follow control. Arrangement note editing is therefore harder than the piano roll without being a useful overview.

**Required direction:** Keep the existing note-lane capability, but make its representation explicit: label the pitch range, draw useful pitch guides, show note name/start/duration/velocity on hover or in a selection inspector, and expose the active snap grid. Add direct move/resize using the same edit-transaction model as Piano Roll, ruler click-and-drag seeking, draggable loop boundaries, and an optional follow-playhead mode. Use a visible loop fill plus 2 px boundary lines. Do not replace note lanes with a clip-only metaphor or remove the existing gestures.

### P1-7 — Piano-roll workflow is a toolbar plus a canvas, not an editing environment

**Evidence:** the toolbar wraps many snap/octave/zoom controls (`app.rs:813-844`); velocity appears only as a slider for one selected note (`845-860`); instructions are a small muted line (`861-867`). The grid paints beat lines but not the selected snap division (`891-975`). Key labels are 10 px and note labels 9 px (`907-918`, `966-973`). The condition at line 907 is effectively always true because `ROLL_ROW_H` is fixed at 18.

**Problem:** The editor does not name the selected track/instrument in its own header, hides velocity unless a note is selected, gives no visible snap-grid feedback, and does not ensure a selected note remains visible after track/octave changes. Painted keys look interactive but have no key-audition or pressed-state behavior. Small labels and white text over arbitrary track colors reduce legibility.

**Required direction:** Add a persistent 36 px editor header: `track name · instrument · snap · roll octave · key octave · zoom`, with a labeled overflow menu at narrow widths. Add a 56 px velocity lane and a selection inspector showing pitch, start, duration, and velocity; retain the existing velocity slider as an alternative, not a replacement. Draw snap subdivisions with distinct bar/beat/subdivision roles. Scroll selected notes into view or show an off-screen indicator. Make keys clickable for audition with pressed feedback and optional computer-key labels. Add arrow nudge/duplicate/copy-paste as additive power-user features; do not remove any current mouse gesture.

### P1-8 — The instrument rack is a long settings form

**Evidence:** `show_instrument` places all parameters in one vertical scroll with two collapsing sections (`app.rs:1097-1174`). A synth exposes 14 sliders in one list (`1127-1139`), and `param_slider` is a default full-width slider (`1298-1309`). Changes are checkpointed after the whole UI update (`1176-1180`).

**Problem:** There is no signal-flow grouping, no quick way to compare related parameters, no clear modified-preset state, and no visible reset/default action. Primary controls can be hidden behind collapsing headers. During a slider drag, the comparison/checkpoint pattern can create many undo entries for one gesture. At 680 px height, the user spends most of the time scrolling rather than shaping sound.

**Required direction:** Keep every parameter and preset, but group them into labeled modules: Oscillator, Filter, ADSR, Unison/Stereo, Output, and Track Effects (Drive → Delay → Reverb). Use 12 px panel padding, 12 px section gaps, 8 px control gaps, 28–32 px control heights, and two columns when at least 640 px is available; use one column with sticky module navigation below that. Show units (`ms`/`s`, `Hz`/`kHz`, cents, voices, `%`), numeric editing, double-click reset, and an “edited” indicator. Open primary modules by default and keep the preset/track header sticky. Commit one undo transaction per drag or discrete change.

### P1-9 — Mixer strips lack DAW readability and the master is not persistent

**Evidence:** `show_mixer` uses only horizontal scrolling (`app.rs:1184-1254`). Track groups contain a vertical volume slider, pan, M/S, delay, and reverb (`1195-1211`); the master group is appended after all tracks (`1228-1252`). The mixer’s master meter is a 120 px horizontal `ProgressBar` (`1239-1242`), and the transport repeats the same single-value meter at 90 px (`487-488`). Export sample-rate controls are placed below the mixer (`1255-1269`). README describes mixer drive (`README.md:30`), but drive is exposed under Instrument → Track effects (`app.rs:1167-1173`), not in this mixer view.

**Problem:** With several tracks, Master scrolls off-screen. There are no per-track meters, no stereo master meter, no dB scale, no clip/peak state, and no clear pan center/L/R labeling. Linear 0–1.5 volume values are not meaningful to a mixing user. A horizontal-only scroll can also clip tall strips at short heights. Export settings are unrelated to the mixer’s task.

**Required direction:** Use 104 px track strips with 8 px gaps, a 36 px header, 160 px compact/200 px wide faders, 12 px vertical meter(s), and a pinned 120 px Master strip. Show dB values using `20*log10(gain)` with 1.0 = 0 dB and 0 = −∞, and use marks appropriate to the existing 0–1.5 range (for example +3, 0, −6, −12, −24, and −48 dB); add +6 only if the audio range is deliberately extended. Show pan as L/R/center with a center detent. Keep M/S, volume, pan, drive, delay, reverb, master volume, limiter, and meter accessible, and synchronize M/S with the track panel. Add per-track level meters and stereo master peak/RMS/clip indication if the audio engine can supply them; do not fake stereo data. Move export sample rate/tail settings into the Export WAV dialog or popover while preserving the setting and workflow. Allow vertical scrolling or responsive fader heights at 680 px.

### P1-10 — The visual system does not protect hierarchy or accessibility

**Evidence (initial theme snapshot):** `theme.rs:21` set `visuals.override_text_color = Some(TEXT)`; lines 26-35 assigned the same dark visuals and spacing to both Dark and Light themes. The app uses 9–11 px canvas labels, small muted metadata, a color-only track selector, velocity-dependent gamma multiplication (`app.rs:723-727`, `956-973`), and white selection/note strokes over variable track colors.

**Evidence (concurrent newer theme):** the replacement theme sets `override_text_color = None` (`theme.rs:127`), which removes that particular problem, but still assigns identical visuals to Dark and Light (`173-174`). It configures `interact_size` as 36×22 px (`182`), `TextStyle::Small` as 11 px (`203`), and `section_text` as 10.5 px `FAINT` (`221-226`). `FAINT = #666E7F` (`41`) measures only **3.00–3.72:1** on the new app/panel/raised/inset surfaces, below 4.5:1 for those small labels.

**Problem:** In the initial snapshot, a global text override was not a semantic color-role system and made the intended muted/warning/track-color hierarchy fragile. Configuring Light with the same dark visuals is not a real light theme in either snapshot. Color is doing too much work for selection and velocity, and small text is difficult at the minimum window size. In the initial palette, essential grid/loop graphics were extremely faint: calculated from the source RGB values, white-alpha overlays over `BACKGROUND` were approximately **1.06:1 at alpha 7, 1.11:1 at 12, 1.15:1 at 15, 1.34:1 at 28, and 1.38:1 at 30**. These correspond to the loop/grid treatments around `app.rs:682`, `691`, and `922-940`, far below 3:1 for essential graphical indicators. Initial `MUTED` was about 5.25–6.19:1 on its three dark surfaces, so the answer is not simply to brighten all text. The newer theme improves text-role handling but leaves faint micro-labels, small interaction heights, and the app’s structural problems unresolved.

**Required direction:** First reconcile the concurrent app/theme constant mismatch, then measure the integrated UI rather than assuming either palette is final. Keep the newer theme’s removal of the global override; define explicit semantic roles in either version. Use at least 13 px body text, 12 px secondary text, and 11 px only for nonessential metadata; use 12 px ruler labels and 11–12 px note labels. Raise faint informational text to at least 4.5:1 or restrict it to decorative use, and use 28–32 px control heights rather than the newer 22 px interaction height. Require 4.5:1 for normal text, 3:1 for large text, and 3:1 for essential focus/selection/playhead/loop/bar-boundary graphics. Derive note-label foreground from actual fill luminance. Pair every color state with shape, text, icon, or stroke; retain track colors as identifiers rather than the sole selection/velocity cue. Provide a visible 2 px keyboard focus ring and tooltips/accessible names. If Light theme is unsupported, do not claim to configure it; otherwise give it separate tokens.

### P1-11 — 1080×680 is a minimum window size, not a responsive design

**Evidence:** `main.rs:16-17` sets a 1440×900 default and 1080×680 minimum, but the app has no corresponding layout breakpoints. Fixed canvas constants (`app.rs:19-24`), a 260 px default/210 px minimum left panel (`1282-1285`), wrapped transport rows, non-wrapping status (`605-613`), and horizontal-only mixer scrolling determine the result opportunistically.

**Problem:** At the stated minimum, chrome can consume the space needed for editing, the status line can crowd out its own help, the mixer master can be off-screen, and the piano roll shows too few rows. Long project names, track names, and export errors make this worse. There is no defined behavior for display scaling or for preserving state across resizes.

**Required direction:** Implement explicit wide/compact layouts and test the actual egui logical viewport at 1080×680, not just the OS window’s physical pixels. Use overflow menus and focus mode instead of uncontrolled wrapping; keep primary controls reachable and references frozen. Define minimum pane sizes and a user-adjustable split, and preserve selection, scroll, transport, and undo state across resize. Test long content and 100%/150% display scaling where supported.

### P1-12 — Edit feedback and undo transactions are inconsistent

**Evidence:** instrument and mixer code call `checkpoint()` after detecting cloned-value changes (`app.rs:1176-1180`, `1213-1249`), which can produce one checkpoint per changed frame during a drag. In contrast, track name/M/S/volume (`569-594`), transport tempo/loop/master (`454-488`), and selected-note velocity (`849-858`) mutate project state without a checkpoint. README claims undo/redo for “note and parameter edits” (`README.md:35`).

**Problem:** One drag can flood undo history while another parameter edit cannot be undone at all. This makes the UI feel unreliable even when the audio engine is correct. There is also no clear dirty/save state or gesture-level feedback.

**Required direction:** Introduce a shared edit-transaction helper: checkpoint once on drag/start or discrete commit, update live values during the gesture, and finish once on drag/end or focus commit. Apply it to notes, velocity, instrument parameters, mixer parameters, transport/project parameters, and track edits; do not checkpoint live audition itself. Show a dirty indicator and a concise undoable-action status. Preserve the existing 80-entry history limit unless intentionally changing that behavior.

### P2-13 — Status, help, destructive actions, and documentation need a common contract

**Evidence:** `show_status` puts an arbitrarily long status and right-aligned hints in one non-wrapping horizontal row (`app.rs:605-613`). The only persistent shortcut help is one line; the fuller table exists only in README (`README.md:39-59`). Track deletion is a small immediate `×` (`app.rs:572-574`) with no confirmation or deletion-specific undo feedback; the generic Undo button is easy to miss. README’s mixer/drive and undo descriptions do not match the actual view/transaction behavior noted above.

**Problem:** Long export paths/errors can displace help; users must leave the app to discover gestures; destructive track deletion has no confirmation or deletion-specific undo feedback; documentation can promise behavior the UI does not deliver.

**Required direction:** Use a 24 px status bar with a flexible, ellipsized message area, a fixed help/action area, and a click-to-expand details view. Add a `?` shortcut/reference popover containing the README controls and canvas gestures, plus tooltips on icon-only controls. For track deletion, require confirmation when the track contains notes or provide a prominent undo toast; retain note deletion with undo. Update README only after the UI behavior is changed, and never resolve a mismatch by deleting the underlying feature.

### Recommended implementation order

1. Fix shortcut isolation and edit transactions; establish shared selection/time/edit state.
2. Build the persistent shell and shared track/arrange geometry; freeze rulers and piano keys.
3. Repair piano-roll hit testing and arrangement direct manipulation.
4. Rebuild transport, instrument modules, and mixer strips around the token set below.
5. Apply compact layouts, accessibility checks, help/status improvements, and the full regression suite.

## 3. Concrete target layout

The target uses conventional DAW relationships without copying any proprietary asset. Arrange and Piano Roll share the same transport, playhead, loop, selection, and default pixels-per-beat scale. A per-view zoom control may be added later, but any unlinking must be explicit.

### Shell and responsive budget

| Region | Wide: at least 1280×800 (default 1440×900) | Compact: 1080×680 | Required behavior |
|---|---|---|---|
| Project/menu bar | 32 px high; New/Open/Save/Export/Undo/Redo, project name, help | Same height; labeled overflow for secondary actions | No wrapping; all existing actions remain reachable |
| Transport | 56 px high; fixed-size controls and grouped loop/master sections | Same height; compact labels/overflow, never a taller wrapped panel | Space, Play/Pause, Stop, seek, tempo, loop, master, and meter remain available |
| Tracks + Arrange | 240 px resizable header column (208–320); flexible Arrange; 72 px rows | 224 px header column (208–280); 64 px rows; Arrange remains the default main view | Shared row order/y-offset; fixed headers horizontally; fixed ruler vertically |
| Piano Roll | Resizable bottom dock, 280 px starting height, or focused center editor | Focused editor gets 448 px; retain a 120 px Arrange overview and a visible Back to Arrange action | 72 px frozen keys, 28 px frozen ruler, 20 px rows, 56 px velocity lane |
| Instrument | 320 px selected-track inspector on the right; Arrange remains visible | Full-width dock or focused pane; two modules per row when width permits, otherwise one with module navigation | Sticky track/preset header; every current parameter/effect remains editable |
| Mixer | Full-width bottom dock or focused view; track strips scroll, Master pinned | Same interaction; compact fader height and horizontal strip scrolling | At least five complete track strips plus Master in the 1080 px mixer viewport; no vertical clipping |
| Status/help | 24 px high | 24 px high; message ellipsis and expandable details | Long errors/paths never push transport or editing controls off-screen |

At 1080×680, the fixed 32 px project bar + 56 px transport + 24 px status bar leave **568 px** for the workspace. A useful starting split is **368 px Arrange + 200 px contextual dock**. When Piano Roll is selected, use **120 px Arrange overview + 448 px editor**; Instrument or Mixer may use the full 568 px focused pane with a visible route back. These are starting constraints, not permission to clip content: provide resizable panes with minimums of 240 px for a full Arrange view, 200 px for a secondary dock, and 320 px for a full editor. The 120 px compact Arrange overview is explicitly a navigation overview, not a full editing view; switch to focus mode when a full Arrange view and full editor cannot both meet their minimums.

### Region-specific construction

- **Transport:** 8 px horizontal padding, 8 px item gaps, 16 px group gaps, and 1 px group separators. Use fixed 72×32 Play/Pause, 40×32 Stop, 132×32 position, 96×32 tempo, 64×32 Loop, 88×32 loop endpoints, and 120×32 master controls; a compact meter may be 16×32. Put the brand in the project bar, not in the middle of the transport. Use original play/pause/stop/loop icons plus text/tooltips; fixed bounds prevent layout shift.
- **Tracks/Arrange:** header padding 8 px; color strip 4 px; row title 13 px semibold, instrument metadata 12 px; M/S buttons 28×28 with 4 px gap; volume control at least 96 px wide with a numeric dB readout. Arrange toolbar 32 px, ruler 28 px, lane rows exactly matching headers. Keep loop/playhead visible with 2 px lines and a small ruler handle; follow-playhead is an explicit toggle.
- **Piano Roll:** editor header 36 px; key column 72 px; ruler 28 px; row height 20 px (16 px compact only); note inset 2 px vertically; velocity lane 56 px. Freeze keys and ruler while only the note grid scrolls. Show bar numbers, beat lines, and the active snap subdivision; show selected-note details adjacent to the velocity lane. Keys need hover, pressed, and audition states.
- **Instrument:** sticky 48 px track/preset header; 12 px padding and section gaps; module cards with 4 px control radius rather than deeply nested groups. Two columns require at least 640 px content width; each column should be at least 280 px. Use labeled numeric controls with units and a reset affordance. Effects remain visible as an ordered Drive → Delay → Reverb chain.
- **Mixer:** 104 px strip width, 8 px strip gap, 36 px strip header, 160 px compact/200 px wide fader, 12 px meter width, and 120 px pinned Master. Put track color in a 4 px top strip and also retain the track name; never rely on color alone. Place export format/sample-rate/tail controls in the Export WAV popover, not below the mixer.

## 4. Compact design-token proposal

The values below are a **target proposal derived from the initial dark snapshot**, not a claim that either the initial or concurrently changed theme already uses them. Replace ad hoc alpha values and default egui styling with named roles, then measure the integrated result. Values are starting tokens for egui logical pixels, not a requirement to change the DSP or project model.

### Color roles

| Token | Proposed value | Use |
|---|---|---|
| `bg.app` | `#0E121B` | Main canvas/window background (initial snapshot) |
| `bg.panel` | `#161B27` | Panels and headers (initial snapshot) |
| `bg.raised` | `#1C2230` | Raised modules/alternate lanes (initial snapshot) |
| `bg.inset` | `#090C12` | Grid wells, text inputs, meter wells (initial-snapshot extreme color) |
| `text.primary` | `#E0E6F0` | Primary labels and values (initial snapshot) |
| `text.secondary` | `#8995A9` | Secondary metadata at 12 px or larger (initial snapshot) |
| `text.disabled` | `#7C899D` | Disabled/nonessential text only; never essential instructions |
| `accent` | `#65D6C4` | Active transport, selection stroke, loop boundary (initial snapshot) |
| `playhead` / `focus` | `#8EA7FF` | Playhead and keyboard focus (initial-snapshot accent second) |
| `warning` | `#F2A65A` | Audio/offline and nonfatal warnings (initial snapshot) |
| `danger` | `#FF7B72` | Delete, clipping, and destructive confirmation |
| `selection.fill` | `#2D5C64` | Selected row/note fill (initial snapshot); primary text on it is about 5.92:1 |
| `selection.stroke` | `#65D6C4` | 2 px selected/focused outline |
| `grid.bar` | `#667892` | 1 px essential bar lines; about 3.53–4.16:1 on existing dark surfaces |
| `grid.beat` | `#465466` | 1 px secondary beat lines; do not use as the only bar cue |
| `grid.subdivision` | `#2A3542` | Low-emphasis snap subdivisions; pair with a visible snap label |
| `loop.fill` | `#65D6C4` at 10% opacity | Loop region fill, always accompanied by a 2 px `accent` boundary |
| `track.color` | Existing packed track RGB | 4 px identifier strip and note fill; derive a contrasting foreground, never assume white |
| `meter.ok` / `meter.warn` / `meter.clip` | `accent` / `warning` / `danger` | Meter zones plus numeric dB and a clip latch; never color alone |

Do not apply `gamma_multiply` to text or use velocity as the only brightness cue. For each track color, choose `#090C12` or `#FFFFFF` for note labels based on measured contrast, and expose velocity numerically/in the velocity lane.

### Typography, spacing, and sizing roles

| Token | Value | Use |
|---|---|---|
| `type.body` | 13 px / 18 px line height | Normal controls and track names |
| `type.secondary` | 12 px / 16 px | Instrument names, helper text, units |
| `type.micro` | 11 px / 14 px | Nonessential metadata only; not primary instructions |
| `type.numeric` | 13 px monospace | Position, dB, tempo, note values; align digits |
| `type.section` | 16 px / 22 px semibold | Panel/module titles |
| `type.app` | 18 px / 24 px semibold | Project/app title; avoid an oversized brand consuming transport space |
| `space.inline` | 8 px; compact 4 px | Related controls |
| `space.section` | 12 px; wide 16 px | Modules and major groups |
| `space.panel` | 12 px; compact 8 px | Panel padding |
| `control.height` | 32 px; compact 28 px | Buttons, drag values, combo boxes |
| `control.icon` | 32×32 px default | Icon buttons; 24×24 only in dense strips with a larger hit area |
| `transport.height` | 56 px | Fixed primary transport |
| `projectbar.height` / `status.height` | 32 px / 24 px | Fixed shell chrome |
| `track.header.width` | 240 px wide / 224 px compact | Resizable within the ranges in the layout table |
| `track.row.height` | 72 px wide / 64 px compact | Shared by headers and arrangement |
| `ruler.height` | 28 px | Arrange and Piano Roll |
| `roll.key.width` / `roll.row.height` | 72 px / 20 px (16 px compact) | Frozen keys and note rows |
| `velocity.height` | 56 px | Piano-roll velocity lane |
| `mixer.strip.width` | 104 px; Master 120 px | Readable fader/meter strips |
| `meter.width` | 12 px per channel | Vertical level meters |
| `radius.control` / `radius.panel` | 4 px / 6 px | Restrained egui styling |
| `focus.ring` | 2 px `playhead`, 2 px offset | Visible keyboard focus on every interactive region |

Use 1 px separators and whitespace for hierarchy instead of nesting a rounded `ui.group` around every track and every mixer control. Keep the existing 33 ms repaint request for smooth playhead/meter updates, but make follow-playhead optional and avoid animating layout changes.

## 5. Acceptance tests

Run these against the actual egui UI using `cargo run --release -p cadence-app`, with a working audio device for audition/meter checks and a separate audio-offline pass. Record the egui logical viewport, not only the physical monitor resolution. Automated tests can supplement these checks but should not replace visual and interaction checks.

| ID | Procedure | Pass criteria |
|---|---|---|
| **AT-01 — Existing DAW smoke test** | Open the demo; play/pause with Space and the button; Stop and Home; add/rename/delete a track; add/move/resize/delete notes; change snap/octave/velocity; audition keys; save/load; export WAV. | Every capability listed in the preservation constraint still works. The four-track demo remains playable, note data survives save/load, and export still offers 44.1/48/88.2/96 kHz, 24-bit stereo, and the 2.5 s tail. No feature is removed to make the layout fit. |
| **AT-02 — Compact shell at 1080×680** | Resize to exactly 1080×680; inspect every view with the demo and with long project/track names and a long export error. | Project bar is 32 px, transport 56 px, status 24 px; no uncontrolled transport wrapping, overlap, clipped primary action, or inaccessible view. Secondary actions are in a labeled overflow menu. Long status text ellipsizes/expands without pushing help or controls away. |
| **AT-03 — Transport stability and units** | Toggle Play/Pause repeatedly; edit tempo to 20 and 300; seek with Home/ruler; toggle Loop and edit both endpoints; watch master/meter. | Play/Pause bounds do not change and neighboring controls do not jump. Position has readable bar/beat/tick and time-signature context; loop endpoints have musical units and enforce start < end. Existing Stop/seek/loop wrapping behavior remains. Master value and meter/clip state are readable. |
| **AT-04 — Header/lane alignment** | Add enough tracks to require vertical scrolling; scroll Arrange vertically and horizontally; select different rows and toggle M/S/volume. | Each header remains within 1 px of its lane’s y-position and height; vertical offsets stay synchronized; the ruler and header column remain fixed in the appropriate axis. Clicking anywhere on a header selects the whole row and corresponding lane. Add/delete preserves alignment. |
| **AT-05 — Arrangement editing** | Double-click empty lanes at several zoom/snap settings; inspect the created pitch/start; drag ruler and loop boundaries; move/resize notes where provided; right-click delete and Undo. | Created notes land on the displayed snap/pitch guides with no silent pitch clamping. Ruler click and drag seek; loop edits update the visible region and transport values. Existing add/select/delete/zoom/loop functions remain, and one drag is one undo step. |
| **AT-06 — Piano-roll geometry and short notes** | Scroll the roll horizontally/vertically; change octave and zoom; create a minimum-duration note at minimum zoom; attempt move and resize. | Keys and ruler remain visible while the grid scrolls. Selected notes scroll into view or have an off-screen indicator. A short note can be selected, moved, and resized without the entire note being an ambiguous resize zone; cursor/handle feedback identifies the mode. All 1/4, 1/8, 1/16, 1/32, and 1/64 settings still work. |
| **AT-07 — Piano-roll editing and velocity** | Use double-click add, drag move, right-edge resize, right-click/Delete; edit velocity in the lane/inspector; click piano keys and use computer-key audition while playing and paused. | Every existing gesture still edits the intended note. Velocity is visible and editable with note pitch/start/duration context; one velocity gesture is one undo step. Keys show pressed feedback and audition the selected track; octave changes do not leave stuck notes. |
| **AT-08 — Shortcut isolation** | With project/track name focused, try Ctrl/Cmd+S, Ctrl/Cmd+Z, Ctrl/Cmd+Y, Space, and note keys; repeat outside text fields with Ctrl/Cmd held. Test Escape and octave changes while notes are held. | Global Save/Undo/Redo follow the documented policy and never emit an unintended NoteOn. Unmodified Space in a text field edits text; outside it toggles transport. Modified note keys do not audition; unmodified documented keys do when appropriate. Escape/all-notes-off and key release remain reliable. |
| **AT-09 — Instrument rack** | Select every preset in `InstrumentPreset::ALL`; edit every exposed parameter and track effect; drag one slider and invoke Undo once; resize to compact width. | No preset, parameter, unit, or effect disappears. Modules are labeled and reachable without excessive scrolling; primary controls are visible by default. Numeric values/units and reset/edited state are understandable. One drag produces one undo step and restores the pre-drag value. |
| **AT-10 — Mixer readability** | Open Mixer with four tracks and then at least eight; scroll strips horizontally and vertically; change volume/pan/M/S/drive/delay/reverb; inspect Master and export settings. | Master remains pinned and visible; at least five complete track strips plus Master fit at 1080 px, with all others reachable by scroll. Faders, dB marks, pan center/L/R, M/S, meters, limiter, and clip/peak state are readable at 680 px height. Track-panel and mixer M/S agree. Drive and all effects remain accessible; export sample rate/tail remain available from Export WAV. |
| **AT-11 — Contrast, focus, and non-color cues** | Measure rendered text/graphic colors with a contrast tool; Tab through controls and canvases; inspect selected, muted, soloed, looped, playing, clipping, and velocity states without relying on hue. | Normal text is at least 4.5:1, large text at least 3:1, and essential focus/selection/playhead/loop/bar graphics at least 3:1. Focus is always visible. Every state also has text, shape, icon, stroke, or numeric feedback; note labels remain readable on every track color. |
| **AT-12 — Resize and state preservation** | Move 1440×900 → 1080×680 → 1440×900 while a note is selected, a track is scrolled, and transport is playing; repeat at supported display scaling. | No control or view is lost, no drag is left stuck, and selection/scroll/transport/undo state remain coherent. Panes respect their minimums or enter the defined focus mode; layout does not depend on random wrapping. |
| **AT-13 — Offline/error and documentation regression** | Start with audio unavailable; inspect the warning and attempt editing/export. Compare the visible help and README with actual shortcuts and control locations. | Editing and offline export remain available; the audio warning is readable without requiring a hover-only discovery and offers a useful next action. Help/README match real behavior, including drive location and undo semantics. No documented capability is silently dropped. |

**Release gate:** AT-01 through AT-13 must pass at both 1440×900 and 1080×680 before calling the redesign professional. A new palette without the P0 structural and keyboard fixes does not meet the goal.
