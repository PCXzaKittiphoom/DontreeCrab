use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::kar;
use crate::kmid;
use crate::midi;
use crate::model::{Song, SourceFormat};
use crate::ncn;
use crate::text::{EncodingChoice, decode};

#[derive(Debug, Clone, Default)]
pub struct LoadOptions {
    pub encoding: EncodingChoice,
    /// Force a container instead of sniffing it.
    pub format: Option<SourceFormat>,
    /// Explicit `.lyr` path (NCN only).
    pub lyrics: Option<PathBuf>,
    /// Explicit `.cur` path (NCN only).
    pub cursor: Option<PathBuf>,
}

/// Load any supported song file and normalise it into a [`Song`].
///
/// `.kar` is always KAR. For a `.mid`, the NCN `.mid/.lyr/.cur` trio wins
/// when its companions can be found; otherwise a file with an embedded
/// `LyrHdr` payload is KMID, and anything left is an ordinary MIDI/KAR file.
/// Read a CarbonKaraoke Bundle and feed its embedded NCN parts to the normal
/// NCN lyric/cursor parser.
fn load_cbk(path: &Path, opts: &LoadOptions) -> Result<Song> {
    let bundle = crate::cbk::unpack(path).with_context(|| format!("reading {}", path.display()))?;
    let doc = midi::parse(&bundle.mid, opts.encoding)
        .with_context(|| format!("parsing embedded MIDI in {}", path.display()))?;
    let info = vec![
        "CBK (CarbonKaraoke Bundle) - .cbk".to_owned(),
        format!("file: {}", path.display()),
        format!("code: {}", bundle.metadata.code),
        format!("midi: embedded ({} bytes)", bundle.mid.len()),
        format!("lyrics: embedded ({} bytes)", bundle.lyr.len()),
        format!("cursor: embedded ({} bytes)", bundle.cur.len()),
    ];
    let mut song = ncn::build_from_bytes(
        doc,
        &bundle.lyr,
        &bundle.cur,
        opts.encoding,
        SourceFormat::Cbk,
        info,
        &path.display().to_string(),
    )?;

    // The header carries a copy of the NCN title/artist/key. Use it only when
    // the embedded lyric file did not provide one.
    if song
        .title
        .as_deref()
        .is_none_or(|value| value.trim().is_empty())
        && !bundle.metadata.title.trim().is_empty()
    {
        song.title = Some(bundle.metadata.title.trim().to_owned());
    }
    if song
        .artist
        .as_deref()
        .is_none_or(|value| value.trim().is_empty())
        && !bundle.metadata.artist.trim().is_empty()
        && bundle.metadata.artist.trim() != "-"
    {
        song.artist = Some(bundle.metadata.artist.trim().to_owned());
    }
    if song
        .key
        .as_deref()
        .is_none_or(|value| value.trim().is_empty())
        && !bundle.metadata.tempo_key.trim().is_empty()
    {
        song.key = Some(bundle.metadata.tempo_key.trim().to_owned());
    }
    Ok(song)
}

pub fn load(path: &Path, opts: &LoadOptions) -> Result<Song> {
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if extension == "mkc" || opts.format == Some(SourceFormat::Mkc) {
        return crate::mkc::load_song(path, opts);
    }
    if extension == "mp3" || opts.format == Some(SourceFormat::Mp3) {
        return crate::mp3::load_song(path);
    }
    if extension == "mp4" || opts.format == Some(SourceFormat::Mp4) {
        return crate::mp4::load_song(path);
    }
    if extension == "cbk" || opts.format == Some(SourceFormat::Cbk) {
        return load_cbk(path, opts);
    }
    if extension == "mkg" || opts.format == Some(SourceFormat::Mkg) {
        return crate::mkg::load_song(path, opts);
    }
    if extension == "gtmid" || opts.format == Some(SourceFormat::Gtmid) {
        return crate::gtmid::load_song(path, opts);
    }

    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let doc = midi::parse(&bytes, opts.encoding)
        .with_context(|| format!("parsing MIDI data in {}", path.display()))?;

    let forced_ncn = opts.format == Some(SourceFormat::Ncn);
    let forced_kmid = opts.format == Some(SourceFormat::Kmid);
    let forced_midi = opts.format == Some(SourceFormat::Midi);

    // A complete NCN trio is the strongest signal. Some collections keep the
    // embedded KMID payload in the .mid as well as the .lyr/.cur companions;
    // in that case the author expects the song to be treated as NCN.
    if forced_ncn || (opts.format.is_none() && extension != "kar") {
        match ncn::locate(path, opts) {
            Some((lyr, cur)) => return ncn::build(path, doc, &lyr, &cur, opts.encoding),
            None if forced_ncn => {
                bail!(
                    "could not find the .lyr/.cur companions of {}",
                    path.display()
                )
            }
            None => {}
        }
    }

    if !matches!(
        opts.format,
        Some(SourceFormat::Kar | SourceFormat::Ncn | SourceFormat::Midi)
    ) {
        match kmid::try_build(&doc) {
            Ok(Some(song)) => return Ok(song),
            Ok(None) => {
                if forced_kmid {
                    bail!(
                        "{}: no embedded KMID lyric payload (LyrHdr) found",
                        path.display()
                    );
                }
            }
            Err(err) => {
                if forced_kmid {
                    return Err(err)
                        .with_context(|| format!("decoding KMID lyrics in {}", path.display()));
                }
                // A broken lyric payload should not make a playable MIDI file
                // unusable, so fall through to the ordinary paths.
                eprintln!("kmid: {err:#} ({} will play as plain MIDI)", path.display());
            }
        }
    }

    let has_kar_marker = doc.text_events.iter().any(|event| {
        decode(&event.raw, opts.encoding)
            .trim_start()
            .to_ascii_uppercase()
            .starts_with("@KMIDI KARAOKE FILE")
    });

    let mut song = kar::from_doc(doc, opts.encoding);
    if forced_midi {
        song.format = SourceFormat::Midi;
    } else if opts.format.is_none() {
        // If nothing identifies this as a karaoke file, show it as a plain
        // MIDI: no `.kar` extension, no KAR marker and no lyric lines.
        let identified = extension == "kar" || has_kar_marker || !song.lyric_lines.is_empty();
        if !identified {
            song.format = SourceFormat::Midi;
        }
    }
    Ok(song)
}
