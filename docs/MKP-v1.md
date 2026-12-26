# MKP v1 — Midi Karaoke Pack

MKP is an open, single-file ZIP archive that groups many MIDI-based karaoke
songs in one `.mkp` file. It is designed for backup, sharing and bulk import.
MKP is **not** encrypted and has no DRM; the file is an ordinary ZIP archive
and can be inspected with any ZIP tool.

- Extension: `.mkp`
- MIME type: `application/vnd.dontreecrab.mkp+zip`
- Manifest format: `MKP`
- Current version: `1`
- Reference implementation: `karaoke_player::mkp`
- Standalone decoder: `dontreecrab_decoder::mkp` (`mkp::decode_file` / `mkp::decode_bytes`)
- Packer: **MKP** tab of `DontreeCrabTools`
- Note: `.mkp` was historically a working name for **MKG** (Midi Karaoke PCM);
  MKG now uses `.mkg` and `application/vnd.dontreecrab.mkg+zip`. A new MKP
  file is identified by its own MIME/value and old `.mkp` MKG files are
  rejected by the MKP reader.

## 1. Archive layout

An MKP file is a standard ZIP archive. A v1 writer must write these entries:

| Entry | Required | Compression | Meaning |
|---|---|---|---|
| `mimetype` | yes | stored | exactly `application/vnd.dontreecrab.mkp+zip`, no trailing newline; first entry |
| `manifest.json` | yes | deflate or stored | UTF-8 metadata and song file list |
| `songs/...` | yes | stored or deflate | original song files grouped per song |

Readers ignore unknown entries and must reject a package with the wrong
`mimetype`, missing `manifest.json`, unsupported manifest version/format or a
manifest file entry that is missing from the ZIP. Entry paths must be
relative, use `/`, contain no `..`, drive/colon or backslash, and must not be
duplicated. Extraction writes only entries listed in the manifest.

ZIP64 is supported for archives/entries/offsets over 4 GiB. Extraction is
streamed from disk entry-by-entry; the whole archive is never loaded into
memory. Small entries may be deflated; large/audio-containing package files
are stored unchanged with CRC verification.

## 2. Supported song formats

Each song has one `format` value:

| `format` | Contents |
|---|---|
| `ncn` | primary `.mid`/`.midi` plus `.lyr` and `.cur` companions (3 files) |
| `kmid` | KMID `.mid`/`.midi` with embedded `LyrHdr` lyrics |
| `midi` | plain Standard MIDI File |
| `kar` | `.kar` MIDI karaoke |
| `mkc` | `.mkc` MIDI Karaoke Container file |
| `cbk` | `.cbk` CarbonKaraoke Bundle file |
| `mkg` | `.mkg` Midi Karaoke OGG package |
| `gtmid` | `.gtmid` Guitar Live OGG package |

MP3 and MP4 are not supported in MKP v1 because MKP is for MIDI-based songs.
Package formats are stored as their original single file; MKP does not
unpack them.

## 3. Manifest

`manifest.json` is UTF-8 JSON with this shape:

```json
{
  "format": "MKP",
  "version": 1,
  "songs": [
    {
      "code": "12345",
      "format": "ncn",
      "title": "Song title",
      "artist": "Artist",
      "key": "C",
      "tempo": 120.0,
      "bars": 32,
      "duration_ms": 215000,
      "language": "th",
      "vocal_channel": 9,
      "year": 2026,
      "creator": "Maker",
      "lyr_preview": "First lyric line",
      "files": [
        "songs/12345/12345.mid",
        "songs/12345/12345.lyr",
        "songs/12345/12345.cur"
      ]
    }
  ]
}
```

- `code` + `format` must be unique in one pack.
- `files` is non-empty and lists archive entries for that song; the first
  primary MIDI/package file comes first for NCN/MIDI formats.
- Optional metadata fields default when absent.
- NCN files should contain one `.mid`/`.midi`, one `.lyr` and one `.cur`.

## 4. Import behaviour in DontreeCrab

**Song Data → Add a song**: choose **MKP** in **File type**, press **Open** and
pick a `.mkp` file. The window lists every song in the manifest. Pressing
**Add** extracts selected songs into the configured format folders:

- NCN uses its three parallel trees under the configured NCN root, each
  grouped by the first character of the code (`0-9`/`A-Z`):
  `NCN/Song/<letter>/<code>.mid`, `NCN/Lyrics/<letter>/<code>.lyr`,
  `NCN/Cursor/<letter>/<code>.cur`.
- Every other format uses `FORMAT/<letter>/<code>.<ext>` preserving the
  original extension (for example `KAR/A/acb123.kar`, `KMID/M/12345.mid`,
  `MKG/G/...mkg`).

The extracted songs are inserted into `library.sqlite` automatically;
duplicate `(code, format)` rows are skipped. Destination files are never
overwritten, and a failed extraction removes partial files.

**Drag & drop**: dropping a `.mkp` file onto the player opens the Add a song
window with its manifest list loaded. Other dropped files keep the normal
playlist behaviour.

## 5. License

MIT (documentation and reference code), same as the rest of DontreeCrab.
