//! MP3 karaoke: an ordinary MP3 with the KMID lyric payload in its ID3 tag.
//!
//! Karaoke MP3s made by tools like `GuyMV2MP3Karaoke` store the same
//! `LyrHdr` + Base64(zlib(XML)) document as KMID, but in the ID3 `TEXT`
//! (lyricist) frame instead of a MIDI text meta event. The document keeps the
//! same `SONG_LYRIC` shape; only the time base differs: `TIME_MS` counts
//! milliseconds, so no MIDI tempo map is involved.
//!
//! The vocal track sits on one stereo side (`VOCAL_CHANNEL`, normally
//! `RIGHT`); the player picks that side for Melody on and the other side for
//! Melody off.

use std::path::Path;

use anyhow::{Context, Result, bail};
use roxmltree::Document;

use crate::lyrics::{build_lines, is_control_marker};
use crate::model::{Song, SourceFormat};
use crate::tempo::TempoMap;
use crate::text::{EncodingChoice, decode};

const MAGIC: &[u8] = b"LyrHdr";
/// Default tempo shown by the transport when the file has no MIDI tempo map.
const DEFAULT_BPM: f64 = 120.0;
const DEFAULT_DIVISION: u16 = 480;

/// Read an MP3 karaoke file: ID3 lyrics, title/artist and audio length.
pub fn load_song(path: &Path) -> Result<Song> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    if bytes.len() < 4 {
        bail!("{} is empty", path.display());
    }
    let frames = id3_frames(&bytes);
    let duration_us = audio_duration_us(&bytes).unwrap_or(0);
    // ID3v2.2 uses three-character frame ids (TT2/TP1) instead of TIT2/TPE1.
    let title = id3_text(&frames, b"TIT2").or_else(|| id3_text(&frames, b"TT2"));
    let artist = id3_text(&frames, b"TPE1").or_else(|| id3_text(&frames, b"TP1"));
    let Some(payload) = frames.iter().find_map(|(_, body)| find_magic(body)) else {
        // An ordinary MP3: play it as a normal stereo mix with no lyrics.
        return Ok(audio_only_song(duration_us, title, artist));
    };
    let xml = crate::kmid::decode_payload(payload)
        .with_context(|| format!("decoding MP3 lyrics in {}", path.display()))?;

    let mut song = parse_song(&xml, duration_us, title, artist)?;
    if song.duration_us == 0 {
        let last = song
            .lyric_lines
            .iter()
            .flat_map(|line| line.syllables.iter().map(|s| s.start_us))
            .max()
            .unwrap_or(0);
        song.duration_us = last + 5_000_000;
    }
    song.info.insert(0, "MP3 (ID3 @TEXT)".to_owned());
    Ok(song)
}

/// A normal stereo MP3 with no karaoke lyric payload.
fn audio_only_song(duration_us: u64, title: Option<String>, artist: Option<String>) -> Song {
    // If the duration scan fails, leave a generous ceiling and let the
    // decoder's end-of-stream stop playback.
    let duration_us = if duration_us == 0 {
        600_000_000
    } else {
        duration_us
    };
    Song {
        format: SourceFormat::Mp3,
        title,
        artist,
        key: None,
        language: None,
        info: vec!["audio: MP3 (stereo)".to_owned()],
        tempo_map: TempoMap::new(DEFAULT_DIVISION),
        time_signatures: Vec::new(),
        ticks_per_quarter: DEFAULT_DIVISION,
        bpm: DEFAULT_BPM,
        duration_us,
        track_count: 1,
        events: Vec::new(),
        lyric_lines: Vec::new(),
        chords: Vec::new(),
        vocal_channel: None,
        vocal_right: false,
        media_stereo: true,
        vocal_auto: false,
        year: None,
        creator: None,
    }
}

/// Parse the lyric XML document into a [`Song`] with millisecond timings.
fn parse_song(
    xml: &str,
    duration_us: u64,
    fallback_title: Option<String>,
    fallback_artist: Option<String>,
) -> Result<Song> {
    let document = Document::parse(xml).context("parsing the MP3 lyric XML")?;
    let root = document.root_element();
    if root.tag_name().name() != "SONG_LYRIC" {
        bail!("unexpected MP3 lyric XML root <{}>", root.tag_name().name());
    }
    let info = root.children().find(|node| node.has_tag_name("INFO"));
    let field = |tag: &str| -> Option<String> {
        info.and_then(|info| info.children().find(|node| node.has_tag_name(tag)))
            .and_then(|node| node.text())
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty())
    };

    let time_format = field("TIME_FORMAT").unwrap_or_else(|| "TIME_MS".to_owned());
    // `TIME_MS` is the usual value; treat anything else as milliseconds too,
    // because the source is an audio file with no MIDI tempo map.
    let per_unit_us = 1_000.0;

    let mut lines: Vec<Vec<(String, u64)>> = Vec::new();
    if let Some(lyric) = root.children().find(|node| node.has_tag_name("LYRIC")) {
        for line in lyric.children().filter(|node| node.has_tag_name("LINE")) {
            let mut words: Vec<(String, u64)> = Vec::new();
            for word in line.children().filter(|node| node.has_tag_name("WORD")) {
                let text = word
                    .children()
                    .find(|node| node.has_tag_name("TEXT"))
                    .and_then(|node| node.text())
                    .unwrap_or("");
                let time = word
                    .children()
                    .find(|node| node.has_tag_name("TIME"))
                    .and_then(|node| node.text())
                    .and_then(|text| text.trim().parse::<f64>().ok())
                    .unwrap_or(0.0);
                let at_us = (time * per_unit_us).round() as u64;
                if text.is_empty() || is_control_marker(text) {
                    continue;
                }
                // Merge words that share a timestamp: the first one would
                // otherwise get a zero-length highlight.
                if let Some(last) = words.last_mut()
                    && last.1 == at_us
                {
                    last.0.push_str(text);
                    continue;
                }
                words.push((text.to_owned(), at_us));
            }
            if !words.is_empty() {
                lines.push(words);
            }
        }
    }

    let language = field("LANGUAGE")
        .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("DEFAULT"));
    let vocal_value = field("VOCAL_CHANNEL");
    let vocal_numeric = vocal_value
        .as_deref()
        .and_then(|value| value.trim().parse::<u8>().ok())
        .filter(|value| (1..=16).contains(value));
    // Karaoke MP3s keep the vocal on the right until the file says otherwise.
    let vocal_right = vocal_value
        .as_deref()
        .map(|value| !value.trim().eq_ignore_ascii_case("LEFT"))
        .unwrap_or(true);
    // No VOCAL_CHANNEL (or the author's "DEFAULT") leaves the side unknown;
    // the player may then detect it from the decoded audio.
    let vocal_auto = vocal_value.as_deref().is_none_or(|value| {
        let value = value.trim();
        value.is_empty() || value.eq_ignore_ascii_case("DEFAULT")
    });

    let lyric_lines = build_lines(lines, duration_us.max(1));
    let bpm = DEFAULT_BPM;

    Ok(Song {
        format: SourceFormat::Mp3,
        title: field("TITLE").or(fallback_title),
        artist: field("ARTIST").or(fallback_artist),
        key: field("KEY"),
        language,
        info: {
            let mut info = Vec::new();
            if let Some(creator) = field("CREATOR") {
                info.push(format!("creator: {creator}"));
            }
            if let Some(year) = field("YEAR") {
                info.push(format!("year: {year}"));
            }
            info.push(format!("lyrics: {time_format}"));
            info.push("audio: MP3".to_owned());
            info
        },
        tempo_map: TempoMap::new(DEFAULT_DIVISION),
        time_signatures: Vec::new(),
        ticks_per_quarter: DEFAULT_DIVISION,
        bpm,
        duration_us,
        track_count: 1,
        events: Vec::new(),
        lyric_lines,
        chords: Vec::new(),
        vocal_channel: vocal_numeric,
        vocal_right,
        media_stereo: false,
        vocal_auto,
        year: field("YEAR").and_then(|value| value.parse().ok()),
        creator: field("CREATOR"),
    })
}

/// The first occurrence of the KMID magic inside an ID3 frame body.
fn find_magic(body: &[u8]) -> Option<&[u8]> {
    body.windows(MAGIC.len())
        .position(|window| window == MAGIC)
        .map(|start| &body[start..])
}

fn decode_utf16(bytes: &[u8], big_endian: bool) -> String {
    let units: Vec<u16> = if big_endian {
        bytes
            .chunks_exact(2)
            .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
            .collect()
    } else {
        bytes
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect()
    };
    String::from_utf16_lossy(&units)
}

/// Decode an ID3 text frame. Thai tags are often TIS-620 bytes declared as
/// Latin-1, so the shared auto detector is used for encoding 0/3.
fn id3_text_value(body: &[u8]) -> Option<String> {
    let (&encoding, rest) = body.split_first()?;
    let text = match encoding {
        1 => decode_utf16(&rest[BOM_LEN.min(rest.len())..], false),
        2 => decode_utf16(rest, true),
        _ => decode(rest, EncodingChoice::Auto),
    };
    let text = text.trim_matches('\0').trim();
    (!text.is_empty()).then(|| text.to_owned())
}

const BOM_LEN: usize = 2;

fn id3_text(frames: &[(Vec<u8>, Vec<u8>)], id: &[u8]) -> Option<String> {
    frames
        .iter()
        .find(|(frame_id, _)| frame_id.as_slice() == id)
        .and_then(|(_, body)| id3_text_value(body))
}

fn syncsafe(data: &[u8]) -> Option<usize> {
    if data.len() < 4 {
        return None;
    }
    Some(
        ((data[0] as usize & 0x7F) << 21)
            | ((data[1] as usize & 0x7F) << 14)
            | ((data[2] as usize & 0x7F) << 7)
            | (data[3] as usize & 0x7F),
    )
}

/// Read the ID3v2 frames as `(id, body)` pairs. Unknown or broken frames stop
/// the walk instead of failing the whole file.
fn id3_frames(bytes: &[u8]) -> Vec<(Vec<u8>, Vec<u8>)> {
    let frames = Vec::new();
    if bytes.len() < 10 || &bytes[..3] != b"ID3" {
        return frames;
    }
    let major = bytes[3];
    let flags = bytes[5];
    let Some(tag_size) = syncsafe(&bytes[6..10]) else {
        return frames;
    };
    let end = (10 + tag_size).min(bytes.len());
    let mut body = &bytes[10..end];
    // Tag-level unsynchronisation: 0xFF 0x00 stands for 0xFF.
    let tag_unsync = flags & 0x80 != 0;
    if tag_unsync {
        let mut fixed = Vec::with_capacity(body.len());
        let mut index = 0;
        while index < body.len() {
            fixed.push(body[index]);
            if body[index] == 0xFF && body.get(index + 1) == Some(&0x00) {
                index += 1;
            }
            index += 1;
        }
        body = Box::leak(fixed.into_boxed_slice());
    }
    // Extended header (v2.3: 4-byte size that excludes itself; v2.4: syncsafe).
    if flags & 0x40 != 0 {
        let skip = match major {
            4 => syncsafe(body).map(|size| size + 4).unwrap_or(0),
            3 => body
                .get(..4)
                .map(|size| u32::from_be_bytes([size[0], size[1], size[2], size[3]]) as usize + 4)
                .unwrap_or(0),
            _ => 0,
        };
        body = body.get(skip..).unwrap_or(&[]);
    }
    // v2.3 normally uses plain big-endian sizes, but some karaoke encoders
    // write syncsafe sizes in a v2.3 tag. v2.4 uses syncsafe sizes. Walk the
    // whole tag with the expected mode first; if that overflows, retry the
    // complete tag with the other mode. This avoids choosing a wrong size
    // just because the bytes at the alternate boundary look like a frame id.
    let (first_plain, second_plain) = if major == 4 {
        (false, true)
    } else {
        (true, false)
    };
    let first = walk_frames(body, major, first_plain);
    if first.1 {
        return first.0;
    }
    let second = walk_frames(body, major, second_plain);
    if second.1 || !second.0.is_empty() {
        return second.0;
    }
    first.0
}

/// Walk ID3v2 frames with either plain or syncsafe frame sizes.
///
/// Returns the frames and whether the walk ended cleanly at the tag end or
/// zero padding.
fn walk_frames(body: &[u8], major: u8, plain_sizes: bool) -> (Vec<(Vec<u8>, Vec<u8>)>, bool) {
    let (id_len, header_len) = if major == 2 { (3, 6) } else { (4, 10) };
    let mut frames = Vec::new();
    let mut pos = 0;
    let mut valid = true;
    while pos < body.len() {
        if body.len() - pos < header_len {
            valid = body[pos..].iter().all(|byte| *byte == 0);
            break;
        }
        let id = &body[pos..pos + id_len];
        if id.iter().all(|byte| *byte == 0) {
            valid = body[pos..].iter().all(|byte| *byte == 0);
            break;
        }
        if !id.iter().all(|byte| byte.is_ascii_alphanumeric()) {
            valid = false;
            break;
        }
        let size = if major == 2 {
            ((body[pos + 3] as usize) << 16)
                | ((body[pos + 4] as usize) << 8)
                | body[pos + 5] as usize
        } else {
            let size_bytes = &body[pos + 4..pos + 8];
            if plain_sizes {
                u32::from_be_bytes([size_bytes[0], size_bytes[1], size_bytes[2], size_bytes[3]])
                    as usize
            } else {
                syncsafe(size_bytes).unwrap_or(0)
            }
        };
        let start = pos + header_len;
        let Some(end) = start.checked_add(size) else {
            valid = false;
            break;
        };
        if end > body.len() {
            valid = false;
            break;
        }
        frames.push((id.to_vec(), body[start..end].to_vec()));
        pos = end;
    }
    if frames.is_empty() {
        valid = false;
    }
    (frames, valid)
}

/// Duration of the MP3 audio by walking the MPEG frame headers.
///
/// Works for CBR files without a Xing header (the karaoke encoders usually
/// write those) and for VBR files alike.
fn audio_duration_us(bytes: &[u8]) -> Option<u64> {
    let mut pos = id3v2_size(bytes);
    let end = if bytes.len() >= 128 && &bytes[bytes.len() - 128..bytes.len() - 125] == b"TAG" {
        bytes.len() - 128
    } else {
        bytes.len()
    };
    let mut total_samples: u128 = 0;
    let mut rate: Option<u32> = None;
    let mut frames = 0u32;
    while pos + 4 <= end {
        let header = &bytes[pos..pos + 4];
        if header[0] != 0xFF || (header[1] & 0xE0) != 0xE0 {
            pos += 1;
            continue;
        }
        let version = (header[1] >> 3) & 0x03;
        let layer = (header[1] >> 1) & 0x03;
        let bitrate_index = ((header[2] >> 4) & 0x0F) as usize;
        let rate_index = ((header[2] >> 2) & 0x03) as usize;
        let padding = ((header[2] >> 1) & 0x01) as usize;
        if version == 1
            || layer == 0
            || bitrate_index == 0
            || bitrate_index == 15
            || rate_index == 3
        {
            pos += 1;
            continue;
        }
        let mpeg1 = version == 3;
        // The layer bits are 3 = Layer I, 2 = Layer II, 1 = Layer III.
        let (bitrate, sample_rate, samples_per_frame) = match layer {
            3 => {
                // Layer I.
                let table = if mpeg1 {
                    [
                        0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448, 0,
                    ]
                } else {
                    [
                        0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256, 0,
                    ]
                };
                let rates = if mpeg1 {
                    [44100, 48000, 32000]
                } else if version == 2 {
                    [22050, 24000, 16000]
                } else {
                    [11025, 12000, 8000]
                };
                (table[bitrate_index], rates[rate_index], 384)
            }
            2 => {
                // Layer II.
                let table = if mpeg1 {
                    [
                        0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 0,
                    ]
                } else {
                    [
                        0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160, 0,
                    ]
                };
                let rates = if mpeg1 {
                    [44100, 48000, 32000]
                } else if version == 2 {
                    [22050, 24000, 16000]
                } else {
                    [11025, 12000, 8000]
                };
                (table[bitrate_index], rates[rate_index], 1152)
            }
            _ => {
                // Layer III.
                let table = if mpeg1 {
                    [
                        0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0,
                    ]
                } else {
                    [
                        0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160, 0,
                    ]
                };
                let rates = if mpeg1 {
                    [44100, 48000, 32000]
                } else if version == 2 {
                    [22050, 24000, 16000]
                } else {
                    [11025, 12000, 8000]
                };
                (
                    table[bitrate_index],
                    rates[rate_index],
                    if mpeg1 { 1152 } else { 576 },
                )
            }
        };
        let bitrate = bitrate as u64 * 1000;
        if bitrate == 0 {
            pos += 1;
            continue;
        }
        let frame_len = match layer {
            3 => (12 * bitrate as usize / sample_rate as usize + padding) * 4,
            2 => (144 * bitrate as usize / sample_rate as usize) + padding,
            _ if mpeg1 => (144 * bitrate as usize / sample_rate as usize) + padding,
            _ => (72 * bitrate as usize / sample_rate as usize) + padding,
        };
        if frame_len < 4 {
            pos += 1;
            continue;
        }
        rate.get_or_insert(sample_rate);
        total_samples += samples_per_frame as u128;
        frames += 1;
        pos += frame_len;
    }
    if frames < 4 {
        return None;
    }
    let rate = rate? as u128;
    Some((total_samples * 1_000_000 / rate) as u64)
}

fn id3v2_size(bytes: &[u8]) -> usize {
    if bytes.len() >= 10 && &bytes[..3] == b"ID3" {
        10 + syncsafe(&bytes[6..10]).unwrap_or(0)
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(id: &[u8], body: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(id);
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(body);
        out
    }

    #[test]
    fn reads_text_frames_and_the_lyric_magic() {
        let mut text = vec![0u8];
        text.extend_from_slice(b"LyrHdr1abc");
        let mut tag = Vec::new();
        tag.extend_from_slice(b"ID3");
        tag.extend_from_slice(&[3, 0, 0]);
        let frames = frame(b"TEXT", &text);
        let mut size = [0u8; 4];
        let body_len = frames.len();
        size[0] = ((body_len >> 21) & 0x7F) as u8;
        size[1] = ((body_len >> 14) & 0x7F) as u8;
        size[2] = ((body_len >> 7) & 0x7F) as u8;
        size[3] = (body_len & 0x7F) as u8;
        tag.extend_from_slice(&size);
        tag.extend_from_slice(&frames);
        let parsed = id3_frames(&tag);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].0, b"TEXT");
        assert!(find_magic(&parsed[0].1).is_some());
    }

    #[test]
    fn parses_millisecond_lyrics() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<SONG_LYRIC>
  <INFO>
    <VERSION>1.1</VERSION>
    <TIME_FORMAT>TIME_MS</TIME_FORMAT>
    <TITLE>Test</TITLE>
    <ARTIST>Singer</ARTIST>
    <LANGUAGE>THAI</LANGUAGE>
    <VOCAL_CHANNEL>RIGHT</VOCAL_CHANNEL>
  </INFO>
  <LYRIC>
    <LINE>
      <WORD><TIME>1000</TIME><TEXT>Hello</TEXT></WORD>
      <WORD><TIME>1500</TIME><TEXT>world</TEXT></WORD>
    </LINE>
  </LYRIC>
</SONG_LYRIC>"#;
        let song = parse_song(xml, 10_000_000, None, None).unwrap();
        assert_eq!(song.format, SourceFormat::Mp3);
        assert_eq!(song.title.as_deref(), Some("Test"));
        assert_eq!(song.artist.as_deref(), Some("Singer"));
        assert_eq!(song.bpm, 120.0);
        assert!(song.vocal_right);
        assert_eq!(song.lyric_lines.len(), 1);
        let line = &song.lyric_lines[0];
        assert_eq!(line.start_us, 1_000_000);
        assert_eq!(line.syllables.len(), 2);
        assert_eq!(line.syllables[1].start_us, 1_500_000);
    }
}
