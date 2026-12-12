#![allow(dead_code)]

use std::io::Read;

use crate::binary_reader::BinaryReader;
use crate::error::SoundFontError;
use crate::four_cc::FourCC;
use crate::read_counter::ReadCounter;
use crate::sample_header::SampleHeader;

#[non_exhaustive]
pub(crate) struct SoundFontSampleData {
    pub bits_per_sample: i32,
    pub wave_data: Vec<i16>,
    /// Raw `smpl` bytes of a SoundFont3 (Ogg Vorbis). The sample headers are
    /// needed to find each stream, so decoding happens in `decode`.
    compressed: Option<Vec<u8>>,
}

impl SoundFontSampleData {
    pub(crate) fn new<R: Read>(reader: &mut R) -> Result<Self, SoundFontError> {
        let chunk_id = BinaryReader::read_four_cc(reader)?;
        if chunk_id != b"LIST" {
            return Err(SoundFontError::ListChunkNotFound);
        }

        let end = BinaryReader::read_u32(reader)? as usize;
        let reader = &mut ReadCounter::new(reader);

        let list_type = BinaryReader::read_four_cc(reader)?;
        if list_type != b"sdta" {
            return Err(SoundFontError::InvalidListChunkType {
                expected: FourCC::from_bytes(*b"sdta"),
                actual: list_type,
            });
        }

        let mut raw_data: Option<Vec<u8>> = None;
        let mut wave_data: Option<Vec<i16>> = None;

        while reader.bytes_read() < end {
            let id = BinaryReader::read_four_cc(reader)?;
            let size = BinaryReader::read_u32(reader)? as usize;

            match id.as_bytes() {
                b"smpl" => {
                    if raw_data.is_some() || wave_data.is_some() || size % 2 != 0 || size < 4 {
                        return Err(SoundFontError::InvalidSampleData);
                    }
                    // Read four bytes first: SoundFont3 stores Ogg Vorbis
                    // streams instead of PCM. PCM data is read straight into
                    // its final `i16` buffer, which avoids a second full copy
                    // and a per-sample conversion loop on large fonts.
                    let mut head = [0u8; 4];
                    reader.read_exact(&mut head)?;
                    if &head == b"OggS" {
                        let mut raw = vec![0u8; size];
                        raw[..4].copy_from_slice(&head);
                        reader.read_exact(&mut raw[4..])?;
                        raw_data = Some(raw);
                    } else {
                        wave_data = Some(read_wave_data_after_prefix(reader, size, &head)?);
                    }
                }
                b"sm24" => BinaryReader::discard_data(reader, size)?,
                _ => return Err(SoundFontError::ListContainsUnknownId(id)),
            }
        }

        if let Some(wave_data) = wave_data {
            return Ok(Self {
                bits_per_sample: 16,
                wave_data,
                compressed: None,
            });
        }

        let Some(raw_data) = raw_data else {
            return Err(SoundFontError::SampleDataNotFound);
        };

        if raw_data.len() < 4 {
            return Err(SoundFontError::SampleDataNotFound);
        }

        Ok(Self {
            bits_per_sample: 16,
            wave_data: Vec::new(),
            compressed: Some(raw_data),
        })
    }

    /// Decode the Ogg Vorbis streams of a SoundFont3 and point the sample
    /// headers at the decoded PCM.
    pub(crate) fn decode(&mut self, headers: &mut [SampleHeader]) -> Result<(), SoundFontError> {
        let Some(raw) = self.compressed.take() else {
            return Ok(());
        };

        // Each sample is an independent stream; decode them on all cores and
        // take the next free sample dynamically so a few huge streams cannot
        // leave one thread working alone at the end.
        let workers = std::thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(1)
            .clamp(1, 16)
            .min(headers.len().max(1));
        let next = std::sync::atomic::AtomicUsize::new(0);

        let mut decoded: Vec<Option<Result<DecodedSample, SoundFontError>>> =
            (0..headers.len()).map(|_| None).collect();
        std::thread::scope(|scope| {
            let mut handles = Vec::new();
            for _ in 0..workers {
                let next = &next;
                let raw = &raw;
                let headers = &*headers;
                handles.push(scope.spawn(move || {
                    let mut local: Vec<(usize, Result<DecodedSample, SoundFontError>)> = Vec::new();
                    loop {
                        let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if index >= headers.len() {
                            break;
                        }
                        local.push((index, decode_sample(raw, &headers[index])));
                    }
                    local
                }));
            }
            for handle in handles {
                for (index, sample) in handle.join().expect("soundfont decoder thread") {
                    decoded[index] = Some(sample);
                }
            }
        });

        let total_samples: usize = decoded
            .iter()
            .map(|slot| match slot {
                Some(Ok(sample)) => sample.data.len(),
                _ => 0,
            })
            .sum();
        let mut wave_data: Vec<i16> = Vec::with_capacity(total_samples + 1);
        for (header, sample) in headers.iter_mut().zip(decoded) {
            let sample = sample.ok_or(SoundFontError::InvalidSampleData)??;
            let base = wave_data.len() as i32;
            let frames = sample.data.len() as i32;
            wave_data.extend_from_slice(&sample.data);

            header.start = base;
            header.end = base + frames;
            header.start_loop = base + sample.start_loop;
            header.end_loop = base + sample.end_loop;
            if sample.sample_rate > 0 {
                header.sample_rate = sample.sample_rate;
            }
        }

        if !wave_data.is_empty() {
            // The sanity check needs a frame after the last sample, like the
            // padding a PCM SoundFont carries.
            wave_data.push(0);
        }
        self.wave_data = wave_data;
        Ok(())
    }
}

struct DecodedSample {
    data: Vec<i16>,
    /// Loop points relative to the first decoded frame.
    start_loop: i32,
    end_loop: i32,
    sample_rate: i32,
}

fn decode_sample(raw: &[u8], header: &SampleHeader) -> Result<DecodedSample, SoundFontError> {
    // In SF3 the sample header's start/end are byte positions of the Ogg
    // stream inside `smpl`; the loop points are frame indices.
    let start = header.start.max(0) as usize;
    let end = header.end.max(0) as usize;
    if start >= end || end > raw.len() {
        return Err(SoundFontError::InvalidSampleData);
    }

    let stream = std::io::Cursor::new(&raw[start..end]);
    let mut decoder = lewton::inside_ogg::OggStreamReader::new(stream)
        .map_err(|err| SoundFontError::CompressedSampleData(err.to_string()))?;
    let channels = usize::from(decoder.ident_hdr.audio_channels).max(1);
    let sample_rate = decoder.ident_hdr.audio_sample_rate as i32;

    let mut data: Vec<i16> = Vec::new();
    while let Some(packet) = decoder
        .read_dec_packet_itl()
        .map_err(|err| SoundFontError::CompressedSampleData(err.to_string()))?
    {
        if channels == 1 {
            data.extend_from_slice(&packet);
        } else {
            // One SF2 sample header is always mono; if an encoder stored
            // interleaved channels, keep the first one.
            data.extend(packet.chunks(channels).map(|frame| frame[0]));
        }
    }

    let frames = data.len() as i32;
    if frames == 0 {
        return Err(SoundFontError::InvalidSampleData);
    }

    let start_loop = header.start_loop.clamp(0, frames - 1);
    let end_loop = header.end_loop.clamp(start_loop + 1, frames);

    Ok(DecodedSample {
        data,
        start_loop,
        end_loop,
        sample_rate,
    })
}

/// Read a `smpl` chunk into `i16` samples when its first four bytes have
/// already been consumed. The size must be even and at least four.
fn read_wave_data_after_prefix<R: Read>(
    reader: &mut R,
    size: usize,
    head: &[u8; 4],
) -> Result<Vec<i16>, std::io::Error> {
    let mut samples: Vec<i16> = vec![0; size / 2];
    samples[0] = i16::from_le_bytes([head[0], head[1]]);
    samples[1] = i16::from_le_bytes([head[2], head[3]]);

    // The sample buffer is a contiguous little-endian `i16` array; read the
    // remaining bytes straight into it instead of allocating a second copy.
    let rest = &mut samples[2..];
    let ptr = rest.as_mut_ptr() as *mut u8;
    let data = unsafe { std::slice::from_raw_parts_mut(ptr, size - 4) };
    reader.read_exact(data)?;

    // The chunk stores little-endian PCM; the direct read is native-endian.
    #[cfg(target_endian = "big")]
    for sample in &mut samples {
        *sample = sample.swap_bytes();
    }

    Ok(samples)
}
