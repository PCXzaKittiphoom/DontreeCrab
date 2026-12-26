//! Decode an MKC/MKG/GTMID file or an MKP song pack and optionally extract
//! its standard parts.
//!
//! ```text
//! cargo run --example extract -- song.mkg [output-dir]
//! cargo run --example extract -- songs.mkp [output-dir]
//! ```

use std::path::{Path, PathBuf};

use dontreecrab_decoder::{Manifest, decode_file, mkp};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let Some(input) = args.next() else {
        eprintln!("usage: extract <package.mkc|mkg|gtmid|mkp> [output-dir]");
        std::process::exit(2);
    };
    let output = args.next().map(PathBuf::from);
    let path = PathBuf::from(input);
    if path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case(mkp::EXTENSION))
    {
        return extract_pack(&path, output);
    }

    let package = decode_file(&path)?;
    let metadata = package.metadata();

    println!("file       : {}", path.display());
    println!("format     : {} v1", package.format);
    println!("code       : {}", metadata.code);
    println!("title      : {}", metadata.title);
    println!("artist     : {}", metadata.artist);
    println!("key        : {}", metadata.key.as_deref().unwrap_or("-"));
    println!("tempo      : {:.2} BPM", metadata.tempo);
    println!("duration   : {} ms", metadata.duration_ms);
    println!("MIDI       : {} bytes", package.midi.len());
    println!(
        "timed lyrics: {}",
        package
            .lyrics
            .as_ref()
            .map(|lyrics| format!("{} lines", lyrics.lines.len()))
            .unwrap_or_else(|| "none".to_owned())
    );
    println!(
        "plain lyrics: {}",
        if package.lyrics_text.is_some() {
            "present"
        } else {
            "none"
        }
    );
    for track in &package.audio {
        println!(
            "audio      : {} ({}, {} Hz, {} ch, {} ms, {} bytes)",
            track.entry,
            track.codec,
            track.sample_rate,
            track.channels,
            track.duration_ms,
            track.data.len()
        );
    }
    for (name, bytes) in &package.extra_entries {
        println!("extra      : {name} ({} bytes)", bytes.len());
    }
    if let Manifest::Mkc(manifest) = &package.manifest {
        println!("source     : {}", manifest.source.format);
    }

    if let Some(dir) = output {
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("song.mid"), &package.midi)?;
        if let Some(lyrics) = &package.lyrics_json {
            std::fs::write(dir.join("lyrics.json"), lyrics)?;
        }
        if let Some(text) = &package.lyrics_text {
            std::fs::write(dir.join("lyrics.txt"), text)?;
        }
        for (index, track) in package.audio.iter().enumerate() {
            let safe_name = Path::new(&track.entry)
                .file_name()
                .and_then(|name| name.to_str())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("audio{}.ogg", index + 1));
            std::fs::write(dir.join(safe_name), &track.data)?;
        }
        println!("extracted  : {}", dir.display());
    }
    Ok(())
}

fn extract_pack(path: &Path, output: Option<PathBuf>) -> Result<(), Box<dyn std::error::Error>> {
    let pack = mkp::decode_file(path)?;
    println!("file       : {}", path.display());
    println!("format     : MKP v{}", pack.manifest.version);
    println!("songs      : {}", pack.songs.len());
    for entry in &pack.songs {
        println!(
            "  {} [{}] {} - {}",
            entry.song.code, entry.song.format, entry.song.title, entry.song.artist
        );
        for file in &entry.files {
            println!("    {} ({} bytes)", file.entry, file.data.len());
        }
    }
    for (name, bytes) in &pack.extra_entries {
        println!("extra      : {name} ({} bytes)", bytes.len());
    }
    if let Some(dir) = output {
        let mut files = 0usize;
        for entry in &pack.songs {
            for file in &entry.files {
                let target = dir.join(&file.entry);
                if let Some(parent) = target.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::write(&target, &file.data)?;
                files += 1;
            }
        }
        println!("extracted  : {files} song file(s) into {}", dir.display());
    }
    Ok(())
}
