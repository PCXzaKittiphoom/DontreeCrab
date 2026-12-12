# GTMID v1 — Guitar Live OGG

GTMID is a single-file karaoke container for live guitar stems. It is based on
the MKG ZIP container, but the audio replaces a **fixed set of General MIDI
guitar programs** instead of user-selected MIDI channels.

- Extension: `.gtmid`
- MIME type: `application/vnd.dontreecrab.gtmid+zip`
- Current version: `1`
- Reference implementation: `karaoke_player::gtmid`

## Container

```text
mimetype                 stored, "application/vnd.dontreecrab.gtmid+zip"
manifest.json            deflated, UTF-8 JSON
lyrics.json              deflated, same document as MKC/MKG
lyrics.txt               deflated, UTF-8 plain lyrics
song.mid                 deflated, original Standard MIDI File
audio1.ogg               stored, Ogg Vorbis
audio2.ogg               stored, optional
audio3.ogg               stored, optional
```

A package contains **1–3 audio slots**. All present slots play together; they
are layers of the same live guitar performance. Empty slots are simply omitted,
but the chosen slot numbers are preserved: Audio 1 and Audio 3 become
`audio1.ogg` and `audio3.ogg`, and the player keeps them on the GTMID 1 and
GTMID 3 mixer strips.

## Fixed replacement rule

The audio replaces these General MIDI programs (1-based):

| Program | Instrument |
|--------:|------------|
| 25 | Acoustic Guitar (nylon) |
| 26 | Acoustic Guitar (steel) |
| 27 | Electric Guitar (jazz) |
| 28 | Electric Guitar (clean) |
| 29 | Electric Guitar (muted) |
| 30 | Overdriven Guitar |
| 31 | Distortion Guitar |
| 32 | Guitar Harmonics |

MIDI program-change values are 0-based, so the reader checks **24–31**.
The rule is applied per note-on from the channel's current program: a channel
that switches from guitar to another program keeps playing the other
instrument. Channel 10 (drums) is unaffected.

The packer does not modify the MIDI file; the player filters notes while the
Live mode is on. A future MIDI mode can play the original guitar notes from the
SoundFont and mute the Ogg stems.

## Manifest

```json
{
  "format": "GTMID",
  "version": 1,
  "code": "00001",
  "title": "Song title",
  "artist": "Artist",
  "key": "F#m",
  "language": "th",
  "tempo": 136.0,
  "duration_ms": 194594,
  "ticks_per_quarter": 384,
  "track_count": 12,
  "created_by": "DontreeCrab",
  "guitar_programs": [25, 26, 27, 28, 29, 30, 31, 32],
  "sections": {
    "midi": "song.mid",
    "lyrics": "lyrics.json",
    "lyrics_text": "lyrics.txt"
  },
  "audio_slots": [
    {
      "entry": "audio1.ogg",
      "label": "Audio 1",
      "codec": "vorbis",
      "sample_rate": 44100,
      "channels": 2,
      "duration_ms": 194594,
      "offset_ms": 0,
      "tempo_locked": true
    }
  ]
}
```

## Validation

- Version must be 1.
- `guitar_programs` must be exactly 25–32.
- `audio_slots` must contain 1–3 entries with unique names.
- Every audio entry must be Ogg Vorbis, 44.1 kHz, stereo.
- `song.mid`, lyrics and every listed audio entry must exist in the archive.

## Packing

`gtmid::pack_song` accepts MIDI, KAR, KMID, MKC and CBK sources. MKC/CBK
provide their embedded MIDI; the other formats are read directly. MP3, MKG and
GTMID are rejected as sources because they already contain audio.

## Playback

- Any combination of the three slots may be present (1–3). Every present slot
  plays and is summed with the others.
- In **Live** mode, notes on channels whose current program is 25–32
  (0-based 24–31) are muted and the Ogg layers play instead. Switching back to
  **MIDI** restores the SoundFont guitars.
- Each layer feeds its own mixer strip (`GTMID 1`, `GTMID 2`, `GTMID 3`),
  shown directly after the MKG strip. The strips carry the same fader, pan,
  mute, solo, sends, bus routing, inserts and EQ/COMP as every other channel.
- `gtmid_folder` is the library root used for scanning and the GTMID filter in
  the player and Song Data window.
