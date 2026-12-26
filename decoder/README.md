# DontreeCrab Format Decoder

Standalone Rust decoder for the DontreeCrab karaoke container formats:

| Format | Extension | MIME type | Contents |
|---|---|---|---|
| **MKC** | `.mkc` | `application/mkc+zip` | manifest, Standard MIDI File, timed/plain lyrics |
| **MKG** | `.mkg` | `application/vnd.dontreecrab.mkg+zip` | manifest, MIDI, full-mix Ogg Vorbis, lyrics |
| **GTMID** | `.gtmid` | `application/vnd.dontreecrab.gtmid+zip` | manifest, MIDI, 1–3 Ogg guitar layers, lyrics |
| **MKP** | `.mkp` | `application/vnd.dontreecrab.mkp+zip` | pack manifest and many MIDI-based songs (original files) |

This folder is a self-contained Cargo package with no dependency on the player,
GUI, synthesizer or audio stack. Copy the `decoder/` folder into another Rust
project and add it as a path dependency:

```toml
[dependencies]
dontreecrab-decoder = { path = "../decoder" }
```

It only depends on `flate2`, `serde` and `serde_json`.

## Usage

```rust
use std::path::Path;
use dontreecrab_decoder::{Format, Manifest, decode_file};

fn main() -> Result<(), dontreecrab_decoder::DecodeError> {
    let package = decode_file(Path::new("song.mkg"))?;
    let info = package.metadata();
    println!("{} [{}] - {} ({} ms)", info.title, package.format, info.artist, info.duration_ms);

    // Raw Standard MIDI File bytes.
    std::fs::write("song.mid", &package.midi)?;

    // Timed lyrics are already parsed (and the raw JSON is kept too).
    if let Some(lyrics) = &package.lyrics {
        for line in &lyrics.lines {
            println!("{:>8} us  {}", line.start_us, line.text);
        }
    }

    // MKG: one full-mix track. GTMID: one track per audio slot, in manifest order.
    for track in &package.audio {
        println!("{}: {} ({} bytes)", track.entry, track.codec, track.data.len());
    }

    if let Manifest::Mkg(manifest) = &package.manifest {
        let _replaced_midi_channels = manifest.replaced_mask();
    }
    let _ = Format::Mkg;
    Ok(())
}
```

`decode_bytes(&bytes)` does the same from memory. The package is identified by
its ZIP `mimetype` entry, so the caller does not need to trust the extension.

### MKP song packs

An `.mkp` file is a **Midi Karaoke Pack**: one ZIP archive holding many
MIDI-based songs (NCN, KMID, MIDI, KAR, MKC, CBK, MKG and GTMID). Decode it
with the `mkp` module instead of the single-song `decode_file` / `decode_bytes`:

```rust
use std::path::Path;
use dontreecrab_decoder::{decode_bytes, mkp};

fn main() -> Result<(), dontreecrab_decoder::DecodeError> {
    let pack = mkp::decode_file(Path::new("songs.mkp"))?;
    println!("{} songs (MKP v{})", pack.songs.len(), pack.manifest.version);
    for entry in &pack.songs {
        println!(
            "{} [{}] {} - {}",
            entry.song.code, entry.song.format, entry.song.title, entry.song.artist
        );
        for file in &entry.files {
            println!("  {} ({} bytes)", file.entry, file.data.len());
        }
        // Single-file MKC/MKG/GTMID songs can be decoded from their bytes.
        if matches!(entry.song.format.as_str(), "mkc" | "mkg" | "gtmid")
            && let Some(file) = entry.files.first()
        {
            let song = decode_bytes(&file.data)?;
            println!("  decoded as {}", song.format);
        }
    }
    for (name, bytes) in &pack.extra_entries {
        println!("extra entry: {name} ({} bytes)", bytes.len());
    }
    let _ = mkp::MkpManifest::default();
    Ok(())
}
```

`mkp::decode_bytes(&bytes)` works from memory. `MkpPack` contains the parsed
`MkpManifest`, the original `manifest.json` bytes, one `MkpSongEntry` per song
in manifest order (metadata plus `MkpFile { entry, data }` files), and any
unreferenced archive entries in `extra_entries`. Manifest validation rejects
wrong `format`/`version`, unsupported song formats, duplicate `(code, format)`
songs, unsafe or duplicate entry paths and missing file entries.

### What you get

- `format`: `Format::Mkc`, `Format::Mkg` or `Format::Gtmid` (single-song
  packages). MKP packs use the `mkp` module and `MkpPack` instead.
- `manifest`: typed manifest matching the published spec.
- `metadata()`: common fields (`code`, `title`, `artist`, `key`, `language`,
  `tempo`, `duration_ms`, `ticks_per_quarter`, `track_count`, `vocal_channel`,
  `created_by`).
- `midi`: untouched Standard MIDI File bytes.
- `lyrics` / `lyrics_json` / `lyrics_text`: parsed timed lyrics plus the raw
  files when present.
- `audio`: untouched Ogg Vorbis payload(s) with their manifest metadata;
  `AudioTrack::slot` is `Some(0..=2)` for GTMID layers and `None` for the MKG
  full mix.
- `extra_entries`: any unknown/future ZIP entries, preserved byte-for-byte.

The decoder reads ZIP32 and ZIP64 archives through the central directory (so
common ZIP writers using data descriptors work), supports stored/deflate
entries, checks CRC32 and rejects encrypted and multi-disk archives.

## Try it

```text
cargo test --manifest-path decoder/Cargo.toml
cargo run --manifest-path decoder/Cargo.toml --example extract -- song.mkg out-dir
cargo run --manifest-path decoder/Cargo.toml --example extract -- songs.mkp out-dir
```

`extract` prints the metadata and can write `song.mid`, `lyrics.json`,
`lyrics.txt` and the Ogg audio entries into a folder. For MKP it lists every
packed song and can extract all of the pack's original files (and decode any
nested MKC/MKG/GTMID song when written).

## Format specifications

- [MKC v0.1](https://github.com/PCXzaKittiphoom/DontreeCrab/blob/main/docs/MKC-v0.1.md)
- [MKG v1](https://github.com/PCXzaKittiphoom/DontreeCrab/blob/main/docs/MKG-v1.md)
- [GTMID v1](https://github.com/PCXzaKittiphoom/DontreeCrab/blob/main/docs/GTMID-v1.md)
- [MKP v1](https://github.com/PCXzaKittiphoom/DontreeCrab/blob/main/docs/MKP-v1.md)

## License

MIT — see `LICENSE`.
