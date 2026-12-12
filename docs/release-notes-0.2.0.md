# DontreeCrab 0.2.0 — release notes

This is the first release since 0.1.3 and the largest one so far: a full mixer,
VST2/VST3 plug-in hosting, three new song formats, an automatic updater, a
first-run notice and a bundled SoundFont.

> **Upgrading from 0.1.3:** that build has no updater, so 0.2.0 has to be
> downloaded once by hand. From 0.2.0 on, DontreeCrab offers new releases
> itself. `settings.json`, `playlist.json`, `soundfonts/` and `soundeffect/`
> are preserved.

## Highlights

- **Mixer** — 16 channel strips, eight insert buses, four send returns and a
  master strip, with EQ, compressor, spectrum, automation and true-peak
  metering.
- **VST2 and VST3 plug-ins** — eight insert slots per strip and bus, 64-bit
  in-process and 32-bit through the bundled `vst-host32.exe` helper.
- **New formats** — MKG (MIDI + OGG), GTMID (guitar OGG layers), CBK and MP3
  karaoke with timed lyrics.
- **Automatic updates** — the player checks GitHub, shows the release notes,
  verifies the SHA-256 and restarts into the new build.
- **microGM SoundFont** now ships with the release (WTFPL 2.0), so a fresh
  install makes sound immediately.

## Mixer

- Separate always-on-top mixer window with 16 channel strips, eight insert
  buses, four send returns and a fixed master strip.
- Faders run 0–200 with 100 as unity; middle-click selects a fader for the
  mouse wheel.
- Per-strip mute/solo, pan, stereo meters and editable names; an Insert menu
  routes each channel to a bus.
- Four-band parametric EQ (low/high bands become shelves at the lowest Q), a
  stereo-linked compressor and a 62-band spectrum on the open strip.
- Sends are post-fader/post-pan and feed the send returns, whose faders, mutes
  and solos affect the mix.
- Write/read automation against the song timeline; curves are stored per song
  path in `settings.json`.
- Master strip with a 4x oversampled true-peak read-out, limiter and spectrum.
- Dedicated strips for MP3, GTMID 1–3, Metronome, MIDI Out, sound effects and
  the VSTi, next to the instrument and drum strips.

## Plug-ins

- Eight insert slots per strip, bus and the master; per-slot settings, bypass
  and removal.
- 64-bit VST2 plug-ins load in-process; 32-bit VST2 plug-ins run in
  `vst-host32.exe` so both bitnesses can be mixed in one chain.
- VST3 modules load in-process; the editor follows `resizeView` inside a
  borderless child container, and component/controller messages are queued
  from the audio thread and delivered on the UI thread.
- Plug-in scanning, and plug-in chains are rebuilt on the audio thread without
  blocking it.

## Song formats

- **MKG (Midi Karaoke OGG)** — a ZIP package with `manifest.json`, `song.mid`,
  a full-mix `song.ogg` and timed lyrics. `replaced_channels` selects the MIDI
  channels the audio replaces (drums are never replaced). Live/MIDI switches
  between the Ogg mix and the SoundFont; key and tempo changes apply to both.
  `mkg-pack` packs, validates and inspects packages.
- **GTMID (Guitar Live OGG)** — one to three Ogg guitar layers replacing the
  fixed GM programs 25–32. Independent Audio 1–3 slots, Live/MIDI mode and one
  mixer strip per layer (`GTMID 1`–`GTMID 3`).
- **CBK** — the NCN `.mid` + `.lyr` + `.cur` trio in one Brotli-compressed
  package; NCN/CBK keep their bytes, other sources get generated lyrics and
  cursor streams.
- **MP3 karaoke** — timed lyrics from the ID3 `TEXT` frame (`LyrHdr`),
  automatic vocal-side detection for dual-mono files, WSOLA speed change, key
  change without clicks, a per-song lyric delay and its own mixer strip.
  Ordinary stereo MP3s play without lyrics.
- MKC, KAR, NCN, KMID and plain MIDI keep working as before.

## Player

- The playlist is saved to `playlist.json` and restored on the next launch
  without auto-play.
- Dual-screen display: a borderless karaoke window on the second monitor, with
  **Swap screens**, **Lyrics display**, **Chords display** and an optional
  read-only playlist/search panel.
- The library loads when **Song Data** opens, the missing-file scan is deferred
  and the caches are released when the window closes.
- The startup splash waits for the SoundFont and the VSTi restore and shows
  progress such as `0 / 1`.
- Chord display (five boxes per bar) plus a standalone chord editor that writes
  Text/Marker chord changes into the MIDI file.
- Unified right-click menu for the player, playlist background and song rows,
  grouped into files, playback, song, sound, view/window and application
  sections.
- New shortcuts: `Ctrl+A` MIDI Controller, `Ctrl+S` chords, `Ctrl+M` metronome,
  `Ctrl+Z` transport bar, `Ctrl+X` top bar, `Ctrl+\` melody mute.

## Updates and first run

- A silent daily check against GitHub Releases; a notice lists the first lines
  of the release notes and can open the release page.
- **About → Program update** checks on demand, shows download progress and
  explains a failed check.
- The ZIP is downloaded to `%TEMP%`, verified with SHA-256 and installed by a
  temporary copy of the program after the player exits; the new build starts
  automatically. Releases without a checksum are refused.
- **Things to know** appears before the first-time setup, with a
  "don't show this again" choice; the setup wizard now scrolls.

## Tools

- **DontreeCrabTools** replaces the separate MKC converter and bundles the
  MKC / CBK, MKG and GTMID pages with a shared card layout, per-tab colours,
  defaults reset and a first-run notice.
- `mkc` (CLI), `mkg-pack` (pack/validate/inspect) and `chord-editor` ship in
  the same package.
- The converters keep a log panel with a fixed height and a disabled Clear
  button when empty.

## Assets and licensing

- The release bundles **microGM** (`soundfonts/microgm.sf2`, WTFPL 2.0) with
  its licence text; it is found next to the executable before the working
  directory.
- `THIRD_PARTY_NOTICES.md` and a `licenses/` folder ship in the package and in
  the repository; the About → Created credits list the new dependencies.
- Language font packs (Japanese, Korean, Chinese, Lao) and the Thai/English
  catalogs are included.

## Notes and limitations

- The UI still labels the build as **Beta**.
- Complex scripts that need shaping (Arabic, Hebrew, Indic) are not supported.
- MP3 lyrics expect the `TIME_MS` time base; BPM and chord symbols are not read
  from MP3 metadata.
- The 32-bit VST2 helper requires the `i686-pc-windows-msvc` Rust target when
  building from source.
