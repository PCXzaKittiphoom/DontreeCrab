//! KMID: karaoke lyrics embedded inside an ordinary MIDI file.
//!
//! KMID files come from the eXtreme Karaoke / All In One Karaoke ecosystem.
//! Their word-by-word lyric cursor timeline is authored with Lyric Maker and
//! stored in a text meta event that starts with `LyrHdr`; the same tool can
//! convert a KMID to NCN. The payload is:
//!
//! ```text
//! "LyrHdr" + version (one character) + Base64( zlib( XML ) )
//! ```
//!
//! The XML document is named `SONG_LYRIC` and holds the title/artist/key plus
//! every lyric line, word and its start time. Despite declaring itself as
//! UTF-8, the document is normally encoded as TIS-620 / Windows-874 (Thai).

use std::io::{Read, Write};
use std::ops::Range;
use std::path::Path;

use anyhow::{Context, Result, bail};
use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use midly::{MetaMessage, Smf, TrackEvent, TrackEventKind, num::u28};
use roxmltree::Document;

use crate::lyrics::{build_lines, is_control_marker};
use crate::midi::MidiDoc;
use crate::model::{Song, SourceFormat};
use crate::text::{EncodingChoice, decode};

const MAGIC: &[u8] = b"LyrHdr";
/// Safety limit for the decompressed XML document.
const MAX_XML_BYTES: u64 = 8 * 1024 * 1024;

/// If `doc` carries a KMID lyric payload, decode it and build a [`Song`].
///
/// Returns `Ok(None)` for ordinary MIDI/KAR/NCN files (no `LyrHdr` payload).
pub fn try_build(doc: &MidiDoc) -> Result<Option<Song>> {
    let Some(payload) = find_payload(doc) else {
        return Ok(None);
    };
    let xml = decode_payload(payload)?;
    let data = parse_xml(&xml, doc)?;
    Ok(Some(build(doc, data)))
}

/// Find the first text event that contains the KMID magic.
fn find_payload(doc: &MidiDoc) -> Option<&[u8]> {
    doc.text_events.iter().find_map(|event| {
        event
            .raw
            .windows(MAGIC.len())
            .position(|window| window == MAGIC)
            .map(|start| &event.raw[start..])
    })
}

/// Turn `LyrHdr<version><base64>` into the raw decompressed XML bytes.
pub(crate) fn decode_payload_bytes(payload: &[u8]) -> Result<Vec<u8>> {
    let rest = payload
        .strip_prefix(MAGIC)
        .context("missing KMID lyric magic")?;

    // The version is one byte in the files seen so far. Accept a few extra
    // header bytes in case another writer used a longer version field.
    let mut last_error: Option<anyhow::Error> = None;
    for skip in 0..=4usize.min(rest.len()) {
        let Ok(compressed) = base64_decode(&rest[skip..]) else {
            continue;
        };
        if compressed.len() < 2 {
            continue;
        }

        let mut decoder = ZlibDecoder::new(compressed.as_slice()).take(MAX_XML_BYTES + 1);
        let mut xml = Vec::new();
        match decoder.read_to_end(&mut xml) {
            Ok(_) if !xml.is_empty() && xml.len() as u64 <= MAX_XML_BYTES => return Ok(xml),
            Ok(_) => {
                last_error = Some(anyhow::anyhow!(
                    "decompressed KMID lyric is empty or larger than {MAX_XML_BYTES} bytes"
                ));
            }
            Err(err) => last_error = Some(anyhow::Error::new(err)),
        }
    }

    Err(last_error.unwrap_or_else(|| anyhow::anyhow!("no valid Base64/zlib KMID payload")))
}

fn is_tis620_charset(value: &str) -> bool {
    let normalized: String = value
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_uppercase();
    matches!(
        normalized.as_str(),
        "TIS620" | "CP874" | "WINDOWS874" | "874" | "TIS620874"
    )
}

fn xml_bytes_declare_tis620(xml_bytes: &[u8]) -> bool {
    let probe = String::from_utf8_lossy(xml_bytes).to_ascii_lowercase();
    let Some(start) = probe.find("<charset>") else {
        return false;
    };
    let Some(end) = probe[start..].find("</charset>") else {
        return false;
    };
    let value = &probe[start + "<charset>".len()..start + end];
    is_tis620_charset(value)
}

fn decode_payload_text(xml_bytes: &[u8]) -> String {
    let valid_utf8 = std::str::from_utf8(xml_bytes).is_ok();
    let choice = if valid_utf8 {
        EncodingChoice::Utf8
    } else if xml_bytes_declare_tis620(xml_bytes) {
        EncodingChoice::Cp874
    } else {
        EncodingChoice::Auto
    };
    decode(xml_bytes, choice)
}

/// Turn `LyrHdr<version><base64>` into the XML text.
pub(crate) fn decode_payload(payload: &[u8]) -> Result<String> {
    let xml_bytes = decode_payload_bytes(payload)?;
    let text = decode_payload_text(&xml_bytes);
    if !text.trim_start().starts_with('<') {
        bail!("KMID payload did not contain XML");
    }
    Ok(text)
}

/// Minimal standard-alphabet Base64 decoder (whitespace and `=` padding are
/// allowed). Keeping this local avoids another dependency for a 40-line job.
fn base64_decode(input: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0u32;

    for &byte in input {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            byte if byte.is_ascii_whitespace() => continue,
            _ => bail!("invalid Base64 character 0x{byte:02x}"),
        } as u32;

        buffer = (buffer << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1u32 << bits) - 1;
        }
    }

    Ok(out)
}

/// One editable `<WORD>` inside a KMID `<LINE>`.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct KmidWord {
    pub text: String,
    /// Start time in KMID XML units (for example 24 units per quarter note).
    pub time: u64,
    /// Original `<VOCAL>` text, kept on save.
    pub vocal: String,
}

/// One editable `<LINE>` from a KMID lyric document.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct KmidLine {
    /// Optional `<TIME>` directly inside `<LINE>` (newer KMID versions).
    #[serde(default)]
    pub time: Option<u64>,
    pub words: Vec<KmidWord>,
}

/// Editable KMID XML document for the lyrics editor.
#[derive(Debug, Clone)]
pub struct KmidDocument {
    pub xml: String,
    pub version: Option<String>,
    pub time_format: String,
    pub units_per_quarter: f64,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub key: Option<String>,
    /// KMID XML `<ARTIST_TYPE>` (singer gender): `M`, `F` or `MF`.
    pub artist_type: Option<String>,
    pub album: Option<String>,
    pub author: Option<String>,
    pub genre: Option<String>,
    pub rhythm: Option<String>,
    pub language: Option<String>,
    pub creator: Option<String>,
    pub company: Option<String>,
    pub year: Option<i32>,
    pub vocal_channel: Option<u8>,
    /// BPM stored in the XML `<TEMPO>` field, when present.
    pub tempo: Option<f64>,
    pub info_fields: Vec<(String, String)>,
    pub lines: Vec<KmidLine>,
    /// Original XML used CRLF line endings (preserved on render).
    pub crlf: bool,
    /// Encoding used to store the XML payload (UTF-8 or TIS-620/CP874).
    pub encoding: EncodingChoice,
}

/// `<SOURCE>` value written whenever the Lyrics Editor saves a KMID file.
pub const EDITOR_SOURCE: &str = "DONTREECRAB_LYRIC_EDITOR";
/// `<PROGRAM_VERSION>` value written by the Lyrics Editor: the real crate
/// version at build time (no `v` prefix or beta label).
pub const EDITOR_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Editable KMID `<INFO>` metadata used by [`KmidDocument::render_xml_with_metadata`].
#[derive(Debug, Clone, Default)]
pub struct KmidMetadata {
    pub title: String,
    pub artist: String,
    pub key: String,
    pub artist_type: String,
    pub album: String,
    pub author: String,
    pub genre: String,
    pub rhythm: String,
    pub creator: String,
    pub company: String,
    pub language: String,
    pub year: String,
    pub vocal_channel: String,
    pub bpm: f64,
}

impl KmidDocument {
    /// Convert a KMID XML time unit to microseconds using the MIDI tempo map.
    pub fn time_to_us(&self, doc: &MidiDoc, units: u64) -> u64 {
        let ticks =
            (units as f64 * f64::from(doc.ticks_per_quarter) / self.units_per_quarter).round();
        doc.tempo_map.tick_to_us(ticks.max(0.0) as u64)
    }

    /// Convert microseconds to a KMID XML time unit.
    pub fn us_to_time(&self, doc: &MidiDoc, at_us: u64) -> u64 {
        let tick = doc.tempo_map.us_to_tick(at_us);
        let units = tick as f64 * self.units_per_quarter / f64::from(doc.ticks_per_quarter.max(1));
        units.round().max(0.0) as u64
    }

    /// Render updated XML, replacing INFO/Title/Artist/Key/Artist type/Tempo
    /// and the LYRIC lines while keeping all other XML fields and structure.
    pub fn render_xml(
        &self,
        title: &str,
        artist: &str,
        key: &str,
        artist_type: &str,
        bpm: f64,
        lines: &[KmidLine],
    ) -> Result<String> {
        let metadata = KmidMetadata {
            title: title.to_owned(),
            artist: artist.to_owned(),
            key: key.to_owned(),
            artist_type: artist_type.to_owned(),
            album: self.album.clone().unwrap_or_default(),
            author: self.author.clone().unwrap_or_default(),
            genre: self.genre.clone().unwrap_or_default(),
            rhythm: self.rhythm.clone().unwrap_or_default(),
            creator: self.creator.clone().unwrap_or_default(),
            company: self.company.clone().unwrap_or_default(),
            language: self.language.clone().unwrap_or_default(),
            year: self.year.map(|value| value.to_string()).unwrap_or_default(),
            vocal_channel: self
                .vocal_channel
                .map(|value| value.to_string())
                .unwrap_or_default(),
            bpm,
        };
        self.render_xml_with_metadata(&metadata, lines)
    }

    /// Render updated XML using all editable metadata fields.
    pub fn render_xml_with_metadata(
        &self,
        metadata: &KmidMetadata,
        lines: &[KmidLine],
    ) -> Result<String> {
        let document = Document::parse(&self.xml).context("parsing KMID XML for editing")?;
        let root = document.root_element();
        if root.tag_name().name() != "SONG_LYRIC" {
            bail!("unexpected KMID XML root <{}>", root.tag_name().name());
        }
        let info_node = root
            .children()
            .find(|node| node.has_tag_name("INFO"))
            .ok_or_else(|| anyhow::anyhow!("KMID XML is missing <INFO>"))?;
        let lyric_node = root
            .children()
            .find(|node| node.has_tag_name("LYRIC"))
            .ok_or_else(|| anyhow::anyhow!("KMID XML is missing <LYRIC>"))?;

        let mut fields = self.info_fields.clone();
        set_info_field(&mut fields, "TITLE", metadata.title.clone());
        set_info_field(&mut fields, "ARTIST", metadata.artist.clone());
        set_info_field(&mut fields, "KEY", metadata.key.clone());
        set_info_field(&mut fields, "ARTIST_TYPE", metadata.artist_type.clone());
        set_optional_info_field(&mut fields, "ALBUM", metadata.album.clone());
        set_optional_info_field(&mut fields, "AUTHOR", metadata.author.clone());
        set_optional_info_field(&mut fields, "GENRE", metadata.genre.clone());
        set_optional_info_field(&mut fields, "RHYTHM", metadata.rhythm.clone());
        set_optional_info_field(&mut fields, "CREATOR", metadata.creator.clone());
        set_optional_info_field(&mut fields, "COMPANY", metadata.company.clone());
        set_optional_info_field(&mut fields, "LANGUAGE", metadata.language.clone());
        set_optional_info_field(&mut fields, "YEAR", metadata.year.clone());
        set_optional_info_field(&mut fields, "VOCAL_CHANNEL", metadata.vocal_channel.clone());
        let is_time_ms = fields.iter().any(|(name, value)| {
            name.eq_ignore_ascii_case("TIME_FORMAT") && value.trim().eq_ignore_ascii_case("TIME_MS")
        });
        if !is_time_ms {
            set_info_field(&mut fields, "TEMPO", format_bpm(metadata.bpm));
        }
        set_editor_info_fields(&mut fields);

        let mut replacements: Vec<(Range<usize>, String)> = vec![
            (info_node.range(), render_info_xml(&fields, self.crlf)),
            (lyric_node.range(), render_lyric_xml(lines, self.crlf)),
        ];
        replacements.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
        let mut out = self.xml.clone();
        for (range, replacement) in replacements {
            out.replace_range(range, &replacement);
        }
        Ok(out)
    }
}

/// Parse a KMID/MP3 lyric XML document from its decompressed bytes.
pub fn open_xml_bytes(xml_bytes: &[u8], version: Option<String>) -> Result<KmidDocument> {
    let xml = decode_payload_text(xml_bytes);
    if !xml.trim_start().starts_with('<') {
        bail!("KMID payload did not contain XML");
    }
    let info = parse_info_xml(&xml)?;
    let time_format = info.time_format.clone();
    let units_per_quarter = units_per_quarter(&time_format);
    let tempo = info
        .info_fields
        .iter()
        .find(|(tag, _)| tag.eq_ignore_ascii_case("TEMPO"))
        .and_then(|(_, value)| value.trim().parse::<f64>().ok())
        .filter(|value| *value > 0.0);
    let lines = parse_editable_lines(&xml)?;
    let info_field = |tag: &str| {
        info.info_fields
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(tag))
            .map(|(_, value)| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    let artist_type = info_field("ARTIST_TYPE");
    let album = info_field("ALBUM");
    let author = info_field("AUTHOR");
    let genre = info_field("GENRE");
    let rhythm = info_field("RHYTHM");
    let company = info_field("COMPANY");
    let valid_utf8 = std::str::from_utf8(xml_bytes).is_ok();
    let ascii_only = xml_bytes.iter().all(|byte| *byte < 0x80);
    let declared_tis620 = info
        .info_fields
        .iter()
        .any(|(tag, value)| tag.eq_ignore_ascii_case("CHARSET") && is_tis620_charset(value));
    let encoding = if !valid_utf8 || (ascii_only && declared_tis620) {
        EncodingChoice::Cp874
    } else {
        EncodingChoice::Utf8
    };
    let crlf = xml.contains("\r\n");
    Ok(KmidDocument {
        xml,
        version,
        time_format,
        units_per_quarter,
        title: info.title,
        artist: info.artist,
        key: info.key,
        artist_type,
        album,
        author,
        genre,
        rhythm,
        language: info.language,
        creator: info.creator,
        company,
        year: info.year,
        vocal_channel: info.vocal_channel,
        tempo,
        info_fields: info.info_fields,
        lines,
        crlf,
        encoding,
    })
}

/// Decode and parse a `LyrHdr` payload (from KMID MIDI or MP3 ID3 `TEXT`).
pub fn open_payload(payload: &[u8]) -> Result<KmidDocument> {
    let xml_bytes = decode_payload_bytes(payload)?;
    let version = payload
        .get(MAGIC.len())
        .map(|byte| String::from_utf8_lossy(&[*byte]).into_owned());
    open_xml_bytes(&xml_bytes, version)
}

/// Decode the full editable KMID document from a parsed MIDI file.
pub fn open_document(doc: &MidiDoc) -> Result<Option<KmidDocument>> {
    let Some(payload) = find_payload(doc) else {
        return Ok(None);
    };
    Ok(Some(open_payload(payload)?))
}

/// Encode a KMID XML string into the `LyrHdr<version><base64(zlib(xml))>`
/// text meta payload using the given text encoding.
pub fn encode_payload_with_encoding(
    xml: &str,
    version: Option<&str>,
    encoding: EncodingChoice,
) -> Result<Vec<u8>> {
    use base64::Engine as _;

    let xml_bytes: Vec<u8> = match encoding {
        EncodingChoice::Cp874 => encoding_rs::WINDOWS_874.encode(xml).0.into_owned(),
        _ => xml.as_bytes().to_vec(),
    };
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&xml_bytes)?;
    let compressed = encoder.finish()?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(compressed);
    let mut payload = MAGIC.to_vec();
    let version_byte = version
        .and_then(|value| value.as_bytes().first().copied())
        .unwrap_or(b'1');
    payload.push(version_byte);
    payload.extend_from_slice(encoded.as_bytes());
    Ok(payload)
}

/// Encode a KMID XML string as UTF-8 into the `LyrHdr<version><base64(zlib(xml))>`
/// text meta payload.
pub fn encode_payload(xml: &str, version: Option<&str>) -> Result<Vec<u8>> {
    encode_payload_with_encoding(xml, version, EncodingChoice::Utf8)
}

/// Replace the `LyrHdr` text event in `bytes` with `payload`.
pub fn replace_payload_in_midi(bytes: &[u8], payload: &[u8]) -> Result<Vec<u8>> {
    let repaired = crate::midi::repair_altered_header(bytes);
    let bytes = repaired.as_deref().unwrap_or(bytes);
    let mut smf = Smf::parse(bytes).context("parsing MIDI for KMID save")?;
    let mut found = false;
    'outer: for track in &mut smf.tracks {
        for event in track.iter_mut() {
            if let TrackEventKind::Meta(meta) = &mut event.kind {
                let raw: &mut &[u8] = match meta {
                    MetaMessage::Text(raw)
                    | MetaMessage::Copyright(raw)
                    | MetaMessage::TrackName(raw)
                    | MetaMessage::InstrumentName(raw)
                    | MetaMessage::Lyric(raw)
                    | MetaMessage::Marker(raw)
                    | MetaMessage::CuePoint(raw)
                    | MetaMessage::ProgramName(raw)
                    | MetaMessage::DeviceName(raw) => raw,
                    _ => continue,
                };
                if raw.windows(MAGIC.len()).any(|window| window == MAGIC) {
                    *raw = payload;
                    found = true;
                    break 'outer;
                }
            }
        }
    }
    if !found {
        bail!("KMID LyrHdr payload not found in the MIDI file");
    }
    let mut out = Vec::new();
    smf.write_std(&mut out)
        .context("writing updated KMID MIDI file")?;
    Ok(out)
}

/// Insert a new `LyrHdr` text event at the start of the first track. Used
/// when editing a package whose embedded MIDI had no KMID payload yet (for
/// example an MKC created from NCN).
pub fn insert_payload_in_midi(bytes: &[u8], payload: &[u8]) -> Result<Vec<u8>> {
    let repaired = crate::midi::repair_altered_header(bytes);
    let bytes = repaired.as_deref().unwrap_or(bytes);
    let mut smf = Smf::parse(bytes).context("parsing MIDI for KMID save")?;
    let Some(track) = smf.tracks.first_mut() else {
        bail!("the MIDI file has no tracks");
    };
    track.insert(
        0,
        TrackEvent {
            delta: u28::new(0),
            kind: TrackEventKind::Meta(MetaMessage::Text(payload)),
        },
    );
    let mut out = Vec::new();
    smf.write_std(&mut out)
        .context("writing updated KMID MIDI file")?;
    Ok(out)
}

/// Save updated KMID XML back into the MIDI text event of `source`, writing
/// the result to `target` atomically.
pub fn save_document(
    source: &Path,
    target: &Path,
    xml: &str,
    version: Option<&str>,
    encoding: EncodingChoice,
) -> Result<()> {
    let bytes = std::fs::read(source).with_context(|| format!("reading {}", source.display()))?;
    let payload = encode_payload_with_encoding(xml, version, encoding)?;
    let rewritten = replace_payload_in_midi(&bytes, &payload)?;
    crate::midi_write::write_atomic(target, &rewritten)
}

fn parse_editable_lines(xml: &str) -> Result<Vec<KmidLine>> {
    let document = Document::parse(xml).context("parsing KMID lyric XML")?;
    let root = document.root_element();
    if root.tag_name().name() != "SONG_LYRIC" {
        bail!("unexpected KMID XML root <{}>", root.tag_name().name());
    }
    let Some(lyric) = root.children().find(|node| node.has_tag_name("LYRIC")) else {
        return Ok(Vec::new());
    };
    let mut lines = Vec::new();
    for line_node in lyric.children().filter(|node| node.has_tag_name("LINE")) {
        let line_time = line_node
            .children()
            .find(|node| node.has_tag_name("TIME"))
            .and_then(|node| node.text())
            .and_then(|value| value.trim().parse::<u64>().ok());
        let mut words = Vec::new();
        for word in line_node
            .children()
            .filter(|node| node.has_tag_name("WORD"))
        {
            let child = |tag: &str| -> Option<&str> {
                word.children()
                    .find(|node| node.has_tag_name(tag))
                    .and_then(|node| node.text())
            };
            words.push(KmidWord {
                text: child("TEXT").unwrap_or("").to_owned(),
                time: child("TIME")
                    .and_then(|value| value.trim().parse::<u64>().ok())
                    .unwrap_or(0),
                vocal: child("VOCAL").unwrap_or("").to_owned(),
            });
        }
        lines.push(KmidLine {
            time: line_time,
            words,
        });
    }
    Ok(lines)
}

fn units_per_quarter(time_format: &str) -> f64 {
    time_format
        .strip_prefix("MIDI_TIME_")
        .and_then(|digits| digits.parse::<f64>().ok())
        .filter(|units| *units > 0.0)
        .unwrap_or(24.0)
}

fn set_info_field(fields: &mut Vec<(String, String)>, tag: &str, value: String) {
    if let Some(entry) = fields
        .iter_mut()
        .find(|(name, _)| name.eq_ignore_ascii_case(tag))
    {
        entry.1 = value;
    } else {
        fields.push((tag.to_owned(), value));
    }
}

/// Update an existing `<INFO>` tag, or add it only when it has a value so
/// older KMID files do not gain a pile of empty tags when saved.
fn set_optional_info_field(fields: &mut Vec<(String, String)>, tag: &str, value: String) {
    if let Some(entry) = fields
        .iter_mut()
        .find(|(name, _)| name.eq_ignore_ascii_case(tag))
    {
        entry.1 = value;
    } else if !value.trim().is_empty() {
        fields.push((tag.to_owned(), value));
    }
}

/// Stamp the editor identity into `<INFO>`: replace existing `<SOURCE>` /
/// `<PROGRAM_VERSION>` values in place, or insert missing ones directly after
/// `<VERSION>` / `<SOURCE>` so the usual KMID header order is kept.
fn set_editor_info_fields(fields: &mut Vec<(String, String)>) {
    if let Some(entry) = fields
        .iter_mut()
        .find(|(name, _)| name.eq_ignore_ascii_case("SOURCE"))
    {
        entry.1 = EDITOR_SOURCE.to_owned();
    } else {
        let index = fields
            .iter()
            .position(|(name, _)| name.eq_ignore_ascii_case("VERSION"))
            .map(|index| index + 1)
            .unwrap_or(0);
        fields.insert(index, ("SOURCE".to_owned(), EDITOR_SOURCE.to_owned()));
    }
    if let Some(entry) = fields
        .iter_mut()
        .find(|(name, _)| name.eq_ignore_ascii_case("PROGRAM_VERSION"))
    {
        entry.1 = EDITOR_VERSION.to_owned();
    } else {
        let index = fields
            .iter()
            .position(|(name, _)| name.eq_ignore_ascii_case("SOURCE"))
            .map(|index| index + 1)
            .unwrap_or(0);
        fields.insert(
            index,
            ("PROGRAM_VERSION".to_owned(), EDITOR_VERSION.to_owned()),
        );
    }
}

fn format_bpm(bpm: f64) -> String {
    let rounded = (bpm * 100.0).round() / 100.0;
    let mut text = format!("{rounded}");
    if let Some(trimmed) = text.strip_suffix(".0") {
        text = trimmed.to_owned();
    }
    text
}

fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(character),
        }
    }
    out
}

fn render_info_xml(fields: &[(String, String)], crlf: bool) -> String {
    let nl = if crlf { "\r\n" } else { "\n" };
    let mut out = format!("<INFO>{nl}");
    for (tag, value) in fields {
        out.push_str(&format!("    <{tag}>{}</{tag}>{nl}", xml_escape(value)));
    }
    out.push_str("  </INFO>");
    out
}

fn render_lyric_xml(lines: &[KmidLine], crlf: bool) -> String {
    let nl = if crlf { "\r\n" } else { "\n" };
    let mut out = format!("<LYRIC>{nl}");
    for line in lines {
        out.push_str(&format!("    <LINE>{nl}"));
        if let Some(time) = line.time {
            out.push_str(&format!("      <TIME>{time}</TIME>{nl}"));
        }
        for word in &line.words {
            out.push_str(&format!("      <WORD>{nl}"));
            out.push_str(&format!("        <TIME>{}</TIME>{nl}", word.time));
            out.push_str(&format!(
                "        <TEXT>{}</TEXT>{nl}",
                xml_escape(&word.text)
            ));
            out.push_str(&format!(
                "        <VOCAL>{}</VOCAL>{nl}",
                xml_escape(&word.vocal)
            ));
            out.push_str(&format!("      </WORD>{nl}"));
        }
        out.push_str(&format!("    </LINE>{nl}"));
    }
    out.push_str("  </LYRIC>");
    out
}

/// Decoded KMID metadata and XML for inspection tools.
#[derive(Debug, Clone, serde::Serialize)]
pub struct KmidInspection {
    /// Decompressed `SONG_LYRIC` XML document.
    pub xml: String,
    /// Version character after `LyrHdr`, when present.
    pub version: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub key: Option<String>,
    pub language: Option<String>,
    pub creator: Option<String>,
    pub year: Option<i32>,
    pub vocal_channel: Option<u8>,
    pub time_format: String,
    /// Every direct child tag of `<INFO>` in document order, raw.
    pub info_fields: Vec<(String, String)>,
    /// Plain lyric line texts joined from the timed `<WORD>` entries.
    pub lyric_lines: Vec<String>,
    pub lyric_word_count: usize,
    pub first_lyric_us: Option<u64>,
    pub last_lyric_us: Option<u64>,
}

struct KmidData {
    title: Option<String>,
    artist: Option<String>,
    key: Option<String>,
    language: Option<String>,
    creator: Option<String>,
    year: Option<i32>,
    vocal_channel: Option<u8>,
    time_format: String,
    info_fields: Vec<(String, String)>,
    /// One entry per line, each holding `(text, start_us)` pairs.
    lines: Vec<Vec<(String, u64)>>,
}

/// Decode the KMID metadata without building a full [`Song`].
///
/// Returns `Ok(None)` for ordinary MIDI files with no `LyrHdr` text event.
pub fn inspect(doc: &MidiDoc) -> Result<Option<KmidInspection>> {
    let Some(payload) = find_payload(doc) else {
        return Ok(None);
    };
    let xml = decode_payload(payload)?;
    let data = parse_xml(&xml, doc)?;
    let version = payload
        .get(MAGIC.len())
        .map(|byte| String::from_utf8_lossy(&[*byte]).into_owned());
    let mut lyric_lines = Vec::new();
    let mut lyric_word_count = 0usize;
    let mut first_lyric_us: Option<u64> = None;
    let mut last_lyric_us: Option<u64> = None;
    for line in &data.lines {
        lyric_word_count += line.len();
        let text: String = line.iter().map(|(text, _)| text.as_str()).collect();
        if !text.is_empty() {
            lyric_lines.push(text);
        }
        for (_, at_us) in line {
            first_lyric_us = Some(first_lyric_us.map_or(*at_us, |value| value.min(*at_us)));
            last_lyric_us = Some(last_lyric_us.map_or(*at_us, |value| value.max(*at_us)));
        }
    }
    Ok(Some(KmidInspection {
        xml,
        version,
        title: data.title,
        artist: data.artist,
        key: data.key,
        language: data.language,
        creator: data.creator,
        year: data.year,
        vocal_channel: data.vocal_channel,
        time_format: data.time_format,
        info_fields: data.info_fields,
        lyric_lines,
        lyric_word_count,
        first_lyric_us,
        last_lyric_us,
    }))
}

/// Build the inspection report from an already decoded editable document.
///
/// `per_unit_us` converts XML time units to microseconds: `1000` for
/// millisecond-based MP3 lyrics (a `<TIME>1000</TIME>` is one second).
pub fn inspect_document(doc: &KmidDocument, per_unit_us: f64) -> KmidInspection {
    let mut lyric_lines = Vec::new();
    let mut lyric_word_count = 0usize;
    let mut first_lyric_us: Option<u64> = None;
    let mut last_lyric_us: Option<u64> = None;
    for line in &doc.lines {
        let mut words: Vec<(String, u64)> = Vec::new();
        for word in &line.words {
            if word.text.is_empty() || is_control_marker(&word.text) {
                continue;
            }
            let at_us = (word.time as f64 * per_unit_us).round() as u64;
            if let Some(last) = words.last_mut()
                && last.1 == at_us
            {
                last.0.push_str(&word.text);
                continue;
            }
            words.push((word.text.clone(), at_us));
        }
        if words.is_empty() {
            continue;
        }
        lyric_word_count += words.len();
        let mut text = String::new();
        for (word, at_us) in &words {
            text.push_str(word);
            first_lyric_us = Some(first_lyric_us.map_or(*at_us, |value| value.min(*at_us)));
            last_lyric_us = Some(last_lyric_us.map_or(*at_us, |value| value.max(*at_us)));
        }
        if !text.is_empty() {
            lyric_lines.push(text);
        }
    }
    KmidInspection {
        xml: doc.xml.clone(),
        version: doc.version.clone(),
        title: doc.title.clone(),
        artist: doc.artist.clone(),
        key: doc.key.clone(),
        language: doc.language.clone(),
        creator: doc.creator.clone(),
        year: doc.year,
        vocal_channel: doc.vocal_channel,
        time_format: doc.time_format.clone(),
        info_fields: doc.info_fields.clone(),
        lyric_lines,
        lyric_word_count,
        first_lyric_us,
        last_lyric_us,
    }
}

struct KmidInfo {
    title: Option<String>,
    artist: Option<String>,
    key: Option<String>,
    language: Option<String>,
    creator: Option<String>,
    year: Option<i32>,
    vocal_channel: Option<u8>,
    time_format: String,
    info_fields: Vec<(String, String)>,
}

/// Parse the `<INFO>` metadata of a KMID/MP3 lyric XML document.
fn parse_info_xml(xml: &str) -> Result<KmidInfo> {
    let document = Document::parse(xml).context("parsing KMID lyric XML")?;
    let root = document.root_element();
    if root.tag_name().name() != "SONG_LYRIC" {
        bail!("unexpected KMID XML root <{}>", root.tag_name().name());
    }

    let info = root.children().find(|node| node.has_tag_name("INFO"));
    let field = |tag: &str| -> Option<String> {
        info.and_then(|info| info.children().find(|node| node.has_tag_name(tag)))
            .and_then(|node| node.text())
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty())
    };

    let time_format = field("TIME_FORMAT").unwrap_or_else(|| "MIDI_TIME_24".to_owned());
    let mut info_fields = Vec::new();
    if let Some(info) = info {
        for node in info.children().filter(|node| node.is_element()) {
            let name = node.tag_name().name().to_owned();
            // Keep raw value text so fields such as `<LYRIC_TITLE> TEST DEMO`
            // preserve their leading/trailing spaces on round-trip.
            let value = node.text().unwrap_or("").to_owned();
            info_fields.push((name, value));
        }
    }
    Ok(KmidInfo {
        title: field("TITLE"),
        artist: field("ARTIST"),
        key: field("KEY"),
        language: field("LANGUAGE"),
        creator: field("CREATOR"),
        year: field("YEAR").and_then(|value| value.trim().parse().ok()),
        vocal_channel: field("VOCAL_CHANNEL").and_then(|value| {
            if value.is_empty() || value.eq_ignore_ascii_case("NONE") {
                None
            } else {
                value.trim().parse().ok()
            }
        }),
        time_format,
        info_fields,
    })
}

fn parse_xml(xml: &str, doc: &MidiDoc) -> Result<KmidData> {
    let document = Document::parse(xml).context("parsing KMID lyric XML")?;
    let root = document.root_element();
    let info = parse_info_xml(xml)?;
    let units_per_quarter = units_per_quarter(&info.time_format);
    let scale = doc.ticks_per_quarter as f64 / units_per_quarter;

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
                    .and_then(|text| text.trim().parse::<u64>().ok())
                    .unwrap_or(0);
                let tick = (time as f64 * scale).round() as u64;
                let at_us = doc.tempo_map.tick_to_us(tick);

                if text.is_empty() || is_control_marker(text) {
                    continue;
                }

                // Two words at the same tick would give the first one a
                // zero-length highlight; merge them instead.
                if let Some(last) = words.last_mut() {
                    if last.1 == at_us {
                        last.0.push_str(text);
                        continue;
                    }
                }
                words.push((text.to_owned(), at_us));
            }

            if words.is_empty() {
                continue;
            }
            lines.push(words);
        }
    }

    Ok(KmidData {
        title: info.title,
        artist: info.artist,
        key: info.key,
        language: info.language,
        creator: info.creator,
        year: info.year,
        vocal_channel: info.vocal_channel,
        time_format: info.time_format,
        info_fields: info.info_fields,
        lines,
    })
}

fn build(doc: &MidiDoc, data: KmidData) -> Song {
    let lyric_lines = build_lines(data.lines, doc.duration_us);
    let chords = crate::chords::extract(doc, crate::text::EncodingChoice::Auto);

    let mut info = vec!["KMID (embedded @LYRIC)".to_owned()];
    if let Some(creator) = &data.creator {
        info.push(format!("creator: {creator}"));
    }
    if let Some(year) = data.year {
        info.push(format!("year: {year}"));
    }
    info.push(format!("time base: {}", data.time_format));

    let language = data
        .language
        .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("DEFAULT"));

    Song {
        format: SourceFormat::Kmid,
        title: data.title,
        artist: data.artist,
        key: data.key,
        language,
        info,
        tempo_map: doc.tempo_map.clone(),
        time_signatures: doc.time_signatures.clone(),
        ticks_per_quarter: doc.ticks_per_quarter,
        bpm: doc.bpm(),
        duration_us: doc.duration_us,
        track_count: doc.track_count,
        has_video: false,
        events: doc.events.clone(),
        lyric_lines,
        chords,
        vocal_channel: data.vocal_channel,
        vocal_right: false,
        media_stereo: false,
        vocal_auto: false,
        year: data.year,
        creator: data.creator,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trip() {
        // "hello KMID" with and without padding.
        assert_eq!(base64_decode(b"aGVsbG8gS01JRA==").unwrap(), b"hello KMID");
        assert_eq!(base64_decode(b"aGVsbG8gS01JRA").unwrap(), b"hello KMID");
        assert_eq!(base64_decode(b"aGVs\nbG8gS01JRA==").unwrap(), b"hello KMID");
        assert!(base64_decode(b"not base64!!").is_err());
    }

    fn vlq(mut value: usize) -> Vec<u8> {
        let mut bytes = vec![(value & 0x7F) as u8];
        value >>= 7;
        while value > 0 {
            bytes.push(((value & 0x7F) as u8) | 0x80);
            value >>= 7;
        }
        bytes.reverse();
        bytes
    }

    #[test]
    fn inspect_decodes_metadata_and_keeps_raw_info_fields() {
        use base64::Engine as _;
        use std::io::Write;

        let xml = r#"<SONG_LYRIC><INFO><TITLE>Inspect Me</TITLE><ARTIST>Artist</ARTIST><KEY>Dm</KEY><LANGUAGE>th</LANGUAGE><CREATOR>Maker</CREATOR><YEAR>2024</YEAR><VOCAL_CHANNEL>2</VOCAL_CHANNEL><TIME_FORMAT>MIDI_TIME_24</TIME_FORMAT><CUSTOM_TAG>extra</CUSTOM_TAG></INFO><LYRIC><LINE><WORD><TEXT>Hello</TEXT><TIME>0</TIME></WORD><WORD><TEXT> world</TEXT><TIME>24</TIME></WORD></LINE><LINE><WORD><TEXT>Next</TEXT><TIME>48</TIME></WORD></LINE></LYRIC></SONG_LYRIC>"#;
        let mut encoder =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(xml.as_bytes()).unwrap();
        let compressed = encoder.finish().unwrap();
        let encoded = base64::engine::general_purpose::STANDARD.encode(compressed);
        let mut payload = b"LyrHdr2".to_vec();
        payload.extend_from_slice(encoded.as_bytes());

        let mut track = vec![0x00, 0xFF, 0x01];
        track.extend_from_slice(&vlq(payload.len()));
        track.extend_from_slice(&payload);
        track.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);
        let mut bytes = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60".to_vec();
        bytes.extend_from_slice(b"MTrk");
        bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
        bytes.extend_from_slice(&track);

        let doc = crate::midi::parse(&bytes, EncodingChoice::Auto).unwrap();
        let info = inspect(&doc).unwrap().unwrap();
        assert_eq!(info.xml, xml);
        assert_eq!(info.version.as_deref(), Some("2"));
        assert_eq!(info.title.as_deref(), Some("Inspect Me"));
        assert_eq!(info.artist.as_deref(), Some("Artist"));
        assert_eq!(info.key.as_deref(), Some("Dm"));
        assert_eq!(info.language.as_deref(), Some("th"));
        assert_eq!(info.creator.as_deref(), Some("Maker"));
        assert_eq!(info.year, Some(2024));
        assert_eq!(info.vocal_channel, Some(2));
        assert_eq!(info.time_format, "MIDI_TIME_24");
        assert_eq!(info.lyric_lines, vec!["Hello world", "Next"]);
        assert_eq!(info.lyric_word_count, 3);
        assert_eq!(info.first_lyric_us, Some(0));
        assert!(info.last_lyric_us.is_some());
        assert!(
            info.info_fields
                .iter()
                .any(|(tag, value)| tag == "CUSTOM_TAG" && value == "extra")
        );
        let empty_doc = crate::midi::parse(
            &b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60MTrk\x00\x00\x00\x04\x00\xFF\x2F\x00"[..],
            EncodingChoice::Auto,
        )
        .unwrap();
        assert!(inspect(&empty_doc).unwrap().is_none());
    }

    fn midi_with_xml(xml: &str, version: u8) -> Vec<u8> {
        midi_with_xml_bytes(xml.as_bytes(), version)
    }

    fn midi_with_xml_bytes(xml: &[u8], version: u8) -> Vec<u8> {
        use base64::Engine as _;
        use std::io::Write;

        let mut encoder =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(xml).unwrap();
        let compressed = encoder.finish().unwrap();
        let encoded = base64::engine::general_purpose::STANDARD.encode(compressed);
        let mut payload = b"LyrHdr".to_vec();
        payload.push(version);
        payload.extend_from_slice(encoded.as_bytes());

        let mut track = vec![
            0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20, // tempo 120
        ];
        track.extend_from_slice(&[0x00, 0x90, 0x3C, 0x64]);
        track.extend_from_slice(&[0x83, 0x60, 0x80, 0x3C, 0x00]);
        track.extend_from_slice(&[0x00, 0xFF, 0x01]);
        track.extend_from_slice(&vlq(payload.len()));
        track.extend_from_slice(&payload);
        track.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);
        let mut bytes = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60".to_vec();
        bytes.extend_from_slice(b"MTrk");
        bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
        bytes.extend_from_slice(&track);
        bytes
    }

    #[test]
    fn document_round_trip_updates_lines_metadata_and_tempo_xml() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<SONG_LYRIC>
  <INFO>
    <VERSION>1.1</VERSION>
    <TIME_FORMAT>MIDI_TIME_24</TIME_FORMAT>
    <TITLE>Old</TITLE>
    <KEY>C</KEY>
    <ARTIST_TYPE>F</ARTIST_TYPE>
    <TEMPO>120</TEMPO>
    <ARTIST>Old Artist</ARTIST>
    <CUSTOM_TAG>keep me</CUSTOM_TAG>
  </INFO>
  <LYRIC>
    <LINE>
      <WORD>
        <TIME>0</TIME>
        <TEXT>Hello</TEXT>
        <VOCAL></VOCAL>
      </WORD>
      <WORD>
        <TIME>24</TIME>
        <TEXT> world</TEXT>
        <VOCAL>v</VOCAL>
      </WORD>
    </LINE>
  </LYRIC>
</SONG_LYRIC>"#;
        let midi = midi_with_xml(xml, b'3');
        let doc = crate::midi::parse(&midi, EncodingChoice::Auto).unwrap();
        let opened = open_document(&doc).unwrap().unwrap();
        assert_eq!(opened.version.as_deref(), Some("3"));
        assert_eq!(opened.title.as_deref(), Some("Old"));
        assert_eq!(opened.artist_type.as_deref(), Some("F"));
        assert_eq!(opened.tempo, Some(120.0));
        assert_eq!(opened.lines.len(), 1);
        assert_eq!(opened.lines[0].time, None);
        assert!(!opened.crlf);
        assert_eq!(opened.encoding, EncodingChoice::Utf8);
        assert_eq!(opened.lines[0].words.len(), 2);
        assert_eq!(opened.lines[0].words[1].vocal, "v");
        assert_eq!(opened.time_to_us(&doc, 0), 0);
        assert!(opened.time_to_us(&doc, 24) > 0);

        let lines = vec![KmidLine {
            time: None,
            words: vec![
                KmidWord {
                    text: "Hi".to_owned(),
                    time: 12,
                    vocal: String::new(),
                },
                KmidWord {
                    text: "there".to_owned(),
                    time: 36,
                    vocal: "v".to_owned(),
                },
            ],
        }];
        let new_xml = opened
            .render_xml("New Title", "New Artist", "Dm", "MF", 140.5, &lines)
            .unwrap();
        assert!(new_xml.contains("<CUSTOM_TAG>keep me</CUSTOM_TAG>"));
        assert!(new_xml.contains("<TITLE>New Title</TITLE>"));
        assert!(new_xml.contains("<ARTIST>New Artist</ARTIST>"));
        assert!(new_xml.contains("<KEY>Dm</KEY>"));
        assert!(new_xml.contains("<ARTIST_TYPE>MF</ARTIST_TYPE>"));
        assert!(new_xml.contains("<TEMPO>140.5</TEMPO>"));
        assert!(new_xml.contains("<TEXT>Hi</TEXT>"));
        assert!(new_xml.contains("<VERSION>1.1</VERSION>"));
        assert!(new_xml.contains("<SOURCE>DONTREECRAB_LYRIC_EDITOR</SOURCE>"));
        assert!(new_xml.contains(&format!(
            "<PROGRAM_VERSION>{}</PROGRAM_VERSION>",
            env!("CARGO_PKG_VERSION")
        )));
        let version_pos = new_xml.find("<VERSION>1.1</VERSION>").unwrap();
        let source_pos = new_xml
            .find("<SOURCE>DONTREECRAB_LYRIC_EDITOR</SOURCE>")
            .unwrap();
        let program_pos = new_xml.find("<PROGRAM_VERSION>").unwrap();
        let time_format_pos = new_xml.find("<TIME_FORMAT>").unwrap();
        assert!(version_pos < source_pos && source_pos < program_pos);
        assert!(program_pos < time_format_pos);

        let payload = encode_payload(&new_xml, opened.version.as_deref()).unwrap();
        let rewritten = replace_payload_in_midi(&midi, &payload).unwrap();
        let doc2 = crate::midi::parse(&rewritten, EncodingChoice::Auto).unwrap();
        let reopened = open_document(&doc2).unwrap().unwrap();
        assert_eq!(reopened.title.as_deref(), Some("New Title"));
        assert_eq!(reopened.artist.as_deref(), Some("New Artist"));
        assert_eq!(reopened.key.as_deref(), Some("Dm"));
        assert_eq!(reopened.artist_type.as_deref(), Some("MF"));
        assert_eq!(reopened.tempo, Some(140.5));
        assert_eq!(reopened.version.as_deref(), Some("3"));
        assert_eq!(reopened.lines, lines);
        // Existing notes survive the payload replacement.
        let note_on = doc2
            .events
            .iter()
            .filter(|event| matches!(event.kind, crate::EventKind::NoteOn { .. }))
            .count();
        assert_eq!(note_on, 1);
    }

    #[test]
    fn new_version_round_trip_preserves_line_time_crlf_and_tis620() {
        let xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n\
<SONG_LYRIC>\r\n\
  <INFO>\r\n\
    <VERSION>1.1</VERSION>\r\n\
    <SOURCE>LYRIC_EDITOR</SOURCE>\r\n\
    <CHARSET>TIS-620</CHARSET>\r\n\
    <TIME_FORMAT>MIDI_TIME_24</TIME_FORMAT>\r\n\
    <TITLE>TEST</TITLE>\r\n\
    <KEY>C</KEY>\r\n\
    <TEMPO>100</TEMPO>\r\n\
    <ARTIST>Artist</ARTIST>\r\n\
    <ARTIST_TYPE>MF</ARTIST_TYPE>\r\n\
    <GENRE>Pop</GENRE>\r\n\
    <LYRIC_TITLE> TEST DEMO</LYRIC_TITLE>\r\n\
  </INFO>\r\n\
  <LYRIC>\r\n\
    <LINE>\r\n\
      <TIME>4</TIME>\r\n\
      <WORD>\r\n\
        <TIME>4</TIME>\r\n\
        <TEXT>โปร</TEXT>\r\n\
        <VOCAL></VOCAL>\r\n\
      </WORD>\r\n\
      <WORD>\r\n\
        <TIME>192</TIME>\r\n\
        <TEXT>แกรม</TEXT>\r\n\
        <VOCAL></VOCAL>\r\n\
      </WORD>\r\n\
    </LINE>\r\n\
  </LYRIC>\r\n\
</SONG_LYRIC>\r\n";
        let cp874_bytes = encoding_rs::WINDOWS_874.encode(xml).0.into_owned();
        let midi = midi_with_xml_bytes(&cp874_bytes, b'1');
        let doc = crate::midi::parse(&midi, EncodingChoice::Auto).unwrap();
        let opened = open_document(&doc).unwrap().unwrap();
        assert!(opened.crlf);
        assert_eq!(opened.encoding, EncodingChoice::Cp874);
        assert_eq!(opened.lines.len(), 1);
        assert_eq!(opened.lines[0].time, Some(4));
        assert_eq!(opened.lines[0].words[0].text, "โปร");
        assert_eq!(opened.lines[0].words[1].text, "แกรม");
        assert!(
            opened
                .info_fields
                .iter()
                .any(|(tag, value)| tag == "CHARSET" && value == "TIS-620")
        );
        assert!(
            opened
                .info_fields
                .iter()
                .any(|(tag, value)| tag == "GENRE" && value == "Pop")
        );
        assert!(
            opened
                .info_fields
                .iter()
                .any(|(tag, value)| tag == "LYRIC_TITLE" && value == " TEST DEMO")
        );

        let lines = opened.lines.clone();
        let new_xml = opened
            .render_xml("TEST", "Artist", "C", "MF", 100.0, &lines)
            .unwrap();
        assert!(new_xml.contains("    <LINE>\r\n"));
        assert!(new_xml.contains("      <TIME>4</TIME>\r\n"));
        assert!(new_xml.contains("        <TEXT>โปร</TEXT>\r\n"));
        assert!(!new_xml.contains(">\n<"));
        assert!(new_xml.contains("<CHARSET>TIS-620</CHARSET>"));
        assert!(new_xml.contains("<GENRE>Pop</GENRE>"));
        assert!(new_xml.contains("<LYRIC_TITLE> TEST DEMO</LYRIC_TITLE>"));
        assert!(new_xml.contains("<VERSION>1.1</VERSION>"));
        assert!(new_xml.contains("<SOURCE>DONTREECRAB_LYRIC_EDITOR</SOURCE>"));
        assert!(!new_xml.contains("<SOURCE>LYRIC_EDITOR</SOURCE>"));
        assert!(new_xml.contains(&format!(
            "<PROGRAM_VERSION>{}</PROGRAM_VERSION>",
            env!("CARGO_PKG_VERSION")
        )));
        let source_pos = new_xml
            .find("<SOURCE>DONTREECRAB_LYRIC_EDITOR</SOURCE>")
            .unwrap();
        let program_pos = new_xml.find("<PROGRAM_VERSION>").unwrap();
        let charset_pos = new_xml.find("<CHARSET>TIS-620</CHARSET>").unwrap();
        assert!(source_pos < program_pos && program_pos < charset_pos);

        let payload =
            encode_payload_with_encoding(&new_xml, opened.version.as_deref(), opened.encoding)
                .unwrap();
        let raw = decode_payload_bytes(&payload).unwrap();
        assert_eq!(raw, encoding_rs::WINDOWS_874.encode(&new_xml).0.as_ref());
        let rewritten = replace_payload_in_midi(&midi, &payload).unwrap();
        let doc2 = crate::midi::parse(&rewritten, EncodingChoice::Auto).unwrap();
        let reopened = open_document(&doc2).unwrap().unwrap();
        assert!(reopened.crlf);
        assert_eq!(reopened.encoding, EncodingChoice::Cp874);
        assert_eq!(reopened.lines, lines);
        assert_eq!(reopened.time_to_us(&doc2, 4), opened.time_to_us(&doc, 4));
    }

    #[test]
    fn metadata_render_writes_editable_info_fields() {
        let xml = "<SONG_LYRIC>\n  <INFO>\n    <TITLE>Old</TITLE>\n    <ARTIST>Artist</ARTIST>\n    <KEY>C</KEY>\n    <TEMPO>120</TEMPO>\n  </INFO>\n  <LYRIC>\n    <LINE>\n      <WORD>\n        <TIME>0</TIME>\n        <TEXT>Hi</TEXT>\n        <VOCAL></VOCAL>\n      </WORD>\n    </LINE>\n  </LYRIC>\n</SONG_LYRIC>";
        let midi = midi_with_xml(xml, b'1');
        let doc = crate::midi::parse(&midi, EncodingChoice::Auto).unwrap();
        let opened = open_document(&doc).unwrap().unwrap();
        let metadata = KmidMetadata {
            title: "T".to_owned(),
            artist: "Ar".to_owned(),
            key: "C".to_owned(),
            artist_type: "F".to_owned(),
            album: "Al".to_owned(),
            author: "Au".to_owned(),
            genre: "Po".to_owned(),
            rhythm: "8beat".to_owned(),
            creator: "Cr".to_owned(),
            company: "Co".to_owned(),
            language: "th".to_owned(),
            year: "2026".to_owned(),
            vocal_channel: "9".to_owned(),
            bpm: 130.0,
        };
        let rendered = opened
            .render_xml_with_metadata(&metadata, &opened.lines)
            .unwrap();
        for expected in [
            "<TITLE>T</TITLE>",
            "<ARTIST>Ar</ARTIST>",
            "<ARTIST_TYPE>F</ARTIST_TYPE>",
            "<ALBUM>Al</ALBUM>",
            "<AUTHOR>Au</AUTHOR>",
            "<GENRE>Po</GENRE>",
            "<RHYTHM>8beat</RHYTHM>",
            "<CREATOR>Cr</CREATOR>",
            "<COMPANY>Co</COMPANY>",
            "<LANGUAGE>th</LANGUAGE>",
            "<YEAR>2026</YEAR>",
            "<VOCAL_CHANNEL>9</VOCAL_CHANNEL>",
            "<TEMPO>130</TEMPO>",
            "<SOURCE>DONTREECRAB_LYRIC_EDITOR</SOURCE>",
        ] {
            assert!(rendered.contains(expected), "missing {expected}");
        }
        assert!(rendered.contains(&format!(
            "<PROGRAM_VERSION>{}</PROGRAM_VERSION>",
            env!("CARGO_PKG_VERSION")
        )));
        let payload = encode_payload_with_encoding(&rendered, None, EncodingChoice::Utf8).unwrap();
        let rewritten = replace_payload_in_midi(&midi, &payload).unwrap();
        let doc2 = crate::midi::parse(&rewritten, EncodingChoice::Auto).unwrap();
        let reopened = open_document(&doc2).unwrap().unwrap();
        assert_eq!(reopened.album.as_deref(), Some("Al"));
        assert_eq!(reopened.author.as_deref(), Some("Au"));
        assert_eq!(reopened.genre.as_deref(), Some("Po"));
        assert_eq!(reopened.rhythm.as_deref(), Some("8beat"));
        assert_eq!(reopened.creator.as_deref(), Some("Cr"));
        assert_eq!(reopened.company.as_deref(), Some("Co"));
        assert_eq!(reopened.language.as_deref(), Some("th"));
        assert_eq!(reopened.year, Some(2026));
        assert_eq!(reopened.vocal_channel, Some(9));
    }

    #[test]
    fn insert_payload_adds_lyric_event_to_plain_midi() {
        let track: &[u8] = &[
            0x00, 0x90, 0x3C, 0x64, // C4 note on
            0x83, 0x60, 0x80, 0x3C, 0x00, // note off
            0x00, 0xFF, 0x2F, 0x00, // end of track
        ];
        let mut midi = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60".to_vec();
        midi.extend_from_slice(b"MTrk");
        midi.extend_from_slice(&(track.len() as u32).to_be_bytes());
        midi.extend_from_slice(track);
        let before = crate::midi::parse(&midi, EncodingChoice::Auto).unwrap();
        assert!(open_document(&before).unwrap().is_none());

        let xml = r#"<SONG_LYRIC><INFO><TIME_FORMAT>MIDI_TIME_24</TIME_FORMAT><TITLE>Inserted</TITLE></INFO><LYRIC><LINE><WORD><TIME>24</TIME><TEXT>Hi</TEXT><VOCAL></VOCAL></WORD></LINE></LYRIC></SONG_LYRIC>"#;
        let payload = encode_payload_with_encoding(xml, Some("1"), EncodingChoice::Utf8).unwrap();
        let out = insert_payload_in_midi(&midi, &payload).unwrap();
        let parsed = crate::midi::parse(&out, EncodingChoice::Auto).unwrap();
        assert!(
            parsed
                .events
                .iter()
                .any(|event| matches!(event.kind, crate::EventKind::NoteOn { .. }))
        );
        let opened = open_document(&parsed).unwrap().unwrap();
        assert_eq!(opened.title.as_deref(), Some("Inserted"));
        assert_eq!(opened.lines.len(), 1);
        assert_eq!(opened.lines[0].words[0].text, "Hi");
        assert_eq!(opened.lines[0].words[0].time, 24);
    }
}
