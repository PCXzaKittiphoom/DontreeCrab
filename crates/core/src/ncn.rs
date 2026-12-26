use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use encoding_rs::WINDOWS_874;

use crate::lyrics::{build_lines, is_control_marker};
use crate::midi::MidiDoc;
use crate::midi_write::write_atomic;
use crate::model::{Song, SourceFormat};
use crate::text::{EncodingChoice, decode};

/// Rewrite the title, artist and key header of an NCN `.lyr` file.
///
/// The rest of the lyric body is preserved byte-for-byte in its original
/// encoding (UTF-8 stays UTF-8, otherwise Windows-874 is used).
pub fn rewrite_lyr_metadata(path: &Path, title: &str, artist: &str, key: &str) -> Result<()> {
    let bytes = std::fs::read(path)?;
    let utf8 = std::str::from_utf8(&bytes).is_ok();
    let text = decode(&bytes, EncodingChoice::Auto);
    let crlf = text.contains("\r\n");
    let had_trailing = text.ends_with('\n');
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    while lines.len() < 4 {
        lines.push(String::new());
    }
    let title = title.trim();
    let artist = artist.trim();
    let key = key.trim();
    // Line 3 already carries the chord key, so the title line is just the
    // title (legacy "Title ( Key )" files are still understood by the loader).
    lines[0] = title.to_owned();
    lines[1] = artist.to_owned();
    lines[2] = key.to_owned();
    let separator = if crlf { "\r\n" } else { "\n" };
    let mut out = lines.join(separator);
    if had_trailing {
        out.push_str(separator);
    }
    let encoded = if utf8 {
        out.into_bytes()
    } else {
        WINDOWS_874.encode(&out).0.into_owned()
    };
    write_atomic(path, &encoded)?;
    Ok(())
}

/// Nick Karaoke stores one song as three files that live in parallel trees:
///
/// ```text
/// NCN/Song/1/1001.mid
/// NCN/Lyrics/1/1001.lyr
/// NCN/Cursor/1/1001.cur
/// ```
///
/// The cursor file holds one little-endian `u16` per *displayed character*,
/// terminated by `0xFF`. A value `v` maps to a MIDI tick via
/// `tick = v * (division / 24)`.
pub fn locate(mid: &Path, opts: &crate::LoadOptions) -> Option<(PathBuf, PathBuf)> {
    if let (Some(lyr), Some(cur)) = (&opts.lyrics, &opts.cursor) {
        if lyr.exists() && cur.exists() {
            return Some((lyr.clone(), cur.clone()));
        }
    }
    let lyr = find_part(mid, "Lyrics", "lyr", opts.lyrics.as_deref())?;
    let cur = find_part(mid, "Cursor", "cur", opts.cursor.as_deref())?;
    Some((lyr, cur))
}

/// Existing lyric and cursor companions of an NCN `.mid`.
///
/// Used when the user deletes a song from its folder, so the `.lyr` and
/// `.cur` files are not left behind in the Lyrics/Cursor trees.
pub fn companions(mid: &Path) -> Vec<PathBuf> {
    [("Lyrics", "lyr"), ("Cursor", "cur")]
        .into_iter()
        .filter_map(|(dir, ext)| find_part(mid, dir, ext, None))
        .collect()
}

/// Build the `.lyr` and `.cur` payloads for an edited KMID lyric model.
///
/// The cursor stores one little-endian `u16` per displayed character (plus
/// one ignored separator value before the first line and after each line),
/// terminated by `0xFFFF`. A value maps to MIDI ticks via
/// `tick = value * (division / 24)`.
pub fn build_export_files(
    title: &str,
    artist: &str,
    key: &str,
    lines: &[crate::kmid::KmidLine],
    units_per_quarter: f64,
    ticks_per_quarter: u16,
) -> Result<(Vec<u8>, Vec<u8>)> {
    let to_tick = |units: u64| -> u64 {
        if units_per_quarter <= 0.0 {
            0
        } else {
            (units as f64 * f64::from(ticks_per_quarter) / units_per_quarter)
                .round()
                .max(0.0) as u64
        }
    };
    let scale = (u64::from(ticks_per_quarter) / 24).max(1);
    let to_cursor = |tick: u64| -> u16 { (tick / scale).min(u64::from(u16::MAX - 1)) as u16 };

    let title = title.trim();
    let artist = artist.trim();
    let key = key.trim();
    // The third line already stores the key; no need to repeat it in
    // parentheses after the title.
    let mut lyr_text = format!("{title}\r\n{artist}\r\n{key}\r\n\r\n");
    let mut cursor_values: Vec<u16> = vec![0]; // ignored leading separator
    let step_ticks = u64::from(ticks_per_quarter).max(1);

    for (line_index, line) in lines.iter().enumerate() {
        let mut line_text = String::new();
        for (word_index, word) in line.words.iter().enumerate() {
            let text = word.text.replace(['\r', '\n'], " ");
            let start = to_tick(word.time);
            let end = if let Some(next) = line.words.get(word_index + 1) {
                to_tick(next.time)
            } else if let Some(next_line_start) = lines
                .get(line_index + 1)
                .and_then(|next| next.words.first())
                .map(|word| to_tick(word.time))
                .filter(|tick| *tick > start)
            {
                next_line_start
            } else {
                start.saturating_add(step_ticks)
            };
            let end = end.max(start.saturating_add(1));
            let char_count = text.chars().count().max(1) as u64;
            for (char_index, _) in text.chars().enumerate() {
                let tick = start + (end - start) * char_index as u64 / char_count;
                cursor_values.push(to_cursor(tick));
            }
            line_text.push_str(&text);
        }
        lyr_text.push_str(&line_text);
        lyr_text.push_str("\r\n");
        // Separator value consumed by the parser after each line.
        cursor_values.push(*cursor_values.last().unwrap_or(&0));
    }

    let (encoded, _used, had_errors) = WINDOWS_874.encode(&lyr_text);
    let lyr_bytes = if had_errors {
        lyr_text.into_bytes()
    } else {
        encoded.into_owned()
    };
    let mut cur_bytes = Vec::with_capacity((cursor_values.len() + 1) * 2);
    for value in cursor_values {
        cur_bytes.extend_from_slice(&value.to_le_bytes());
    }
    cur_bytes.extend_from_slice(&0xFFFFu16.to_le_bytes());
    Ok((lyr_bytes, cur_bytes))
}

/// Write the NCN three-file set (`<stem>.mid`, `.lyr`, `.cur`) into `folder`.
pub fn write_song_folder(
    folder: &Path,
    stem: &str,
    midi_bytes: &[u8],
    title: &str,
    artist: &str,
    key: &str,
    lines: &[crate::kmid::KmidLine],
    units_per_quarter: f64,
    ticks_per_quarter: u16,
) -> Result<Vec<PathBuf>> {
    let (lyr_bytes, cur_bytes) = build_export_files(
        title,
        artist,
        key,
        lines,
        units_per_quarter,
        ticks_per_quarter,
    )?;
    std::fs::create_dir_all(folder)?;
    let mid_path = folder.join(format!("{stem}.mid"));
    let lyr_path = folder.join(format!("{stem}.lyr"));
    let cur_path = folder.join(format!("{stem}.cur"));
    write_atomic(&mid_path, midi_bytes)?;
    write_atomic(&lyr_path, &lyr_bytes)?;
    write_atomic(&cur_path, &cur_bytes)?;
    Ok(vec![mid_path, lyr_path, cur_path])
}

fn find_part(mid: &Path, dir: &str, ext: &str, explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = explicit {
        return path.exists().then(|| path.to_path_buf());
    }

    let stem = mid.file_stem()?.to_string_lossy().to_string();

    // Same folder as the .mid (some collections keep all three together).
    let same = mid.with_extension(ext);
    if same.exists() {
        return Some(same);
    }

    // <ancestor>/<dir>/<subdir>/<stem>.<ext>  (the usual NCN layout)
    // <ancestor>/<dir>/<stem>.<ext>
    let subdir = mid.parent().and_then(|p| p.file_name());
    for ancestor in mid.ancestors().skip(1).take(4) {
        if let Some(subdir) = subdir {
            let candidate = ancestor
                .join(dir)
                .join(subdir)
                .join(format!("{stem}.{ext}"));
            if candidate.exists() {
                return Some(candidate);
            }
        }
        let candidate = ancestor.join(dir).join(format!("{stem}.{ext}"));
        if candidate.exists() {
            return Some(candidate);
        }
    }

    None
}

pub fn build(
    mid_path: &Path,
    doc: MidiDoc,
    lyr_path: &Path,
    cur_path: &Path,
    enc: EncodingChoice,
) -> Result<Song> {
    let lyr = std::fs::read(lyr_path)?;
    let cur = std::fs::read(cur_path)?;
    let info = vec![
        "NCN (Nick Karaoke) - .mid + .lyr + .cur".to_owned(),
        format!("midi: {}", mid_path.display()),
        format!("lyrics: {}", lyr_path.display()),
        format!("cursor: {}", cur_path.display()),
    ];
    build_from_bytes(
        doc,
        &lyr,
        &cur,
        enc,
        SourceFormat::Ncn,
        info,
        &lyr_path.display().to_string(),
    )
}

/// Build a song from NCN lyric and cursor bytes. CBK uses this after
/// decompressing its payload, so the three-file and single-file formats share
/// exactly the same lyric/cursor parser.
pub fn build_from_bytes(
    doc: MidiDoc,
    lyr_bytes: &[u8],
    cur_bytes: &[u8],
    enc: EncodingChoice,
    format: SourceFormat,
    info: Vec<String>,
    source_label: &str,
) -> Result<Song> {
    let lyric_text = decode(lyr_bytes, enc);
    let cursor = read_cursor(cur_bytes);

    let mut lines = split_lines(&lyric_text);
    if lines.len() < 5 {
        bail!(
            "{}: expected title/artist/key/blank header, found {} lines",
            source_label,
            lines.len()
        );
    }

    let title = lines[0].trim().to_owned();
    let raw_key = lines[2].trim().to_owned();
    let key = (!raw_key.is_empty()).then(|| raw_key.clone());
    let artist = {
        let value = lines[1].trim();
        (!value.is_empty()).then(|| value.to_owned())
    };

    let body: Vec<String> = lines
        .split_off(4)
        .into_iter()
        .map(|s| s.to_owned())
        .collect();

    // Scale factor between cursor units and MIDI ticks. The reference
    // implementation uses integer division, so 192 -> 8 and 96 -> 4.
    let scale = (doc.ticks_per_quarter as u64 / 24).max(1);

    let mut raw_lines: Vec<Vec<(String, u64)>> = vec![Vec::new(); body.len()];
    let last_value = cursor.last().copied().unwrap_or(0);
    let mut index = 0usize;

    // The reference converter builds the display stream as
    //   '/' + line1 + '/' + line2 + '/' + ...
    // so every line consumes one extra cursor value for its separator.
    index += 1; // leading separator

    for (line_index, line) in body.iter().enumerate() {
        // Only the three control markers are hidden; brand/credit lines stay.
        let skip = is_control_marker(line);
        for ch in line.chars() {
            let value = cursor.get(index).copied().unwrap_or(last_value);
            index += 1;
            let tick = value as u64 * scale;
            let at_us = doc.tempo_map.tick_to_us(tick);
            if !skip {
                raw_lines[line_index].push((ch.to_string(), at_us));
            }
        }
        index += 1; // separator after this line
    }

    let lyric_lines = build_lines(raw_lines, doc.duration_us);
    let chords = crate::chords::extract(&doc, enc);

    let bpm = doc.bpm();
    let ticks_per_quarter = doc.ticks_per_quarter;
    let duration_us = doc.duration_us;
    let track_count = doc.track_count;

    Ok(Song {
        format,
        title: (!title.is_empty()).then_some(title),
        artist,
        key,
        language: None,
        info,
        tempo_map: doc.tempo_map,
        time_signatures: doc.time_signatures,
        ticks_per_quarter,
        bpm,
        duration_us,
        track_count,
        has_video: false,
        events: doc.events,
        lyric_lines,
        chords,
        vocal_channel: None,
        vocal_right: false,
        media_stereo: false,
        vocal_auto: false,
        year: None,
        creator: None,
    })
}

/// `\r\n`, `\n` and lone `\r` all become line breaks. A trailing newline at
/// the end of the file does not create an extra empty line.
fn split_lines(text: &str) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    let bytes = text.as_bytes();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'\n' => {
                out.push(&text[start..i]);
                i += 1;
                start = i;
            }
            b'\r' => {
                out.push(&text[start..i]);
                if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                    i += 1;
                }
                i += 1;
                start = i;
            }
            _ => i += 1,
        }
    }
    if start < bytes.len() {
        out.push(&text[start..]);
    } else if out.last() == Some(&"") {
        // File ended with a newline: drop the artificial empty tail.
        out.pop();
    }
    out
}

fn read_cursor(bytes: &[u8]) -> Vec<u16> {
    let mut values = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0usize;
    while i + 1 < bytes.len() {
        let value = u16::from_le_bytes([bytes[i], bytes[i + 1]]);
        i += 2;
        if value == 0xFFFF {
            break;
        }
        values.push(value);
    }
    values
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_kmid_lines_to_lyr_and_cur() {
        let lines = vec![crate::kmid::KmidLine {
            time: None,
            words: vec![
                crate::kmid::KmidWord {
                    text: "Hi".to_owned(),
                    time: 0,
                    vocal: String::new(),
                },
                crate::kmid::KmidWord {
                    text: " there".to_owned(),
                    time: 24,
                    vocal: String::new(),
                },
            ],
        }];
        let (lyr, cur) = build_export_files("Song", "Artist", "C", &lines, 24.0, 96).unwrap();
        let lyr_text = decode(&lyr, EncodingChoice::Auto);
        assert!(lyr_text.starts_with("Song\r\nArtist\r\nC\r\n\r\nHi there\r\n"));
        assert!(!lyr_text.starts_with("Song ( C )"));
        let values = read_cursor(&cur);
        // One ignored leading separator + 8 characters + one line separator.
        assert_eq!(values.len(), 10);
        assert_eq!(values[0], 0);
        // ticks_per_quarter / 24 = 4; word 2 at 24 units = 96 ticks = 24.
        assert_eq!(values[3], 24);
        assert_eq!(&cur[cur.len() - 2..], &[0xFF, 0xFF]);
    }

    #[test]
    fn lyr_title_stays_plain_without_key_suffix() {
        let lyr_text = "Song ( C )\r\nOld Artist\r\nC\r\n\r\nHello\r\n";
        let path = std::env::temp_dir().join("dontreecrab-lyr-title-rewrite.lyr");
        std::fs::write(&path, lyr_text).unwrap();
        rewrite_lyr_metadata(&path, "New Title", "New Artist", "G").unwrap();
        let out = std::fs::read_to_string(&path).unwrap();
        assert_eq!(out, "New Title\r\nNew Artist\r\nG\r\n\r\nHello\r\n");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn loader_reads_plain_title_line_and_key_from_third_line() {
        // Header-only SMF (end-of-track): enough for build_from_bytes.
        let midi = [
            b'M', b'T', b'h', b'd', 0, 0, 0, 6, 0, 0, 0, 1, 0, 96, b'M', b'T', b'r', b'k', 0, 0, 0,
            4, 0x00, 0xFF, 0x2F, 0x00,
        ];
        let doc = crate::midi::parse(&midi, EncodingChoice::Auto).unwrap();
        let lyr = b"Song\r\nArtist\r\nC\r\n\r\nHello\r\n";
        let cur = [0u16, 1, 2, 3, 4, 5, 6, 0, 0xFFFF]
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<u8>>();
        let song = build_from_bytes(
            doc,
            lyr,
            &cur,
            EncodingChoice::Auto,
            SourceFormat::Ncn,
            Vec::new(),
            "test.lyr",
        )
        .unwrap();
        assert_eq!(song.title.as_deref(), Some("Song"));
        assert_eq!(song.key.as_deref(), Some("C"));
        assert_eq!(song.artist.as_deref(), Some("Artist"));

        // The loader takes line 1 literally; titles are no longer rewritten.
        let doc = crate::midi::parse(&midi, EncodingChoice::Auto).unwrap();
        let legacy = "Legacy ( C )\r\nArtist\r\nC\r\n\r\nHello\r\n";
        let cur = [0u16, 1, 2, 3, 4, 5, 6, 0, 0, 0, 0, 0, 0, 0, 0xFFFF]
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<u8>>();
        let song = build_from_bytes(
            doc,
            legacy.as_bytes(),
            &cur,
            EncodingChoice::Auto,
            SourceFormat::Ncn,
            Vec::new(),
            "legacy.lyr",
        )
        .unwrap();
        assert_eq!(song.title.as_deref(), Some("Legacy ( C )"));
    }

    #[test]
    fn finds_lyric_and_cursor_companions() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("dontreecrab-ncn-{unique}"));
        let song = root.join("Song").join("1");
        std::fs::create_dir_all(&song).unwrap();
        let mid = song.join("1001.mid");
        std::fs::write(&mid, b"x").unwrap();
        std::fs::create_dir_all(root.join("Lyrics").join("1")).unwrap();
        std::fs::write(root.join("Lyrics").join("1").join("1001.lyr"), b"x").unwrap();
        std::fs::create_dir_all(root.join("Cursor").join("1")).unwrap();
        std::fs::write(root.join("Cursor").join("1").join("1001.cur"), b"x").unwrap();

        let found = companions(&mid);
        assert_eq!(found.len(), 2);
        assert!(
            found
                .iter()
                .any(|path| path.extension().is_some_and(|ext| ext == "lyr"))
        );
        assert!(
            found
                .iter()
                .any(|path| path.extension().is_some_and(|ext| ext == "cur"))
        );

        let _ = std::fs::remove_dir_all(&root);
    }
}
