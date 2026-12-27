# DontreeCrab 0.3.2 — release notes

A maintenance and polish release since 0.3.1. It fixes mixer faders with
insert effects, Humanize seeking, very large MKP packs and refines the Tools
and shortcut interfaces.

## Fixes

- **Mixer channel faders** now sit after the strip insert chain (EQ, compressor,
  stock FX, VST2/VST3 plug-ins and VSTi instruments), matching the bus and
  master strips. Lowering a channel fader now changes the post-effect level and
  fades plug-in tails instead of being compensated by limiters or compressors.
- **Humanize while playing + seeking**: enabling Drum Humanize during playback
  and then dragging the Time Bar or pressing F7/F8 (previous/next bar) no longer
  makes the MIDI disappear. Seeking rebuilds the full humanized schedule. This
  fixes NCN songs going silent and GTMID Live mode leaving only the Ogg audio
  (with MIDI mode also producing no MIDI sound).
- **Large MKP packs**: raised the `manifest.json` safety limit from 32 MB to
  256 MB so MKP archives over 1 GB with tens of thousands of songs open. Tested
  with a 1.73 GB pack containing 76,601 songs (52 MB manifest).
- **Sidechain compressor verification**: the regression test now allows the
  compressor's intended 12 ms wet-mix and parameter smoothing ramp before
  measuring; no audio behaviour changed.

## DontreeCrab Tools

- **MKP** and **KMID Info** pages redesigned to match the MKC/CBK, MKG and
  GTMID pages: consistent card headers, file/path rows with right-aligned
  buttons, full-width output path, action button rows and a fixed-height log
  card. Every existing control and action is retained.

## Shortcut menu and documentation

- The right-click menu now prints shortcut keys at the right edge of matching
  commands:
  - **Play/Pause** — `F5` (new Play/Pause entry in the Playback section)
  - **Repeat** — `Ctrl+R`
  - **Song Player › Open file…** — `Ctrl+O`
  - **View › Chord display** — `Ctrl+S`, **Bass visualizer** — `F9`,
    **Metronome** — `Ctrl+M`, **MIDI Controller** — `Ctrl+A`,
    **Hide/Show transport bar** — `Ctrl+Z`
- The README GUI controls table now includes `Ctrl+Backspace`, search-popup
  keys and Song pre-set box navigation, and documents the right-click
  **Shortcuts…** guide and inline shortcut hints.

## Upgrading

0.3.1 installs this release through **About → Program update** (SHA-256
verified). Existing settings, playlists (session-only) and mixer presets are
unchanged.
