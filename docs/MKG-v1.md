# MKG v1 — Midi Karaoke OGG

MKG is an open, single-file container for a MIDI karaoke song whose
instrumental is provided as a full-mix **Ogg Vorbis** track. The MIDI file and
the audio always share one timeline, so a player can switch between the
SoundFont arrangement and the recorded mix without re-syncing anything.

MKG is **not** encrypted and has no DRM. The file is an ordinary ZIP archive
and can be inspected with any ZIP tool.

- Extension: `.mkg`
- MIME type: `application/vnd.dontreecrab.mkg+zip`
- Current version: `1`
- Reference implementation: `karaoke_player::mkg`
- Packer: `mkg-pack` (`crates/tools/mkg-pack`), CLI and GUI
- License: MIT (documentation and reference code)

> **Naming:** v1 was previously called MKP (Midi Karaoke PCM). The format is
> now MKG and uses the `.mkg` extension, the `MKG` manifest value and the
> `application/vnd.dontreecrab.mkg+zip` MIME type. `.mkp` files are no longer
> accepted.

## 1. Archive layout

An MKG file is a ZIP archive. A v1 writer must write these entries:

| Entry | Required | Compression | Meaning |
|---|---|---|---|
| `mimetype` | yes | stored | exactly `application/vnd.dontreecrab.mkg+zip`, no trailing newline |
| `manifest.json` | yes | deflate or stored | UTF-8 metadata and channel mapping |
| `song.mid` | yes | deflate or stored | Standard MIDI File |
| `song.ogg` | yes | stored | full-mix Ogg Vorbis audio |
| `lyrics.json` | recommended | deflate or stored | UTF-8 timed lyrics |
| `lyrics.txt` | optional | deflate or stored | UTF-8 plain lyrics |

`mimetype` must be the first entry and must not be compressed. Readers must
ignore unknown entries. They must reject a package that is missing
`manifest.json`, `song.mid` or `song.ogg`, or whose `mimetype` has the wrong
value.

The Ogg entry is stored uncompressed because Ogg Vorbis is already compressed;
deflating it again only costs CPU and slightly increases the size.

ZIP32 limits apply in v1: each entry must be smaller than 4 GiB.

## 2. Audio requirements

MKG v1 defines a deliberately small audio target:

- **Codec:** Ogg Vorbis only. Ogg Opus, MP3, FLAC and WAV are not valid audio
  entries.
- **Sample rate:** 44100 Hz.
- **Channels:** stereo (2), normal stereo. There is no dual-mono vocal split.
- **Bitrate (recommended):** about **64 kbps** nominal, roughly 0.5 MB per
  minute of audio. This is a recommendation, not a hard rule: a v1 reader must
  still play a Vorbis stream at other bitrates. `mkg-pack` shows the actual
  bitrate and notes when it is far from 64 kbps.
- **Content:** one full-length instrumental mix. It is not split into stems and
  it must not contain the drum kit; the drum channel always comes from the
  MIDI file.
- **Length:** the audio is the authoritative song length. The MIDI and audio
  should normally end together; when they differ, players must stop at the end
  of the Ogg stream, not at the MIDI bar line. Writers should warn when the
  difference is larger than 20 ms.
- **Tempo:** the audio tempo matches the MIDI tempo. It is not time-stretched
  on disk.

A player may still open a file whose audio does not meet these rules, but a
conforming writer must produce a file that does.

## 3. `manifest.json`

```json
{
  "format": "MKG",
  "version": 1,
  "code": "SONG0001",
  "title": "Sample Title",
  "artist": "Sample Artist",
  "key": "C",
  "language": "en",
  "tempo": 120.0,
  "duration_ms": 215000,
  "ticks_per_quarter": 480,
  "track_count": 8,
  "vocal_channel": null,
  "created_by": "DontreeCrab MKG 0.2.0",
  "sections": {
    "midi": "song.mid",
    "lyrics": "lyrics.json",
    "lyrics_text": "lyrics.txt",
    "audio": "song.ogg"
  },
  "audio": {
    "codec": "vorbis",
    "sample_rate": 44100,
    "channels": 2,
    "duration_ms": 215000,
    "offset_ms": 0,
    "tempo_locked": true,
    "replaced_channels": [1, 2, 3, 4, 5, 6, 7, 8, 9, 11, 12, 13, 14, 15, 16],
    "drum_channel": 10
  }
}
```

Field rules:

- `format` is always `"MKG"`.
- `version` is the major version. Readers must reject versions they do not
  understand.
- `code`, `title` and `artist` may be empty strings but should be present.
- `key`, `language` and `vocal_channel` may be `null`.
- `language` uses the same primary subtags as MKC (`th`, `en`, `ja`, `zh`,
  `ko`, `vi`, `lo`).
- `tempo` is beats per minute.
- `duration_ms` is the song length in milliseconds and should follow the audio
  length. When the MIDI and audio ends differ, the player uses the audio end.
- `ticks_per_quarter` is the MIDI division (PPQN).
- `created_by` is informational.
- `sections` maps logical sections to entry names. Readers must use these
  names rather than assuming fixed names.
- `audio.codec` is `"vorbis"`.
- `audio.sample_rate` is `44100`.
- `audio.channels` is `2`.
- `audio.offset_ms` is the audio offset relative to the MIDI. MKG v1 writers
  must write `0`.
- `audio.tempo_locked` is `true`.
- `audio.drum_channel` is the 1-based MIDI drum channel, always `10` in v1.
- `audio.replaced_channels` is a list of 1-based MIDI channels replaced by the
  audio. When the field is omitted, it means every channel from 1 to 16 except
  the drum channel. Channel 10 must never appear in the list.

All text in `manifest.json` is UTF-8 with no BOM.

`lyrics.json` uses the same timed-lyrics document as MKC
(`format: "mkc-lyrics"`, `time_unit: "us"`, `lines[].start_us/end_us` and
syllables). A writer may copy that file from an MKC package unchanged.

## 4. Channel mapping

MIDI channels are numbered **1–16** in the manifest and in the packer UI, which
matches the labels musicians see in a DAW. Internally a player converts a
1-based channel `n` to the 0-based bit `n - 1`.

`replaced_channels` describes the **Live** mode mix:

- A channel in the list has its note events muted while the audio plays.
- A channel not in the list still plays from the SoundFont.
- **Channel 10 (drums) is never replaced.** It always plays from the MIDI
  file, which is why the Ogg mix must not contain drums.

Example: the audio replaces the piano, bass and guitars, while the drum part
and a guide melody still come from MIDI:

```json
"replaced_channels": [1, 2, 3, 4, 5, 6, 7, 8, 9, 11, 12, 13, 14, 15, 16]
```

Example: the audio replaces only the melody channel:

```json
"replaced_channels": [5]
```

A player should offer three states per channel when authoring:

- `replace` — channel is in `replaced_channels`
- `layer` — the audio plays and the MIDI channel also plays
- `off` — the audio stem for that channel is not used (not applicable to the
  single full-mix MKG v1 track; kept for future stem extensions)

For MKG v1 only `replace` and "not replaced" exist.

## 5. Playback model

An MKG song has two modes:

### Live mode

- Decode `song.ogg` and mix it through the player's audio mixer.
- Process the MIDI events normally, but skip note-on/note-off events on every
  channel in `replaced_channels`.
- Keep channel 10 (drums) on the SoundFont side.
- The audio and MIDI advance from one shared clock.

### MIDI mode

- Mute `song.ogg`.
- Play every MIDI channel from the SoundFont.
- `replaced_channels` has no effect.

Changing key or tempo during playback must change both sides together:

- Key: transpose MIDI and pitch-shift the Ogg audio by the same number of
  semitones, keeping the duration.
- Tempo: speed up/slow down the MIDI timeline and time-stretch the Ogg audio
  by the same factor.

These live changes are **not** written back to the file.

### Keeping the time base

The decoded Ogg stream is the master clock. A player should accumulate the
**exact song time consumed by every output frame** (including the frames around
a BPM/key change) and advance the MIDI position by that amount. Multiplying a
whole audio block by one speed value is not enough: a rate change can happen in
the middle of a block, and the small error would accumulate when the user
drags the BPM or key control.

The reference implementation behaves like this:

1. `MediaSource` accumulates `content_time_us` per output frame.
2. The player reads the value before and after an audio block.
3. The MIDI position is set to `position_before + consumed_time`.
4. MIDI events inside the block are split using the average rate of that
   block, so note timing stays sample-accurate up to the block boundary.

Key changes use pitch-shifting plus time-stretching, so the duration does not
change. Tempo changes use the time-stretcher only. If an extreme BPM/key
combination reaches the stretcher's limit, both the audio and the MIDI clock
follow the achieved rate together, so they never drift apart.

The time-stretcher must **not** be reset when the BPM or key changes. Reset it
only after a seek. Clearing its buffers discards audio that has already been
decoded, makes the song jump forward at every change, and returning to the
original BPM/key cannot undo that jump.

When MIDI mode is active the Ogg track is paused. Switching back to Live seeks
the Ogg decoder to the current MIDI position before it becomes audible.

MIDI editing is not available for MKG songs: the audio and MIDI are a locked
pair. Use the packer to rebuild the file instead.

## 6. Seek and end of song

- Seeking must move the MIDI state (programs, controllers) and the Ogg decoder
  to the same song time.
- The end of the song is the end of the Ogg stream. If the MIDI timeline is a
  little longer or shorter, the audio still decides when the song finishes.
- Pausing and stopping should release MIDI notes and let the audio/mixer tails
  decay naturally.

## 7. Validation

A conforming writer should check, before writing:

1. `song.mid` starts with `MThd`.
2. `song.ogg` starts with `OggS`, is Vorbis (not Opus), is 44100 Hz and has two
   channels.
3. Compare the Ogg duration with the MIDI duration and report a warning when
   they differ by more than 20 ms. This is not an error: the audio end wins.
4. Every entry in `replaced_channels` is in `1..=16`.
5. The drum channel is not listed.
6. `sections` entries exist in the archive.

A conforming reader should:

1. Check the `mimetype`.
2. Check `format` and `version`.
3. Use `sections` to locate files.
4. Ignore unknown entries and unknown manifest fields.
5. Refuse to treat channel 10 as replaced even if a broken file lists it.

## 8. Packer

`mkg-pack` accepts a MIDI/MKC/CBK source plus an Ogg file and writes `.mkg`.

```powershell
# CLI
mkg-pack pack song.mid --audio song.ogg --out song.mkg
mkg-pack pack song.mid --audio song.ogg --replaced 1,2,3,5,8 --out song.mkg
mkg-pack validate song.mkg
mkg-pack inspect song.mkg

# GUI (release dist: DontreeCrabTools.exe, MKG tab)
DontreeCrabTools
```

The GUI exposes one checkbox per MIDI channel. Channel 10 is shown as
`Drums (always MIDI)` and cannot be selected.

## 9. Versioning

- A reader must reject a file whose `version` is greater than the version it
  implements.
- New optional manifest fields may be added in a minor revision; readers must
  ignore fields they do not know.
- Changing the audio codec, channel numbering or the drum rule requires a new
  major version.
