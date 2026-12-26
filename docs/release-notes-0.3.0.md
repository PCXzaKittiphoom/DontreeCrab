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
- **Bass visualizer**: pressing **F9** (or View › Bass visualizer) toggles the
  floating 5-string bass fretboard popup that follows the bass notes heard
  (MIDI bass programs 33–38, MKG Live notes and keyboard preview).
- **Rhythms (drum substitution)**: **F3** opens the Rhythms window to pick a
  rhythm from the bundled patterns (CHACHACHA, LUMPHLOEN, MORLAM, SOUL) and
  **F2** fires a fill-in by beat (beat 1/2/3/4 rules), **F1** returns to the
  song's own drums. Rhythms replace channel-10 drums while other channels and
  audio tracks stay untouched; works as a standalone loop without a song.
- **Hidden 3D easter eggs in the search popup**: typing `3dtest` reveals the
  16 low-poly 3D test scenes (3dtest01–3dtest16), `3d_demo` / `3ddemo`
  starts the continuous countryside tech demo; both run on the main window
  and exit with Esc.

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
- **Lyrics Editor** also opens **MP3** files (KMID LyrHdr in ID3 TEXT or plain
  MP3s with TIME_MS), attaches audio to MKG/GTMID packages, edits chords in
  its chord grid with automatic analysis, and adds **Adjust lyric smoothness…**
  (1–100% with live preview).
- New standalone **dontreecrab-decoder** crate for format decoding, shared by
  the tools.
- **Chord Editor** updates: opens MKG and GTMID (and MKC/CBK) packages and
  saves back into the same container; Live/MIDI mode and SoundFont sync,
  language dropdown; improved chord-detection accuracy (overlap × velocity
  note weights, automatic vocal/melody-channel detection and exclusion,
  chord-tone/essential-tone/bass scoring, slash inversions such as C/E and
  G/B, and always writing the best candidate for pitched windows).
- **DontreeCrab Tools**: the **KMID Info** tab now shows metadata for KMID,
  MP3 and MP4 files (KMID XML fields, MIDI statistics, MP3 LyrHdr/ID3 and
  audio mode, MP4 metadata, duration and track counts, with copy/JSON/XML/lyrics
  export where available); converter pages redesigned; GTMID/MKG/MKP support
  added.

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
- Mixer **Pan bars** on every channel/VSTi strip, Insert bus, send return and
  Master (click/drag, double-click centre, tooltip) and the lowercase **`e`**
  effect-panel button per strip.
- **Meter LED afterglow/glow** (about 70 ms decay, soft halo) on Mixer and MIDI
  Controller meters, shared fall speed, selectable **Meter colours…** window
  and vivid peak-zone red.
- **Direct SoundFont per mixer channel** (right-click the strip icon →
  SoundFont, or Follow group) and **custom strip icons** (right-click →
  Choose icon; 128×128 PNG/JPEG import, stored per strip).
- **Channel FX presets**, **Drum Humanize** (weight/timing for drum and
  percussion categories, with Cowbell and first-bar kick locks), and remote
  control sound-effect triggers.
- **7.1 audio output channel placements** and **Bus Group** routing in the
  Audio Output page (per-output master plus bus groups with stereo/side/rear/
  center/subwoofer placement icons).
- **142 built-in stock plug-ins**: 26 basic FX, 28 vintage, 26 studio, 37
  guitar pedals, 13 amp heads and 12 cabinets, with editors, metering, presets
  (.dcfx), external IR loading, Looper, Spectrogram and Oscilloscope.
- **Rhythms**: F3 rhythm picker and F2 fill-in trigger (F1 restores song
  drums); standalone drum loop at the F3 BPM when no song is loaded.
- **Drum Humanize**: drum and percussion timing/weight humanization with
  Cowbell and first-bar kick locks.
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
- Song search popup: **Tab** cycles **SEARCH : FILE**, **SEARCH : TITLE**,
  **SEARCH : ARTIST** and **SEARCH : ALL**; `\` opens the per-song **Song
  pre-set** box (Key, BPM, Start bar, End bar, saved per song and shown in the
  result header); hidden 3D test/demo easter eggs.
- **Send message overlay**: right-click → View → Send message opens the
  Message/Options window (Normal/Blink/Scroll modes, custom message font,
  size, colour and timings) that shows a custom message and an automatic
  **next-song notice** (title, artist, format, or no-next-song message; default
  90 s before end, seek-aware, mirrored on the secondary display, also
  controllable from the remote Tools page).
- Installed system fonts can be chosen as the UI font; full UI redesign of the
  main window, Settings, mixer, MIDI Controller, dialogs, editors, tools,
  first-run setup, progress windows and VST browser.
- **Clock**: 24-hour HH:MM:SS clock with first-run boot animation; clicking it
  six times quickly shows the project's first-worked-on date (easter egg).
- Hidden 3D test modes (`3dtest`, 16 scenes) and the hidden low-poly 3D tech
  demo (`3d_demo`) share an optimized software renderer.

## Languages

Additional AI-drafted external translation catalogs are included in
`locales/` in this development tree: **Japanese (ja)**, **Simplified Chinese
(zh)**, **Korean (ko)**, **Lao (lo)**, **Vietnamese (vi)**, **Indonesian
(id)** and **Malay (ms)** — 2,684 messages each, loaded from `locales/*.po`
alongside the built-in English and Thai. (These catalogs were added after the
initial 0.3.0 build; they first ship in 0.3.1.)

## Upgrading

0.2.2 installs this release through **About → Program update** (SHA-256
verified). Settings from 0.2.2 load automatically with the new defaults filled
in; the playlist remains session-only and starts empty. Users on 0.1.3 or
older must download 0.3.0 by hand once.
