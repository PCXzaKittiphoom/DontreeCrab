# DontreeCrab 0.3.0 — release notes

A large feature release since 0.2.2. It adds new background visualizers,
interface themes, a Lyrics Editor and MP4 Metadata Editor, MP4 playback and
metadata, the MKP format, LAN remote control and many mixer and interface
improvements.

## Backgrounds and visualizers

- **Background modes** in Settings → Background and the View menu: the shipped
  artwork, a flat colour, an image, a **Slideshow** of images, a looping
  **Video** (MP4/WebM through the bundled FFmpeg sidecar), the **DMX**
  stage-light visualizer and the **Drum Kit** visualizer. The 4:3 and 16:9
  preview monitors, the main window and the secondary display share the same
  scene.
- **DMX stage lights**: eight fixtures (moving heads / par cans / mixed) with
  inward chase, colour modes (solid, gradient, per-bar with crossfade),
  brightness, base glow, audio/MIDI sensitivity and fade time. Lights rest as
  steady white when nothing is playing. Settings persist as `dmx_*` fields.
- **Drum Kit**: a vector studio with a right-handed drum kit that follows GM
  channel 10 notes with velocity-scaled bounce, head flashes, cymbal wobble,
  hi-hat open lift and cowbell. Optional **Percussion** (off by default) adds
  congas, bongos, timbales, bar chimes and tambourine on the right; optional
  **Thai Cymbals (Chab / Ching)** (off by default) adds a low wooden table on
  the left with the paired Thai chab and the clamped ching cup pair. Both
  options animate per instrument and are shared by the main window, secondary
  display and previews.
- **MP4 song background**: when an MP4 song with a video track is loaded, its
  video automatically becomes the background (main window, or the secondary
  display in dual-screen mode), pauses/seeks with playback, follows
  speed/BPM changes and restores the configured background on stop/end. The
  Video aspect-ratio submenu applies to it.

## Theme colours

- New **Theme colours…** window (right-click → View): twelve built-in preset
  cards (six dark, six light) with miniature previews, plus **My presets** for
  saving up to 30 user themes.
- **Corner radius**, **Panel opacity** and 18 semantic interface colours with
  hex fields and pickers; changes apply live across Settings-style windows,
  dialogs, menus, mixer, MIDI Controller and popups, stored as `ui_theme` and
  `ui_theme_presets`.
- Light themes theme the whole interface including native title bars, and
  invert the pure-white MIDI / MP3 / MP4 / plug-in icons so they stay
  readable. Background/lyric/cursor colours keep their own settings.

## Lyrics Editor and tools

- New **lyrics-editor** application for timed lyrics and song data: open
  KMID, NCN, MKC, MKG, GTMID and MP3 songs, edit lyrics and word timing in
  Record mode with karaoke preview (two-line wipe), edit chords in a chord
  grid with automatic chord analysis, metadata fields, melody channel and
  language dropdowns, metronome settings, and save back to KMID, NCN, MKC,
  MP3, MKG or GTMID (with `.bak` backups and warnings where needed).
- New **mp4-metadata** application: edit Title, Artist, Key, BPM, Language,
  Year, Creator and audio mode (stereo / dual-mono) for MP4 files, with video
  preview through FFmpeg, synchronised preview audio through the player engine
  and in-place atomic saving.
- New standalone **dontreecrab-decoder** crate for format decoding, shared by
  the tools.
- **Chord Editor** updates: Live/MIDI mode and SoundFont sync, language
  dropdown, container support, improved chord analysis.
- **DontreeCrab Tools**: KMID Info now supports MP3 and MP4; converter pages
  redesigned; GTMID/MKG/MKP support added.

## Formats

- **MP4 audio** (.mp4, including audio-only files) plays as a song with its
  own **MP4** mixer strip; video-track MP4s drive the automatic background
  video. (`.m4a` is not supported.)
- **MKP (Midi Karaoke Pack)** format and import support, documented in
  `docs/MKP-v1.md`.
- KMID new-version full round-trip support; NCN title handling fixes.

## Mixer and audio

- Mixer redesign with Pan on channel strips and Insert Bus/Send strips, an
  **e** effect-panel button per strip, direct SoundFont selection per channel,
  per-strip icon picker with custom icon import, meter colour setting, LED
  meter afterglow/glow and shared fall speed with the MIDI Controller.
- **Channel FX presets**, **Drum Humanize** (weight/timing for drum and
  percussion categories, with Cowbell and first-bar kick locks), and remote
  control sound-effect triggers.
- **7.1 audio output channel placements**.
- MP4 audio/video sync fixes and speed-follow for the MP4 background video.
- Safer startup and plug-in loading: VST3 class enumeration and plug-in loads
  run on worker threads with Cancel/timeout, startup splash timeout and
  settings backup protection (`settings.json.bak` plus dated snapshots).
- Update check now runs on every launch; About reports update/download errors.

## Remote control and interface

- **Remote control (browser over LAN)**: optional local web server (off by
  default, default port 3939) with a copyable URL/QR code, token regeneration,
  a Controller PIN login for restricted tabs, device list with revoke, and
  responsive pages for Playback (chords + lyrics + transport), Search/Playlist,
  MIDI Controller (including virtual piano, sound effects and program/bank),
  Tools and Mixer.
- Redesigned main window, Settings pages (General with UI scale/font and MP3
  delay, Text, MIDI, SoundFont, Player, Background, Song Data, About), mixer,
  MIDI Controller, Send-message overlay, Add Song window, MIDI Editor, Song
  Settings, converter tools, Chord Editor, Lyrics Editor, VST/virtual
  instrument browser, progress windows and first-run setup.
- Song search popup gained category tabs; installed system fonts can be chosen
  as the UI font.
- Hidden 3D test modes (`3dtest`, 16 scenes) and the hidden low-poly 3D tech
  demo (`3d_demo`) share an optimized software renderer.

## Upgrading

0.2.2 installs this release through **About → Program update** (SHA-256
verified). Settings from 0.2.2 load automatically with the new defaults filled
in; the playlist remains session-only and starts empty. Users on 0.1.3 or
older must download 0.3.0 by hand once.
