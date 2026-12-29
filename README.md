# DontreeCrab

A MIDI/MP3 karaoke player for **KAR**, **NCN**, **KMID**, **MKC**, **CBK**,
**MKG**, **GTMID**, **MKP**, **MP4**, **MP3** and plain MIDI files, written in
Rust with `eframe`/`egui` and `rustysynth`.

[GitHub repository](https://github.com/PCXzaKittiphoom/DontreeCrab)

> **Status:** 0.3.3

DontreeCrab focuses on accurate lyric timing, Thai karaoke conventions, a clean
monochrome interface, and offline playback. It does not collect telemetry and
only uses the network when you ask it to check for updates.

> **No songs are bundled.** The release ships the **microGM** General MIDI
> SoundFont (WTFPL 2.0), so playback works out of the box; drop your own
> `.sf2`/`.sf3` next to it to replace it. The synthetic files under
> `testdata/` are only for tests and examples.

## Features

- KAR (`.kar`), NCN (`.mid` + `.lyr` + `.cur`), KMID (`LyrHdr` payload), MKC
  (`.mkc`), CBK (`.cbk`), MKG (`.mkg`), GTMID (`.gtmid`) and MP3 karaoke.
- Timed lyric lines with a feathered per-syllable wipe, Thai leading-vowel
  handling, and support for the classic alternating cursor.
- Lyric languages: Thai, English/Latin, Vietnamese (Sarabun) plus bundled
  Japanese, Korean, Chinese and Lao font packs; `manifest.language` records the
  song language and text is normalised to Unicode NFC.
- **Mixer**: 16 channel strips, eight insert buses, four sends and a master
  strip with EQ, compressor, spectrum, automation and true-peak metering.
- **VST2 and VST3** plug-ins in eight insert slots per strip and bus (64-bit
  in-process, 32-bit through the bundled `vst-host32.exe` helper).
- **Dual-screen display** with lyrics/chords routed to either monitor and an
  optional read-only playlist on the second screen.
- **Chord display** (five boxes per bar) and a standalone **chord editor** for
  the chord symbols stored in MIDI text events, including Live/MIDI mode and
  editing inside MKC/CBK/MKG/GTMID containers.
- **Lyrics Editor** (`lyrics-editor`): open KMID, plain MIDI, NCN, MKC, MKG, GTMID, MP3 and
  MP4 songs, edit timed lyrics and word timing in Record mode with karaoke
  preview, edit chords in a chord grid with automatic analysis, metadata,
  melody channel and language, and save back to KMID, NCN, MKC, MP3, MKG or
  GTMID.
- **MP4 Metadata Editor** (`mp4-metadata`): edit title, artist, key, BPM,
  language, year, creator and audio mode for MP4 files with video preview and
  synchronised preview audio through the bundled FFmpeg.
- **Remote control** from a phone or computer browser on the local network:
  Playback (chords and lyrics), Search/Playlist, MIDI Controller, Tools and
  Mixer, with a copyable URL, QR code and optional PIN-protected controller
  login.
- Bar/beat display that follows the MIDI time-signature map.
- Tempo map support: the BPM readout and speed follow tempo changes, with a
  constant user BPM offset.
- Key transposition with chord-aware display (`G [0]` → `A# [+3]`).
- Playlist, drag & drop, auto-advance, repeat, musical interval and JSON
  import/export; the playlist is session-only and clears when the player closes.
- Song search popup: type to search the library by code, title, artist or
  lyrics, browse with `←`/`→` and press `Enter` to play.
- SQLite song database with folder scanning, incremental rescans, missing-file
  checks, backups and a compact action. The library loads when **Song Data**
  opens and releases its caches when the window closes.
- External MIDI output: the built-in SoundFont or any MIDI port on the machine,
  with per-channel routing in the **Split MIDI** window.
- Voice locks (bass, drum kit, kick, snare) and a metronome with configurable
  notes.
- Volume, BPM, font and UI-zoom readouts.
- Built-in **Shortcuts…** reference window from the right-click menu, plus
  shortcut hints on matching menu commands.
- Runtime translations from GNU gettext `.po` files: English and Thai built in, plus Japanese, Simplified Chinese, Korean, Lao, Vietnamese, Indonesian and Malay catalogs in `locales/`.
- Window/file associations on Windows.
- Large, multi-layer SoundFont support with configurable polyphony.
- Startup splash that waits for the SoundFont and plug-ins and shows progress.
- Fullscreen state that is remembered between launches.
- **Automatic updates** from GitHub Releases, with release notes in the notice,
  SHA-256 verification and a restart into the new build.
- A one-time **Things to know** notice on first launch.
- About page with version, credits, GitHub link, MIT licence and a build/credits
  popup.
- **Backgrounds**: the artwork shipped with the player, a flat colour, an
  image, an image **Slideshow**, a looping **Video** (MP4/WebM), the **DMX**
  stage-light visualizer and the **Drum Kit** vector visualizer that follows
  MIDI drum notes (with optional right-side Percussion and left-side Thai
  chab/ching table). MP4 songs with a video track automatically play their
  video as the background.
- **Theme colours** window: 12 built-in dark/light themes, up to 30 saved user
  presets, 18 semantic interface colours, corner radius and panel opacity.
  Light themes style the whole interface including native title bars.
- Hidden low-poly **3D test scenes** (`3dtest`) and tech demo (`3d_demo`)
  available from the song search popup.

## Requirements

- Rust stable (edition 2024).
- A General MIDI SoundFont (`.sf2`); the release already includes microGM.
- Windows, macOS or Linux. The GUI is tested mainly on Windows.
- **Windows 10 22H2 or newer (x64).** The release uses the static C runtime, so
  no Visual C++ redistributable is needed. The window uses Direct3D 12 (wgpu)
  and falls back to OpenGL automatically; set `DONTREECRAB_RENDERER=glow` to
  force OpenGL on machines without a D3D12 adapter.

## Build

```sh
cargo build --release
```

The workspace has the `karaoke_player` library, the `dontreecrab` desktop app,
the standalone `dontreecrab-decoder` crate and the tools under `crates/tools`
(`mkc`, `mkc-gui`, `converter`/DontreeCrabTools, `mkg-pack`, `chord-editor`,
`lyrics-editor`, `mp4-metadata`, `vst-host32`, `vst-test-plugin`). The default
member is the app, so the command above builds the player. The executable is
`target/release/DontreeCrab` (`.exe` on Windows).

## SoundFont

DontreeCrab looks for a SoundFont in this order:

1. `--sf2 <path>`
2. `$KARAOKE_SF2`
3. the first `.sf2`/`.sf3` in `soundfonts/` next to the executable
4. the first `.sf2`/`.sf3` in `./soundfonts`
5. the first `.sf2`/`.sf3` in the working directory

The release ships `soundfonts/microgm.sf2` (microGM, WTFPL 2.0) with its
licence next to it, so a fresh install makes sound. Put your own fonts beside
it; do not commit other SoundFont files to the repository.

## Run

```sh
# GUI
cargo run --release -- gui testdata/sample.kar

# CLI information
cargo run -- info testdata/sample.kar
cargo run -- lyrics testdata/sample.kar

# Play through the sound card
cargo run -- play testdata/sample.kar

# Render to WAV
cargo run --release -- render testdata/sample.kar -o preview.wav --duration 12
```

The Windows release executable is GUI-first: double-click `DontreeCrab.exe`
(or run `DontreeCrab.exe gui <song>`) to open the player. Command-line
subcommands keep their console output when started from a terminal.

`testdata/sample.kar` and `testdata/ncn/Song/1/test.mid` are synthetic fixtures
created for the test suite. They are not real songs.

## GUI controls

| Key | Action |
|---|---|
| `F1` | Rhythms: return to the song's own drums and turn the mode off |
| `F2` | Rhythms fill-in by beat (shows `FILL IN`) |
| `F3` | open/close the Rhythms window |
| `F5` | play / pause |
| `F6` | stop and unload the current song |
| `F7` / `F8` | previous / next bar |
| `F9` | show/hide the bass-guitar visualizer |
| `Ctrl+O` | open a file or import a playlist JSON |
| `Ctrl+R` | toggle playlist repeat |
| `Ctrl+M` | metronome on/off |
| `Ctrl+A` | show/hide the MIDI Controller |
| `Ctrl+S` | show/hide the chord display |
| `Ctrl+Z` | show/hide the transport bar |
| `Ctrl+X` | show/hide the whole top bar |
| `Ctrl+Backspace` | reset the MIDI device immediately |
| `Ctrl+\\` | mute / unmute the melody channel |
| `Ctrl+,` / `Ctrl+.` | transpose −1 / +1 |
| `Ctrl+;` / `Ctrl+'` | BPM −1 / +1 |
| `Alt+-` / `Alt++` | smaller / larger lyric text |
| `Ctrl+-` / `Ctrl++` / `Ctrl+0` | UI zoom out / in / reset |
| `Space` | show the song card when Song info is off and the playlist is closed |
| `A-Z` / `0-9` | open the song search popup |
| `←` / `→` (search popup) | browse search results |
| `Tab` (search popup) | cycle the search field: All → File → Title → Artist |
| `Enter` (search popup) | play the highlighted result (queues while playing) |
| `↑` / `↓`, `←` / `→`, `Tab` / `Shift+Tab` (pre-set box) | select the field, adjust its value, cycle the fields |
| `Esc` | close the search popup or open menu, then dismiss the song card and close the playlist |
| `Delete` | remove the highlighted or current playlist entry |
| mouse wheel | master volume 0–100 |

Right-click anywhere for the shared context menu: **Song Player** (open/add
files, add folder, import/export playlist), playback (Play/Pause, Prev, Next,
Repeat), **Song Data**, **Song editing** (MIDI editor, song settings),
**Split MIDI**, **Mixer**, **Multi SoundFont**, **MIDI Out**, **View**
(playlist, chord display, bass visualizer, metronome, MIDI Controller, Send
message, **Theme colours…**, background
image/colour/slideshow/video/DMX/Drum Kit, cursor, transport bar), **Window**
(fullscreen, minimize, dual/single screen, swap screens, video on both
screens, lyrics/chords display, secondary panel), **Remote control…**,
Setting, **Shortcuts…**, About and Exit. Right-clicking a playlist row adds
**Remove from playlist** on top.

Matching menu rows show their keyboard shortcut at the right edge
(**Play/Pause** `F5`, **Repeat** `Ctrl+R`, **Open file…** `Ctrl+O`,
**Chord display** `Ctrl+S`, **Bass visualizer** `F9`, **Metronome**
`Ctrl+M`, **MIDI Controller** `Ctrl+A`, **Hide/Show transport bar**
`Ctrl+Z`). **Shortcuts…** opens the built-in always-on-top reference window
with all shortcuts grouped into cards; press `Esc` or close it to dismiss.

The playlist is also a drop target for `.kar`, `.mid` and `.midi` files.

## Settings

Open Settings from the right-click menu. The pages are:

- **General** — readout/playlist display durations, top-bar visibility,
  language, UI scale/font and the MP3 lyric delay.
- **Text** — lyric font size, outline, distance, visibility, style and colours.
- **MIDI** — output port, SysEx, MIDI reset, voice locks, metronome and the
  Split MIDI window.
- **SoundFont** — active SoundFont, polyphony (8–256), buffer (0 = driver
  default, or 10–100 ms), equalizer and MIDI effect sends.
- **Player** — delete played songs, play immediately, auto-play and musical
  interval (all on by default).
- **Background** — the shipped artwork, a colour, an image, Slideshow, Video,
  DMX lights or Drum Kit (with **Percussion** and **Thai Cymbals (Chab / Ching)**
  options), with a 4:3 / 16:9 preview monitor.
- **Song Data** — the SQLite song database, folder list, scanning, missing-file
  checks, backups and MKP import.
- **About** — version, credits, licence, third-party notices and the program
  update row.

Settings are stored in the platform config directory
(`%APPDATA%\DontreeCrab\DontreeCrab\config\settings.json` on Windows). The
playlist is session-only and is not restored on the next launch.

### Polyphony and buffer

`rustysynth` defaults to 64 voices, which is too low for large multi-layer
SoundFonts. DontreeCrab defaults to **256 voices** (the library maximum) and lets
you lower it if the CPU cannot keep up.

The SoundFont buffer defaults to **0 = driver default**. The manual range is
**10–100 ms**; 20–30 ms is a good balance. Very small values are often rejected
by Windows shared-mode drivers and fall back to the driver default.

## Updates

The player asks GitHub for the latest stable release every time it starts and
shows a small notice when a newer build exists; the notice lists the first
lines of the release notes and can open the release page. The
**About → Program update** row checks on demand, shows download progress and
reports errors when a check or download fails.

An update is installed only when the release publishes both
`DontreeCrab-<version>.zip` and its `.sha256`. The ZIP is downloaded to `%TEMP%`,
verified, and installed by a temporary copy of the program after the player
exits; the new build starts automatically. `soundfonts/`, `soundeffect/` and
`settings.json` are preserved (the playlist is session-only).

## Languages

English and Thai are built in. The UI reads `.po` files directly; no `.mo`
compilation is required. The release package also ships AI-drafted catalogs in
`locales/` for **Japanese** (`ja.po`), **Simplified Chinese** (`zh.po`),
**Korean** (`ko.po`), **Lao** (`lo.po`), **Vietnamese** (`vi.po`),
**Indonesian** (`id.po`) and **Malay** (`ms.po`), 2,684 messages each.
Choose the language in Settings → General → **Language**; missing entries fall
back to English.

`locales/dontreecrab.pot` is the template. Copy it to `locales/<code>.po`, fill
the `msgstr` lines, keep the `{}` placeholders, and place the file in one of:

```
locales/ next to DontreeCrab.exe
locales/ in the working directory
%APPDATA%\DontreeCrab\DontreeCrab\config\locales
```

Then restart and choose the language in Settings → General → **Language**.
Missing entries fall back to English.

## Formats

### KAR

A Standard MIDI File (`.kar`) with lyric meta events. DontreeCrab reads `@T`
(title), `@I` (artist), lyric events and `@INTRO` / `@SOLO` / `@OUTTRO` control
markers. Only the three control markers are hidden.

### NCN

Nick Karaoke's three parallel files:

```
NCN/Song/1/00001.mid
NCN/Lyrics/1/00001.lyr
NCN/Cursor/1/00001.cur
```

The `.lyr` file is Windows-874/UTF-8 text with a four-line header (title,
artist, key, blank) followed by lyric lines. The `.cur` file contains one
little-endian `u16` per displayed character, terminated by `0xFFFF`; a value `v`
maps to `tick = v * (division / 24)`.

### KMID

A Standard MIDI File with an embedded `LyrHdr` text event. The payload is
`LyrHdr` + one version character + Base64(zlib(XML)). DontreeCrab converts the
word-level lyric cursor into timed lyric lines.

### MKC

An open ZIP-based container (`.mkc`) with a stored `mimetype`, a UTF-8
`manifest.json`, timed `lyrics.json`, plain `lyrics.txt` and the original
`song.mid` byte-for-byte. There is no XOR layer and no encryption. The format is
documented in [`docs/MKC-v0.1.md`](docs/MKC-v0.1.md); the converter always
writes results under an `MKC` prefix folder.

### CBK

CBK wraps the NCN `.mid` + `.lyr` + `.cur` trio in one Brotli-compressed,
XOR-obfuscated file (`.cbk`). NCN and CBK sources keep their original
MIDI/lyric/cursor bytes exactly; other MIDI-based sources get generated lyric
and cursor streams so their text and timing survive the round trip. The
**MKC / CBK** page of DontreeCrabTools writes them under a `CBK` prefix folder.

The `.cbk` format belongs to **CarbonKaraoke**
(<https://github.com/SEMET-GH/CarbonKaraoke>), which is freeware but not open
source. DontreeCrab's reader and writer are an independent Rust implementation
written from the `CbkFile` description and the NCN2CBK source the author
provided, and are used with the author's permission. See
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

### MKG (Midi Karaoke OGG)

MKG (`.mkg`) is a ZIP package with `manifest.json`, `song.mid`, a full-mix
`song.ogg` (44.1 kHz stereo Vorbis) and timed lyrics. `replaced_channels`
lists the MIDI channels the audio replaces (channel 10/drums is never
replaced). The **Live/MIDI** button switches between the Ogg mix and the
SoundFont; key and tempo changes apply to both sides together. The format is
documented in [`docs/MKG-v1.md`](docs/MKG-v1.md) and
[`docs/mkg-manifest.schema.json`](docs/mkg-manifest.schema.json).

### GTMID (Guitar Live OGG)

GTMID (`.gtmid`) is a guitar-focused MKG: one MIDI file, timed lyrics and one
to three Ogg guitar layers that replace the fixed General MIDI programs 25–32
(nylon/steel/electric guitars and harmonics). Each filled layer has its own
mixer strip (`GTMID 1`–`GTMID 3`). See [`docs/GTMID-v1.md`](docs/GTMID-v1.md).

### MP4

MP4 (and audio-only MP4) plays as a song with its own **MP4** mixer strip and
automatic background video when a video track is present (the video follows
key/tempo speed changes and pauses/seeks with playback). The **MP4 Metadata
Editor** edits title, artist, key, BPM, language, year, creator and audio mode
(stereo, or dual-mono with the vocal on the left or right).

### MKP (Midi Karaoke Pack)

MKP is an open ZIP archive holding many MIDI-based karaoke songs (NCN, KMID,
MIDI, KAR, MKC, CBK, MKG, GTMID) with a UTF-8 `manifest.json`. The **MKP** tab
of DontreeCrabTools creates packs; **Song Data → Add a song** (or dropping a
`.mkp` file) lists the songs inside and extracts selected songs into their
format folders. See [`docs/MKP-v1.md`](docs/MKP-v1.md).

### MP3

Karaoke MP3s keep the KMID lyric document in the ID3 `TEXT` frame (`LyrHdr` +
Base64 + zlib XML); DontreeCrab reads the same word-level timings as KMID.
Ordinary MP3s without that payload also play, without lyrics. The vocal side of
dual-mono files is detected automatically, speed uses WSOLA time stretching and
key changes resample the mix; the decoded audio feeds its own **MP3** mixer
strip. MP3 playback needs no SoundFont (a built-in silent font is used).

### MIDI

Any other Standard MIDI File plays normally and is labelled `MIDI Common` when
no karaoke markers are found.

### Copy-protected headers

Some old authoring tools replaced the four-byte `MThd` magic with arbitrary
text (for example `Lock`) to stop the file opening in sequencers. DontreeCrab
checks that the rest of the header and the first `MTrk` chunk are intact and
repairs the magic **in memory only** when opening the file. The original file is
never modified. This is intended for interoperability with files the user
already owns.

## Mixer and plug-ins

The mixer opens as its own always-on-top window:

- 16 channel strips, eight insert buses, four send returns and a fixed master.
  Faders run 0–200 (100 = unity); mute/solo, pan, stereo meters and editable
  names are per strip.
- Each strip has a four-band parametric EQ, a stereo-linked compressor and a
  spectrum view, plus eight VST insert slots and sends A–D.
- VST2 and VST3 plug-ins load in-process; 32-bit VST2 plug-ins run in the
  bundled `vst-host32.exe` helper so both bitnesses can be mixed in one chain.
  Plug-in editors open in their own window and state is saved with the mixer
  preset.
- Automation can be written and read against the song timeline; curves are
  stored per song path in `settings.json`.
- Pan controls on strips and insert/send buses, direct SoundFont selection per
  channel, per-strip custom icons, channel FX presets and a Drum Humanize
  system (weight and timing for drums and percussion, with Cowbell and
  first-bar kick locks).
- The master strip shows a 4x oversampled true-peak read-out and 7.1 output
  channel placements are configurable.

## MIDI Controller sound effects

The MIDI Controller panel has eight one-shot sound-effect buttons and a yellow
STOP button. Put up to eight WAV, MP3 or OGG files in the `soundeffect` folder
next to `DontreeCrab.exe` (the release zip ships the folder with a README).
Files are assigned to buttons 1–8 in file-name order, so numeric prefixes keep
the order predictable; extra files are ignored and empty slots stay dimmed.

The first press decodes and caches the file. Pressing another button fades the
current effect out and starts the new one; pressing the same button restarts it
from the beginning; STOP fades it out. Effects keep playing while a song is
paused, are not muted by Drum Solo, and feed the **SFX** mixer strip after MP3.

## Dual-screen display

With a second monitor connected, choose **Dual screen** to open a borderless,
display-only window that fills that monitor. The **Window** submenu groups
**Swap screens**, **Lyrics display**, **Chords display** and the secondary
playlist/search panel; the assignment is remembered for the next launch. On a
one-monitor machine the entry shows a message instead.

## Chord display and editor

Chord symbols written in MIDI text events become a five-box bar display; `%`
repeats the previous chord, chords sharing a bar are joined with `|`, empty
bars show `-`, and the panel follows the key transpose.

`chord-editor` is a small standalone editor for those symbols. It shows two
bars per row, plays through the same SoundFont engine, can guess chords from
the notes, and writes one Text/Marker event per filled cell (saving replaces
its own `Chords made with DontreeCrab Chord Editor` track). Keys: arrows move
the selection, `F5`/`F6` play/pause and stop, `F7`/`F8` move a bar,
`Page Up`/`Page Down` change page, `Ctrl+Z`/`Ctrl+Y` undo/redo, `Ctrl+S` save.

## Playlist and library

The playlist is **session-only**: it clears when the player closes, and a
`playlist.json` left by an older build is removed. **Import playlist…** /
**Export playlist…** read and write the same JSON format.

The SQLite library indexes the configured folders (up to six levels), reuses
rows whose size and modification time are unchanged, records missing files and
keeps timestamped backups. The **Song Data** window loads it on a worker thread
and releases the caches when it closes.

## Tools

`DontreeCrabTools` bundles the converters:

- **MKC / CBK** — build `.mkc` or `.cbk` from NCN, KMID, KAR, MIDI, MKC or MKG.
- **MKG** — pack a MIDI/MKC/CBK source with an Ogg full mix.
- **GTMID** — pack a source with one to three guitar Ogg layers.
- **MKP** — pack many songs into one MKP archive (large packs over 1 GB with
  tens of thousands of songs are supported).
- **KMID Info** — inspect KMID metadata, lyrics and embedded audio, including
  MP3 and MP4 files.

The MKP and KMID Info pages use the same card, file-row, action-button and log
layout as the MKC/CBK, MKG and GTMID pages.

Standalone applications in the package: `lyrics-editor` (lyrics, timing and
chords), `chord-editor`, `mp4-metadata` (MP4 tags and preview), the `mkc`
CLI, `mkg-pack` and the `dontreecrab-decoder` library crate for reading MKC,
MKG, GTMID and MKP packages.

The `mkg-pack` CLI shares the same packer:

```powershell
cargo run -p mkg-pack --bin mkg-pack -- pack "Songs\song.mid" --audio "Songs\song.ogg" --out "Songs\song.mkg"
cargo run -p mkg-pack --bin mkg-pack -- validate song.mkg
cargo run -p mkg-pack --bin mkg-pack -- inspect song.mkg
```

## Usage notice

The first launch shows a **Things to know** notice with the same usage terms as
**About → License**, then the first-time setup (SoundFont and song folders).
Tick "Don't show this again" and press "I understand" to stop it.

## Testing

```sh
cargo test --workspace
```

The audio tests use any `.sf2` found next to the executable or in `soundfonts/`
or `$KARAOKE_SF2`, and skip cleanly when none is present. The MIDI fixtures
under `testdata/` are synthetic and safe to redistribute.

## Packaging

```sh
powershell -ExecutionPolicy Bypass -File scripts/build-release.ps1
```

This creates `dist/DontreeCrab-<version>.zip` with the player, DontreeCrabTools,
the `mkc` CLI, `mkg-pack`, the chord editor, lyrics editor, MP4 Metadata
Editor, `vst-host32.exe`, `ffmpeg.exe` (fetched with `scripts/fetch-ffmpeg.ps1`
when missing), rhythm files, README, format specifications, translation
catalogs, font licenses, `THIRD_PARTY_NOTICES.md`, `licenses/` and
`soundfonts/microgm.sf2` with its WTFPL text.

## Project layout

```
crates/
├─ core/               karaoke_player library
│  ├─ src/
│  │  ├─ model.rs      Song, LyricLine, Syllable, TimedEvent
│  │  ├─ tempo.rs      TempoMap: MIDI tick ↔ microseconds
│  │  ├─ midi.rs       SMF parsing and header repair
│  │  ├─ text.rs       UTF-8 / Windows-874 decoding
│  │  ├─ lyrics.rs     syllable list → timed lyric lines
│  │  ├─ kar.rs        KAR metadata + lyric extraction
│  │  ├─ kmid.rs       embedded LyrHdr XML lyrics
│  │  ├─ ncn.rs        .lyr/.cur loader
│  │  ├─ mkc.rs        MKC package read/write
│  │  ├─ cbk.rs        CBK package read/write
│  │  ├─ mkg.rs        MKG package read/write
│  │  ├─ gtmid.rs      GTMID package read/write
│  │  ├─ mp3.rs        ID3 LyrHdr lyrics for MP3
│  │  ├─ mp4.rs        MP4 metadata and video detection
│  │  ├─ mkp.rs        MKP song pack read/write
│  │  ├─ loader.rs     format sniffing
│  │  ├─ soundfont.rs  .sf2 discovery
│  │  ├─ library.rs    SQLite song database
│  │  ├─ i18n.rs       runtime .po catalogs
│  │  └─ audio/
│  │     ├─ player.rs  synth + event scheduler + transport
│  │     ├─ mixer.rs   strips, buses, sends, automation
│  │     ├─ vst3.rs    VST3 plug-in hosting
│  │     ├─ vst32.rs   32-bit VST2 helper bridge
│  │     ├─ media.rs   MP3/MKG/GTMID audio sources
│  │     ├─ output.rs  cpal output stream
│  │     └─ wav.rs     offline render
│  ├─ tests/           integration tests
│  └─ examples/        melody and SoundFont inspection tools
├─ player/             dontreecrab desktop app
│  ├─ build.rs         Windows icon and resources
│  └─ src/
│     ├─ main.rs       CLI (info / dump / lyrics / play / render)
│     ├─ gui.rs        eframe/egui player
│     ├─ update.rs     GitHub release check and updater host
│     ├─ displays.rs   dual-screen windows
│     ├─ icons.rs      embedded Lucide icon font
│     └─ assoc.rs      Windows file associations
├─ decoder/            standalone package decoder library (dontreecrab-decoder)
└─ tools/
   ├─ mkc/             mkc CLI
   ├─ mkc-gui/         MKC converter GUI
   ├─ converter/       DontreeCrabTools (MKC / CBK / MKG / GTMID / MKP / KMID Info)
   ├─ mkg-pack/        MKG pack/validate/inspect CLI
   ├─ chord-editor/    chord symbol editor
   ├─ lyrics-editor/   lyrics, timing and chord editor
   ├─ mp4-metadata/    MP4 Metadata Editor
   ├─ vst-host32/      32-bit VST2 host process
   └─ vst-test-plugin/ test plug-in

testdata/               synthetic fixtures
assets/ logo/ locales/  shared assets
```

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Bug reports and pull requests are
welcome. Please do not attach copyrighted karaoke files, lyrics, SoundFonts, or
screenshots containing commercial lyrics.

## License

MIT. See [LICENSE](LICENSE).

Third-party assets and dependencies are listed in
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). The embedded fonts are
distributed under the SIL Open Font License 1.1 (Sarabun, E1234) and the ISC
License (Lucide). The only SoundFont in the package is microGM, distributed
under the WTFPL 2.0 (`licenses/WTFPL-2.0-microgm.txt`). No karaoke song is
included.
