# Changelog

## 0.3.3

Stability and usability release: the DCS Shimmer runaway peak and DCVA
WobbleReel 707 reel animation are fixed; Lyrics Editor handles plain MIDI,
preserves spaced `.txt` imports and keeps chords across repeated saves; popup
and tool windows now stay above the player only instead of every other
program; and long-session input safeguards recover from disabled or
pointer-desynced windows.

See [docs/release-notes-0.3.3.md](docs/release-notes-0.3.3.md) for the full
notes.

## 0.3.2

Maintenance and polish release: mixer channel faders now apply after the strip
insert chain (stock FX, VST2/VST3, VSTi), Humanize no longer loses MIDI after a
Time Bar drag or bar skip (NCN/GTMID), MKP archives over 1 GB open (manifest
limit raised to 256 MB), and the MKP and KMID Info pages in DontreeCrab Tools
share the redesigned card/file-row/action layout. The right-click menu now
shows shortcut hints at the right edge of matching commands and includes a
Play/Pause entry (`F5`).

See [docs/release-notes-0.3.2.md](docs/release-notes-0.3.2.md) for the full
notes.


## 0.3.1

Adds AI-drafted interface translation catalogs for Japanese (`ja.po`),
Simplified Chinese (`zh.po`), Korean (`ko.po`), Lao (`lo.po`), Vietnamese
(`vi.po`), Indonesian (`id.po`) and Malay (`ms.po`) in `locales/` (2,684
messages each), plus README and 0.3.0 release-notes documentation backfill
covering the full 0.3.0 feature set.

See [docs/release-notes-0.3.1.md](docs/release-notes-0.3.1.md) for the full
notes.


## 0.3.0

Major feature release since 0.2.2. See
[docs/release-notes-0.3.0.md](docs/release-notes-0.3.0.md) for the full notes.

- **Backgrounds**: image slideshow, looping video (MP4/WebM through bundled
  FFmpeg), MP4 song video auto-background, DMX stage-light visualizer and the
  Drum Kit vector visualizer with optional Percussion and Thai chab/ching
  table, all shared by the main window, secondary display and previews.
- **Theme colours** window with 12 built-in dark/light themes, user presets,
  18 semantic colours, corner radius and panel opacity; light themes style the
  whole UI including native title bars and icon tinting.
- **Lyrics Editor** and **MP4 Metadata Editor** tools, plus the
  **dontreecrab-decoder** crate and Chord Editor container/Live-MIDI updates.
- **MP4** audio playback with its own mixer strip and metadata, and the
  **MKP** song pack format and importer.
- **Remote control** web UI over LAN with Playback, Search/Playlist, MIDI
  Controller, Tools and Mixer pages and optional PIN login.
- Mixer improvements (pan controls, channel FX presets, Drum Humanize,
  per-channel SoundFont, meter colours/afterglow, custom strip icons, 7.1
  output placements), UI redesigns, update check on every launch and
  VST/startup stability fixes.
- Hidden low-poly 3D test scenes (`3dtest`) and tech demo (`3d_demo`).


## 0.2.2

Fixes the Windows 10 startup (static C runtime, OpenGL fallback, visible
startup errors), the GTMID end-of-song freeze, and makes the playlist
session-only. Adds the CarbonKaraoke CBK credit.

See [docs/release-notes-0.2.2.md](docs/release-notes-0.2.2.md) for the full
notes.

## 0.2.1

Fixes the MKG converter icon, the queue indicator, the missing
`soundeffect/` folder and the mixer meter speeds.

See [docs/release-notes-0.2.1.md](docs/release-notes-0.2.1.md) for the full
notes.

## 0.2.0

Major release: the mixer with insert buses, sends and per-strip effects,
VST2/VST3 plug-in hosting, new song formats, the automatic updater and a
bundled SoundFont.

See [docs/release-notes-0.2.0.md](docs/release-notes-0.2.0.md) for the
full notes.

### Mixer

- Separate always-on-top mixer window with 16 channel strips, eight insert
  buses, four send returns and a fixed master strip. Faders run 0-200 with 100
  as unity; middle-clicking a fader selects it for the mouse wheel.
- Channel strips have mute/solo, pan, stereo meters and editable names; an
  Insert menu routes each channel to a bus.
- A per-strip Insert/Send panel (routing, send A-D levels, pan, meter, fader,
  artwork) and a separate drum tuner window that follows the mixer.
- Sends are post-fader/post-pan and feed the send returns, whose faders, mutes
  and solos affect the mix.

### Insert effects

- Four-band parametric EQ (low/high bands become shelves at the lowest Q) with
  adjustable low/high cut, a stereo-linked compressor and a 62-band spectrum
  on the strip that is open in the panel.
- Effects run per channel strip and per insert bus, before the plug-in slots.

### VST2 plug-ins

- Eight insert slots per strip and bus with bypass-all, per-slot settings,
  removal and adding a DLL from disk.
- 64-bit plug-ins load in-process; 32-bit plug-ins run in a bundled
  `vst-host32.exe` helper so both bitnesses can be mixed in one chain.
- Plug-in editors open in their own window (host window for 64-bit, helper
  window for 32-bit); plug-in chains are rebuilt on the audio thread without
  blocking it.

### VST3 plug-ins

- VST3 modules load in-process; the editor follows `resizeView` inside a
  borderless child container, and component/controller messages are queued
  from the audio thread and delivered on the UI thread.
- Plug-in scan, per-slot bypass, removal and state stored with the mixer
  preset; the same slots run on channel strips, insert buses and the master.

### Formats

- **MKG** (Midi Karaoke OGG): a ZIP package with MIDI + full-mix Ogg, a
  Live/MIDI switch, `manifest.audio.replaced_channels`, per-layer mixer
  strips and the `mkg-pack` CLI (`pack`, `validate`, `inspect`).
- **GTMID** (Guitar MIDI): one to three Ogg layers that replace guitar
  channels, Live/MIDI mode, `GTMID 1`-`GTMID 3` mixer strips and its own
  converter page.
- **MP3 karaoke**: timed lyrics from the ID3 `TEXT` frame (`LyrHdr`), dual-mono
  vocal detection, WSOLA speed/key change without clicks, a dedicated MP3
  mixer strip and a per-song lyric delay.
- **CBK** packages open and play with the same library/search support.

### Player

- The playlist is saved to `playlist.json` and restored on startup without
  auto-play.
- Dual-screen display: lyrics and chords can be routed to either monitor, with
  an optional secondary playlist/search panel and a Window menu for swapping
  screens.
- The library loads only when **Song Data** opens (98k songs open lazily); the
  missing-file scan is deferred and caches are released when the window
  closes.
- The startup splash waits for the SoundFont and the VSTi restore and shows
  progress such as `0 / 1`.
- Master true-peak metering, mixer automation read/write, per-song mixer
  curves and the drum tuner.

### Updates and first run

- Automatic update check against GitHub Releases once a day, with a notice
  that lists the release notes and an About row that shows download progress.
  The ZIP is verified with SHA-256, a temporary helper replaces the files and
  relaunches the new build; `soundfonts/` and `soundeffect/` are preserved.
- **Things to know**: the usage notice appears before the first-time setup,
  with a "don't show this again" choice; the setup wizard now scrolls.

### SoundFont

- The release bundles **microGM** (`soundfonts/microgm.sf2`, WTFPL 2.0), so a
  fresh install makes sound; the font is looked up next to the executable
  before the working directory.

### Tools

- `DontreeCrabTools` gains MKG and GTMID converter pages with the same card
  layout, defaults reset, per-slot audio selection and a first-run notice.

### Interface

- One shared right-click menu for the player, playlist background and song
  rows, grouped into files, playback, song, sound, view/window and application
  sections.

### Other

- Bundled license texts/`THIRD_PARTY_NOTICES.md` in the package and updated
  credits for the new dependencies.

## 0.1.3

Adds the MKC format end to end, multilingual lyrics with bundled font packs,
and a set of player, converter and settings refinements.

### MKC (MIDI Karaoke Container)

- Open ZIP-based `.mkc` packages (`manifest.json`, `song.mid`, timed
  `lyrics.json`, plain `lyrics.txt`) with no encryption; the layout is
  documented in `docs/MKC-v0.1.md`.
- Playback, the song database, Add a song, playlists, open/add filters and the
  `.mkc` file association treat MKC as a first-class format.
- The MIDI Editor reads the embedded MIDI and saves back into the package;
  Save As rewrites the metadata and rescales lyric timing when the tempo
  changes.
- Standalone `mkc` CLI (`pack`/`info`/`unpack`) and a fixed-size
  `mkc-converter` GUI with the MKC icon, blue theme and source-encoding
  picker.
- Converter output always lands under an `MKC` prefix folder; NCN drops its
  `Song` component (`NCN\Song\U\SONG0001.mid` -> `MKC\U\SONG0001.mkc`).

### Languages

- UTF-8 lyrics with bundled Japanese, Korean, Chinese (simplified) and Lao
  font packs; Sarabun covers Thai, Latin and Vietnamese.
- `manifest.language` records `th`, `en`, `ja`, `zh`, `ko`, `vi` or `lo`,
  filled from the lyrics when the source has no language.
- Text is normalised to NFC and highlighted by grapheme cluster.
- Shift-JIS, GB18030, Big5, EUC-KR, Windows-1258 and Windows-1251 source
  encodings, with Shift-JIS auto-detection that keeps Thai text intact.

### Player and settings

- Song Data gains an MKC MIDI folder row.
- The background picker offers Image and Color only, falls back to the shipped
  artwork when no image is selected, and keeps the delete button locked until
  a picture is chosen.
- The right-click menu gains a Background switcher for Image and Color.
- Add a song files copies under the leading letter of the code
  (`acb123.kar` -> `A\acb123.kar`), creating the folder when it is missing.
- The song search popup shows the format badge (NCN, KMID, KAR/MIDI, MKC) and
  its white band reaches the panel border.

### Fixes

- Save As warns inside its own window before overwriting a file that lives
  outside the song folders, and keeps `.mkc` names single-suffixed.
- The converter scans large libraries on a worker thread with a cheap format
  filter and a virtualised log, so a multi-gigabyte folder no longer freezes
  the window.

## 0.1.2

First full release. Adds the song database, external MIDI output with
per-channel routing, a song search popup, image backgrounds and many player
and UI refinements.

### Song database and search

- **Song Data** page and SQLite library: scan configured folders, incremental
  rescans, duplicate detection and a per-file type filter.
- **Check missing** and **Compact** run in the background with a status line,
  and **Backup** writes a consistent copy of the database.
- **Add a song** copies a file (and the NCN companions) into the program
  folder and rolls the copies back if the database insert fails.
- The player checks the library for missing files once in the background at
  startup.
- Search popup built from the library: type to search by code, title, artist or
  lyrics, browse the results with `?`/`?`, `Enter` plays and `Esc` closes.
  The panel keeps a song info bar, a lyric preview and a translucent
  black/white look, and it no longer covers the volume readout.

### MIDI

- **MIDI Out** lists the real output ports on the machine and sends playback to
  the selected device instead of the SoundFont.
- Voice locks and the drum-kit lock apply live and also reach external outputs;
  every output receives all-notes-off on pause, stop, seek and at the end.
- **Split MIDI** window: one row per channel, with drag/Ctrl selection and a
  right-click menu to route the selected channels to the default port, the
  built-in RustySynth SoundFont or any device.
- **MIDI Reset** selection and `Ctrl+Backspace` send the reset immediately.
- Metronome (enable, first/other beat notes, hi-hat option) and voice locks
  (bass, drum kit, kick, snare) on the MIDI page.
- Key-change modes **All**, **Wolf** and **Recovery**.

### Player and UI

- Playlist is a floating card over the lyrics instead of a panel that shrank
  the lyric area.
- Background page offers the artwork shipped with the player, a flat colour or
  an external `.png`/`.jpg`, scaled to the window, with 4:3 / 16:9 previews.
- "Delete played songs", "Play immediately" and "Automatically play" are on by
  default.
- Regrouped right-click menu with icons, **Song Player**, **Song Data**,
  **Split MIDI** and **MIDI Out** submenus and **About**.
- `Esc` closes the search popup, the context menu, the playlist and the
  Split MIDI window.
- Keyboard shortcuts no longer fire behind settings windows, and the mouse
  wheel no longer changes the volume while a window is open.
- Many alignment and layout fixes (settings pages, key/reset labels, background
  page, MIDI page).
- Thai and English strings for every new feature.

### Packaging

- `assets/backgrounds/` ships with the source and is embedded in the binary.
- Refreshed splash artwork.

## 0.1.1 Beta

Patch release for the 0.1.0 Beta launcher problem.

- Double-clicking `DontreeCrab.exe` now opens the player instead of printing
  help and exiting.
- The console window is hidden when the GUI is launched directly on Windows.

## 0.1.0 Beta

Initial public beta release.

- KAR, NCN, KMID and plain MIDI playback.
- Timed lyric display with Thai leading-vowel handling and two cursor styles.
- Tempo-map-aware BPM readout and constant BPM offset.
- Chord-aware key transposition.
- Playlist, drag & drop, playlist JSON import/export.
- Runtime `.po` translations with English and Thai.
- Lucide icon set.
- Configurable SoundFont polyphony and buffer.
- In-memory repair of altered SMF headers for interoperability.
- Windows file associations and release packaging.
- Startup splash with version and SoundFont loading status.
- Fullscreen state is remembered between launches.
- Usage notice below the MIT license in About → License.
- Fade-out animation when closing the About license and credits popups.
