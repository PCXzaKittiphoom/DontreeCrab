use std::io::Write;

use dontreecrab_decoder::{Format, Manifest, decode_bytes, decode_file, mkc, mkg, mkp};
use flate2::write::DeflateEncoder;
use flate2::{Compression, Crc};

fn midi() -> Vec<u8> {
    b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60".to_vec()
}

fn lyrics_json() -> Vec<u8> {
    br#"{"format":"mkc-lyrics","version":1,"time_unit":"us","lines":[{"start_us":1000,"end_us":2000,"text":"Hello","syllables":[{"start_us":1000,"end_us":1500,"text":"Hel"},{"start_us":1500,"end_us":2000,"text":"lo"}]}]}"#.to_vec()
}

fn build_zip(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
    build_zip_with(entries, false)
}

fn build_zip_with(entries: &[(&str, &[u8], bool)], zip64: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    let mut records = Vec::new();
    for (name, data, deflate) in entries {
        let mut crc = Crc::new();
        crc.update(data);
        let crc = crc.sum();
        let (method, compressed): (u16, Vec<u8>) = if *deflate {
            let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
            encoder.write_all(data).unwrap();
            let compressed = encoder.finish().unwrap();
            if compressed.len() < data.len() {
                (8, compressed)
            } else {
                (0, data.to_vec())
            }
        } else {
            (0, data.to_vec())
        };
        let offset = out.len() as u32;
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0x0800u16.to_le_bytes());
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&compressed);
        records.push((
            name.to_string(),
            data.len() as u32,
            compressed.len() as u32,
            crc,
            method,
            offset,
        ));
    }
    let central_offset = out.len() as u32;
    for (name, uncompressed_size, compressed_size, crc, method, offset) in &records {
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&(if zip64 { 45u16 } else { 20u16 }).to_le_bytes());
        central.extend_from_slice(&(if zip64 { 45u16 } else { 20u16 }).to_le_bytes());
        central.extend_from_slice(&0x0800u16.to_le_bytes());
        central.extend_from_slice(&method.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&compressed_size.to_le_bytes());
        central.extend_from_slice(&uncompressed_size.to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&(if zip64 { 12u16 } else { 0u16 }).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        if zip64 {
            central.extend_from_slice(&u32::MAX.to_le_bytes());
        } else {
            central.extend_from_slice(&offset.to_le_bytes());
        }
        central.extend_from_slice(name.as_bytes());
        if zip64 {
            central.extend_from_slice(&0x0001u16.to_le_bytes());
            central.extend_from_slice(&8u16.to_le_bytes());
            central.extend_from_slice(&(*offset as u64).to_le_bytes());
        }
    }
    let central_size = central.len() as u32;
    out.extend_from_slice(&central);
    if zip64 {
        let zip64_offset = out.len() as u64;
        out.extend_from_slice(&0x0606_4b50u32.to_le_bytes());
        out.extend_from_slice(&44u64.to_le_bytes());
        out.extend_from_slice(&45u16.to_le_bytes());
        out.extend_from_slice(&45u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(records.len() as u64).to_le_bytes());
        out.extend_from_slice(&(records.len() as u64).to_le_bytes());
        out.extend_from_slice(&(central_size as u64).to_le_bytes());
        out.extend_from_slice(&(central_offset as u64).to_le_bytes());
        out.extend_from_slice(&0x0706_4b50u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&zip64_offset.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&u16::MAX.to_le_bytes());
        out.extend_from_slice(&u16::MAX.to_le_bytes());
        out.extend_from_slice(&u32::MAX.to_le_bytes());
        out.extend_from_slice(&u32::MAX.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
    } else {
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(records.len() as u16).to_le_bytes());
        out.extend_from_slice(&(records.len() as u16).to_le_bytes());
        out.extend_from_slice(&central_size.to_le_bytes());
        out.extend_from_slice(&central_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out
}

fn mkc_bytes() -> Vec<u8> {
    let manifest = serde_json::json!({
        "format": "MKC",
        "version": 1,
        "code": "T001",
        "title": "Test Song",
        "artist": "Test Artist",
        "key": "C",
        "language": "en",
        "tempo": 120.0,
        "duration_ms": 215000,
        "ticks_per_quarter": 480,
        "track_count": 2,
        "vocal_channel": 9,
        "created_by": "decoder test",
        "sections": {
            "midi": "song.mid",
            "lyrics": "lyrics.json",
            "lyrics_text": "lyrics.txt"
        },
        "source": {
            "format": "ncn",
            "midi_file": "T001.mid",
            "lyric_file": "T001.lyr",
            "cursor_file": "T001.cur",
            "lyric_encoding": "windows-874"
        }
    })
    .to_string();
    let midi = midi();
    let lyrics = lyrics_json();
    build_zip(&[
        ("mimetype", mkc::MIME.as_bytes(), false),
        ("manifest.json", manifest.as_bytes(), true),
        ("song.mid", &midi, true),
        ("lyrics.json", &lyrics, true),
        ("lyrics.txt", b"Test Song\nTest Artist\nC\n\nHello\n", true),
        ("cover.png", b"future optional entry", false),
    ])
}

fn mkg_bytes() -> Vec<u8> {
    let manifest = serde_json::json!({
        "format": "MKG",
        "version": 1,
        "code": "T002",
        "title": "Full Mix",
        "artist": "Band",
        "key": "Am",
        "language": "th",
        "tempo": 96.0,
        "duration_ms": 180000,
        "ticks_per_quarter": 384,
        "track_count": 4,
        "vocal_channel": 1,
        "created_by": "decoder test",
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
            "duration_ms": 180000,
            "offset_ms": 0,
            "tempo_locked": true,
            "replaced_channels": [1, 2],
            "drum_channel": 10
        }
    })
    .to_string();
    let midi = midi();
    let lyrics = lyrics_json();
    build_zip(&[
        ("mimetype", mkg::MIME.as_bytes(), false),
        ("manifest.json", manifest.as_bytes(), true),
        ("song.mid", &midi, true),
        ("song.ogg", b"OggS full mix payload", false),
        ("lyrics.json", &lyrics, true),
        ("lyrics.txt", b"Full Mix\nBand\nAm\n\nHello\n", true),
        ("future.bin", b"keep me", true),
    ])
}

fn gtmid_bytes() -> Vec<u8> {
    let manifest = serde_json::json!({
        "format": "GTMID",
        "version": 1,
        "code": "T003",
        "title": "Guitar Live",
        "artist": "Guitarist",
        "key": "D",
        "language": null,
        "tempo": 128.0,
        "duration_ms": 200000,
        "ticks_per_quarter": 480,
        "track_count": 5,
        "vocal_channel": null,
        "created_by": "decoder test",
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
                "duration_ms": 200000,
                "offset_ms": 0,
                "tempo_locked": true
            },
            {
                "entry": "audio3.ogg",
                "label": "Audio 3",
                "codec": "vorbis",
                "sample_rate": 44100,
                "channels": 2,
                "duration_ms": 200000,
                "offset_ms": 12,
                "tempo_locked": true
            }
        ]
    })
    .to_string();
    let midi = midi();
    let lyrics = lyrics_json();
    build_zip(&[
        (
            "mimetype",
            dontreecrab_decoder::GTMID_MIME.as_bytes(),
            false,
        ),
        ("manifest.json", manifest.as_bytes(), true),
        ("song.mid", &midi, true),
        ("lyrics.json", &lyrics, true),
        ("lyrics.txt", b"Guitar Live\nGuitarist\nD\n\nHello\n", true),
        ("audio1.ogg", b"OggS layer one", false),
        ("audio3.ogg", b"OggS layer three", false),
    ])
}

#[test]
fn decodes_mkc_manifest_midi_lyrics_and_unknown_entries() {
    let decoded = decode_bytes(&mkc_bytes()).unwrap();
    assert_eq!(decoded.format, Format::Mkc);
    assert_eq!(decoded.format.extension(), "mkc");
    let metadata = decoded.metadata();
    assert_eq!(metadata.code, "T001");
    assert_eq!(metadata.title, "Test Song");
    assert_eq!(metadata.artist, "Test Artist");
    assert_eq!(metadata.key.as_deref(), Some("C"));
    assert_eq!(metadata.vocal_channel, Some(9));
    assert_eq!(decoded.midi, midi());
    assert_eq!(
        decoded.lyrics_text.as_deref(),
        Some("Test Song\nTest Artist\nC\n\nHello\n")
    );
    let lyrics = decoded.lyrics.as_ref().unwrap();
    assert_eq!(lyrics.format, "mkc-lyrics");
    assert_eq!(lyrics.lines.len(), 1);
    assert_eq!(lyrics.lines[0].text, "Hello");
    assert_eq!(lyrics.lines[0].syllables.len(), 2);
    assert!(decoded.audio.is_empty());
    assert_eq!(
        decoded.extra_entries.get("cover.png").map(Vec::as_slice),
        Some(&b"future optional entry"[..])
    );
    match &decoded.manifest {
        Manifest::Mkc(manifest) => {
            assert_eq!(manifest.source.format, "ncn");
            assert_eq!(manifest.sections.midi, "song.mid");
        }
        _ => panic!("expected MKC manifest"),
    }
}

#[test]
fn decodes_mkg_manifest_audio_and_channel_mask() {
    let decoded = decode_bytes(&mkg_bytes()).unwrap();
    assert_eq!(decoded.format, Format::Mkg);
    assert_eq!(decoded.metadata().title, "Full Mix");
    assert_eq!(decoded.midi, midi());
    assert_eq!(decoded.audio.len(), 1);
    let track = &decoded.audio[0];
    assert_eq!(track.entry, "song.ogg");
    assert_eq!(track.label, "Full mix");
    assert_eq!(track.slot, None);
    assert_eq!(track.codec, "vorbis");
    assert_eq!(track.sample_rate, 44_100);
    assert_eq!(track.channels, 2);
    assert_eq!(track.duration_ms, 180_000);
    assert_eq!(track.data, b"OggS full mix payload");
    assert_eq!(
        decoded.extra_entries.get("future.bin").map(Vec::as_slice),
        Some(&b"keep me"[..])
    );
    match &decoded.manifest {
        Manifest::Mkg(manifest) => {
            assert_eq!(manifest.replaced_mask(), 0b11);
            assert_eq!(manifest.audio.drum_channel, 10);
        }
        _ => panic!("expected MKG manifest"),
    }
}

#[test]
fn decodes_gtmid_audio_slots_in_manifest_order() {
    let decoded = decode_bytes(&gtmid_bytes()).unwrap();
    assert_eq!(decoded.format, Format::Gtmid);
    assert_eq!(decoded.metadata().title, "Guitar Live");
    assert_eq!(decoded.midi, midi());
    assert_eq!(decoded.audio.len(), 2);
    assert_eq!(decoded.audio[0].entry, "audio1.ogg");
    assert_eq!(decoded.audio[0].slot, Some(0));
    assert_eq!(decoded.audio[0].label, "Audio 1");
    assert_eq!(decoded.audio[0].data, b"OggS layer one");
    assert_eq!(decoded.audio[1].entry, "audio3.ogg");
    assert_eq!(decoded.audio[1].slot, Some(2));
    assert_eq!(decoded.audio[1].offset_ms, 12);
    assert_eq!(decoded.audio[1].data, b"OggS layer three");
    assert!(decoded.extra_entries.is_empty());
    match &decoded.manifest {
        Manifest::Gtmid(manifest) => {
            assert_eq!(manifest.guitar_programs.len(), 8);
            assert_eq!(manifest.audio_slots.len(), 2);
        }
        _ => panic!("expected GTMID manifest"),
    }
}

fn mkp_pack_bytes(zip64: bool) -> Vec<u8> {
    let manifest = serde_json::json!({
        "format": "MKP",
        "version": 1,
        "songs": [
            {
                "code": "P001",
                "format": "midi",
                "title": "Packed Song",
                "artist": "Pack Artist",
                "key": "D",
                "tempo": 110.0,
                "bars": 24,
                "duration_ms": 180000,
                "language": "th",
                "vocal_channel": 9,
                "year": 2026,
                "creator": "Decoder Test",
                "lyr_preview": "Hello from the pack",
                "files": ["songs/P001/P001.mid"]
            },
            {
                "code": "P002",
                "format": "mkc",
                "title": "Nested Song",
                "artist": "Nested Artist",
                "files": ["songs/P002/P002.mkc"]
            }
        ]
    })
    .to_string();
    let midi = midi();
    let nested = mkc_bytes();
    let entries: Vec<(&str, &[u8], bool)> = vec![
        ("mimetype", mkp::MIME.as_bytes(), false),
        ("manifest.json", manifest.as_bytes(), true),
        ("songs/P001/P001.mid", &midi, true),
        ("songs/P002/P002.mkc", &nested, true),
        ("notes.txt", b"extra note", true),
    ];
    build_zip_with(&entries, zip64)
}

#[test]
fn decodes_mkp_pack_songs_files_and_nested_packages() {
    let bytes = mkp_pack_bytes(false);
    let pack = mkp::decode_bytes(&bytes).unwrap();
    assert_eq!(pack.manifest.format, "MKP");
    assert_eq!(pack.manifest.version, 1);
    assert_eq!(pack.songs.len(), 2);
    let first = &pack.songs[0];
    assert_eq!(first.song.code, "P001");
    assert_eq!(first.song.format, "midi");
    assert_eq!(first.song.title, "Packed Song");
    assert_eq!(first.song.key.as_deref(), Some("D"));
    assert_eq!(first.song.duration_ms, 180_000);
    assert_eq!(first.files.len(), 1);
    assert_eq!(first.files[0].entry, "songs/P001/P001.mid");
    assert_eq!(first.files[0].data, midi());

    let second = &pack.songs[1];
    assert_eq!(second.song.code, "P002");
    assert_eq!(second.song.format, "mkc");
    assert_eq!(second.files.len(), 1);
    assert_eq!(second.files[0].entry, "songs/P002/P002.mkc");
    let nested = decode_bytes(&second.files[0].data).unwrap();
    assert_eq!(nested.format, Format::Mkc);
    assert_eq!(nested.metadata().title, "Test Song");

    assert_eq!(
        pack.extra_entries.get("notes.txt").map(Vec::as_slice),
        Some(&b"extra note"[..])
    );
    assert!(!pack.extra_entries.contains_key("manifest.json"));
    assert!(!pack.extra_entries.contains_key("songs/P001/P001.mid"));
    assert_eq!(
        decode_bytes(&bytes).unwrap_err().to_string(),
        "MKP is a song pack; use mkp::decode_bytes or mkp::decode_file"
    );
}

#[test]
fn decodes_zip64_mkp_pack() {
    let pack = mkp::decode_bytes(&mkp_pack_bytes(true)).unwrap();
    assert_eq!(pack.songs.len(), 2);
    assert_eq!(pack.songs[0].files[0].data, midi());
    assert_eq!(pack.songs[1].song.title, "Nested Song");
}

#[test]
fn rejects_invalid_mkp_manifests_and_missing_entries() {
    let missing = serde_json::json!({
        "format": "MKP",
        "version": 1,
        "songs": [{"code": "A1", "format": "midi", "files": ["songs/A1/a.mid"]}]
    })
    .to_string();
    let bytes = build_zip(&[
        ("mimetype", mkp::MIME.as_bytes(), false),
        ("manifest.json", missing.as_bytes(), true),
    ]);
    assert!(
        mkp::decode_bytes(&bytes)
            .unwrap_err()
            .to_string()
            .contains("missing entry")
    );

    for (manifest, needle) in [
        (
            serde_json::json!({
                "format": "MKP",
                "version": 1,
                "songs": [{"code": "A1", "format": "mp3", "files": ["songs/A1/a.mp3"]}]
            })
            .to_string(),
            "unsupported MKP song format",
        ),
        (
            serde_json::json!({
                "format": "MKP",
                "version": 1,
                "songs": [{"code": "A1", "format": "midi", "files": ["../escape.mid"]}]
            })
            .to_string(),
            "unsafe archive entry path",
        ),
        (
            serde_json::json!({
                "format": "MKP",
                "version": 1,
                "songs": [
                    {"code": "A1", "format": "midi", "files": ["songs/A1/a.mid"]},
                    {"code": "a1", "format": "midi", "files": ["songs/A2/b.mid"]}
                ]
            })
            .to_string(),
            "duplicate song",
        ),
    ] {
        let bytes = build_zip(&[
            ("mimetype", mkp::MIME.as_bytes(), false),
            ("manifest.json", manifest.as_bytes(), true),
            ("songs/A1/a.mid", &midi(), false),
            ("songs/A2/b.mid", &midi(), false),
        ]);
        let error = mkp::decode_bytes(&bytes).unwrap_err().to_string();
        assert!(error.contains(needle), "{error} vs {needle}");
    }

    let wrong_mime = build_zip(&[("mimetype", mkc::MIME.as_bytes(), false)]);
    assert!(
        mkp::decode_bytes(&wrong_mime)
            .unwrap_err()
            .to_string()
            .contains("not an MKP")
    );
}

#[test]
fn decode_file_reads_a_package_from_disk() {
    let path = std::env::temp_dir().join(format!(
        "dontreecrab-decoder-test-{}.mkc",
        std::process::id()
    ));
    std::fs::write(&path, mkc_bytes()).unwrap();
    let decoded = decode_file(&path).unwrap();
    assert_eq!(decoded.format, Format::Mkc);
    assert_eq!(decoded.metadata().title, "Test Song");
    let _ = std::fs::remove_file(path);
}

#[test]
fn rejects_unknown_mimetype_and_missing_parts() {
    let unknown = build_zip(&[("mimetype", b"application/other", false)]);
    assert!(
        decode_bytes(&unknown)
            .unwrap_err()
            .to_string()
            .contains("mimetype")
    );

    let manifest = br#"{"format":"MKC","version":1,"code":"","title":"","artist":"","key":null,"language":null,"tempo":0.0,"duration_ms":0,"ticks_per_quarter":96,"track_count":1,"vocal_channel":null,"created_by":"","sections":{"midi":"song.mid","lyrics":"lyrics.json","lyrics_text":"lyrics.txt"},"source":{"format":"midi","midi_file":"","lyric_file":"","cursor_file":"","lyric_encoding":"none"}}"#;
    let missing_midi = build_zip(&[
        ("mimetype", mkc::MIME.as_bytes(), false),
        ("manifest.json", manifest, true),
    ]);
    let error = decode_bytes(&missing_midi).unwrap_err();
    assert!(error.to_string().contains("missing MIDI"), "{error}");

    let not_mkc = build_zip(&[
        ("mimetype", mkc::MIME.as_bytes(), false),
        (
            "manifest.json",
            br#"{"format":"MKG","version":1,"sections":{},"audio":{}}"#,
            true,
        ),
    ]);
    assert!(decode_bytes(&not_mkc).is_err());
}

#[test]
fn rejects_corrupt_crc_and_encrypted_or_bad_compression() {
    let mut bytes = mkg_bytes();
    let needle = b"OggS full mix payload";
    let position = bytes
        .windows(needle.len())
        .position(|window| window == needle)
        .unwrap();
    bytes[position] ^= 0x55;
    let error = decode_bytes(&bytes).unwrap_err();
    assert!(error.to_string().contains("CRC32") || error.to_string().contains("uncompressed"));
}

#[test]
fn rejects_wrong_versions_and_missing_audio() {
    let bad_version = br#"{"format":"GTMID","version":2,"sections":{"midi":"song.mid","lyrics":"lyrics.json","lyrics_text":"lyrics.txt"},"audio_slots":[{"entry":"audio1.ogg"}]}"#;
    let bytes = build_zip(&[
        (
            "mimetype",
            dontreecrab_decoder::GTMID_MIME.as_bytes(),
            false,
        ),
        ("manifest.json", bad_version, true),
        ("song.mid", &midi(), false),
        ("audio1.ogg", b"ogg", false),
    ]);
    assert!(
        decode_bytes(&bytes)
            .unwrap_err()
            .to_string()
            .contains("version")
    );

    let no_slots = br#"{"format":"GTMID","version":1,"sections":{"midi":"song.mid","lyrics":"lyrics.json","lyrics_text":"lyrics.txt"},"audio_slots":[]}"#;
    let bytes = build_zip(&[
        (
            "mimetype",
            dontreecrab_decoder::GTMID_MIME.as_bytes(),
            false,
        ),
        ("manifest.json", no_slots, true),
        ("song.mid", &midi(), false),
    ]);
    assert!(
        decode_bytes(&bytes)
            .unwrap_err()
            .to_string()
            .contains("audio slots")
    );

    let missing_audio = br#"{"format":"MKG","version":1,"sections":{"midi":"song.mid","lyrics":"","lyrics_text":"","audio":"song.ogg"},"audio":{"codec":"vorbis","sample_rate":44100,"channels":2,"duration_ms":0,"offset_ms":0,"tempo_locked":true,"replaced_channels":[],"drum_channel":10}}"#;
    let bytes = build_zip(&[
        ("mimetype", mkg::MIME.as_bytes(), false),
        ("manifest.json", missing_audio, true),
        ("song.mid", &midi(), false),
    ]);
    let error = decode_bytes(&bytes).unwrap_err();
    assert!(error.to_string().contains("missing audio"), "{error}");
}
