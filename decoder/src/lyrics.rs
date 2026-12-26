//! Timed lyric document shared by MKC, MKG and GTMID (`lyrics.json`).

use serde::{Deserialize, Serialize};

use crate::DecodeError;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lyrics {
    pub format: String,
    pub version: u32,
    pub time_unit: String,
    #[serde(default)]
    pub lines: Vec<LyricLine>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LyricLine {
    pub start_us: u64,
    pub end_us: u64,
    pub text: String,
    #[serde(default)]
    pub syllables: Vec<Syllable>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Syllable {
    pub start_us: u64,
    pub end_us: u64,
    pub text: String,
}

pub(crate) fn parse(bytes: &[u8]) -> Result<Lyrics, DecodeError> {
    serde_json::from_slice(bytes)
        .map_err(|error| DecodeError::new(format!("parsing lyrics.json: {error}")))
}
