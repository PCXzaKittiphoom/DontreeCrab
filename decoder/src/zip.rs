//! Minimal ZIP reader for the DontreeCrab containers.
//!
//! Reads the central directory (so writers using data descriptors work),
//! supports stored and deflate entries, ZIP32 and ZIP64 archives, verifies
//! CRC32 and rejects encrypted and multi-disk archives.

use std::collections::BTreeMap;
use std::io::Read;

use flate2::Crc;
use flate2::read::DeflateDecoder;

use crate::DecodeError;

const LOCAL_HEADER: u32 = 0x0403_4b50;
const CENTRAL_HEADER: u32 = 0x0201_4b50;
const END_OF_CENTRAL: u32 = 0x0605_4b50;
const ZIP64_EOCD: u32 = 0x0606_4b50;
const ZIP64_LOCATOR: u32 = 0x0706_4b50;

pub(crate) fn read_archive(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, DecodeError> {
    let eocd = find_end_of_central(bytes).ok_or_else(|| {
        DecodeError::new("not a ZIP archive: missing end of central directory record")
    })?;
    let disk = u16_at(bytes, eocd + 4)
        .ok_or_else(|| DecodeError::new("truncated ZIP end of central directory"))?;
    let central_disk = u16_at(bytes, eocd + 6)
        .ok_or_else(|| DecodeError::new("truncated ZIP end of central directory"))?;
    if disk != 0 || central_disk != 0 {
        return Err(DecodeError::new(
            "multi-disk ZIP archives are not supported",
        ));
    }
    let mut count = u16_at(bytes, eocd + 10).unwrap_or(0) as u64;
    let mut central_size = u32_at(bytes, eocd + 12).unwrap_or(0) as u64;
    let mut central_offset = u32_at(bytes, eocd + 16).unwrap_or(0) as u64;

    // ZIP64 end-of-central-directory locator sits immediately before EOCD.
    if eocd >= 20 && u32_at(bytes, eocd - 20) == Some(ZIP64_LOCATOR) {
        let locator = eocd - 20;
        if u32_at(bytes, locator + 4) != Some(0) || u32_at(bytes, locator + 16) != Some(1) {
            return Err(DecodeError::new(
                "multi-disk ZIP64 archives are not supported",
            ));
        }
        let zip64_offset = u64_at(bytes, locator + 8)
            .ok_or_else(|| DecodeError::new("truncated ZIP64 end locator"))?;
        let zip64_offset = to_usize(zip64_offset, "ZIP64 end record offset")?;
        if zip64_offset
            .checked_add(56)
            .is_none_or(|end| end > bytes.len())
        {
            return Err(DecodeError::new("truncated ZIP64 end record"));
        }
        if u32_at(bytes, zip64_offset) != Some(ZIP64_EOCD) {
            return Err(DecodeError::new("invalid ZIP64 end record signature"));
        }
        let record_size = u64_at(bytes, zip64_offset + 4).unwrap_or(0);
        if record_size < 44 {
            return Err(DecodeError::new("invalid ZIP64 end record size"));
        }
        let disk64 = u32_at(bytes, zip64_offset + 16).unwrap_or(0);
        let central_disk64 = u32_at(bytes, zip64_offset + 20).unwrap_or(0);
        if disk64 != 0 || central_disk64 != 0 {
            return Err(DecodeError::new(
                "multi-disk ZIP64 archives are not supported",
            ));
        }
        count = u64_at(bytes, zip64_offset + 32).unwrap_or(0);
        central_size = u64_at(bytes, zip64_offset + 40).unwrap_or(0);
        central_offset = u64_at(bytes, zip64_offset + 48).unwrap_or(0);
    } else if count == u16::MAX as u64
        || central_size == u32::MAX as u64
        || central_offset == u32::MAX as u64
    {
        return Err(DecodeError::new("ZIP64 locator is missing"));
    }

    let central_offset = to_usize(central_offset, "ZIP central directory offset")?;
    let central_size = to_usize(central_size, "ZIP central directory size")?;
    let central_end = central_offset
        .checked_add(central_size)
        .ok_or_else(|| DecodeError::new("invalid ZIP central directory size"))?;
    if central_end > bytes.len() {
        return Err(DecodeError::new("truncated ZIP central directory"));
    }
    let central = &bytes[central_offset..central_end];
    let count = to_usize(count, "ZIP entry count")?;
    if count > central.len() / 46 {
        return Err(DecodeError::new("truncated ZIP central directory"));
    }

    let mut entries = BTreeMap::new();
    let mut pos = 0usize;
    for _ in 0..count {
        if pos + 46 > central.len() {
            return Err(DecodeError::new("truncated ZIP central directory entry"));
        }
        if u32_at(central, pos) != Some(CENTRAL_HEADER) {
            return Err(DecodeError::new("invalid ZIP central header signature"));
        }
        let flags = u16_at(central, pos + 8).unwrap_or(0);
        if flags & 1 != 0 {
            return Err(DecodeError::new("encrypted ZIP entries are not supported"));
        }
        let method = u16_at(central, pos + 10).unwrap_or(0);
        let crc = u32_at(central, pos + 16).unwrap_or(0);
        let compressed32 = u32_at(central, pos + 20).unwrap_or(0);
        let uncompressed32 = u32_at(central, pos + 24).unwrap_or(0);
        let name_len = u16_at(central, pos + 28).unwrap_or(0) as usize;
        let extra_len = u16_at(central, pos + 30).unwrap_or(0) as usize;
        let comment_len = u16_at(central, pos + 32).unwrap_or(0) as usize;
        let disk_start32 = u16_at(central, pos + 34).unwrap_or(0);
        let local32 = u32_at(central, pos + 42).unwrap_or(0);
        let name_start = pos + 46;
        let name_end = name_start
            .checked_add(name_len)
            .filter(|end| *end <= central.len())
            .ok_or_else(|| DecodeError::new("truncated ZIP entry name"))?;
        let extra_end = name_end
            .checked_add(extra_len)
            .filter(|end| *end <= central.len())
            .ok_or_else(|| DecodeError::new("truncated ZIP extra field"))?;
        let comment_end = extra_end
            .checked_add(comment_len)
            .filter(|end| *end <= central.len())
            .ok_or_else(|| DecodeError::new("truncated ZIP entry comment"))?;
        let name = String::from_utf8(central[name_start..name_end].to_vec())
            .map_err(|error| DecodeError::new(format!("ZIP entry name is not UTF-8: {error}")))?;

        let mut compressed = compressed32 as u64;
        let mut uncompressed = uncompressed32 as u64;
        let mut local_offset = local32 as u64;
        let mut disk_start = disk_start32 as u32;
        let mut extra_pos = name_end;
        while extra_pos + 4 <= extra_end {
            let id = u16_at(central, extra_pos).unwrap_or(0);
            let size = u16_at(central, extra_pos + 2).unwrap_or(0) as usize;
            let data_start = extra_pos + 4;
            let data_end = data_start
                .checked_add(size)
                .filter(|end| *end <= extra_end)
                .ok_or_else(|| DecodeError::new("truncated ZIP extra field data"))?;
            if id == 0x0001 {
                let mut p = data_start;
                if uncompressed32 == u32::MAX {
                    if p + 8 > data_end {
                        return Err(DecodeError::new("truncated ZIP64 uncompressed size"));
                    }
                    uncompressed = u64::from_le_bytes(central[p..p + 8].try_into().unwrap());
                    p += 8;
                }
                if compressed32 == u32::MAX {
                    if p + 8 > data_end {
                        return Err(DecodeError::new("truncated ZIP64 compressed size"));
                    }
                    compressed = u64::from_le_bytes(central[p..p + 8].try_into().unwrap());
                    p += 8;
                }
                if local32 == u32::MAX {
                    if p + 8 > data_end {
                        return Err(DecodeError::new("truncated ZIP64 local header offset"));
                    }
                    local_offset = u64::from_le_bytes(central[p..p + 8].try_into().unwrap());
                    p += 8;
                }
                if disk_start32 == u16::MAX {
                    if p + 4 > data_end {
                        return Err(DecodeError::new("truncated ZIP64 disk number"));
                    }
                    disk_start = u32::from_le_bytes(central[p..p + 4].try_into().unwrap());
                }
            }
            extra_pos = data_end;
        }
        if disk_start != 0 {
            return Err(DecodeError::new(
                "multi-disk ZIP archives are not supported",
            ));
        }
        pos = comment_end;

        if entries.contains_key(&name) {
            return Err(DecodeError::new(format!("duplicate ZIP entry `{name}`")));
        }
        let local = to_usize(local_offset, "ZIP local header offset")?;
        if local.checked_add(30).is_none_or(|end| end > bytes.len()) {
            return Err(DecodeError::new(format!(
                "truncated ZIP local header for `{name}`"
            )));
        }
        if u32_at(bytes, local) != Some(LOCAL_HEADER) {
            return Err(DecodeError::new(format!(
                "invalid ZIP local header for `{name}`"
            )));
        }
        let local_name_len = u16_at(bytes, local + 26).unwrap_or(0) as usize;
        let local_extra_len = u16_at(bytes, local + 28).unwrap_or(0) as usize;
        let data_start = local
            .checked_add(30)
            .and_then(|value| value.checked_add(local_name_len))
            .and_then(|value| value.checked_add(local_extra_len))
            .ok_or_else(|| DecodeError::new(format!("invalid ZIP local header for `{name}`")))?;
        let compressed_size = to_usize(compressed, "ZIP compressed size")?;
        let uncompressed_size = to_usize(uncompressed, "ZIP uncompressed size")?;
        let data_end = data_start
            .checked_add(compressed_size)
            .filter(|end| *end <= bytes.len())
            .ok_or_else(|| DecodeError::new(format!("truncated ZIP data for `{name}`")))?;
        let data = decode_entry(
            method,
            &bytes[data_start..data_end],
            uncompressed_size,
            &name,
        )?;
        let mut check = Crc::new();
        check.update(&data);
        if check.sum() != crc {
            return Err(DecodeError::new(format!(
                "ZIP entry `{name}` failed its CRC32 check"
            )));
        }
        entries.insert(name, data);
    }
    if pos != central.len() {
        return Err(DecodeError::new(
            "unexpected trailing data in ZIP central directory",
        ));
    }
    Ok(entries)
}

fn decode_entry(
    method: u16,
    compressed: &[u8],
    uncompressed_size: usize,
    name: &str,
) -> Result<Vec<u8>, DecodeError> {
    match method {
        0 => {
            if compressed.len() != uncompressed_size {
                return Err(DecodeError::new(format!(
                    "stored ZIP entry `{name}` has mismatched sizes"
                )));
            }
            Ok(compressed.to_vec())
        }
        8 => {
            let decoder = DeflateDecoder::new(compressed);
            let limit = (uncompressed_size as u64).saturating_add(1);
            let mut out = Vec::new();
            decoder.take(limit).read_to_end(&mut out).map_err(|error| {
                DecodeError::new(format!("inflating ZIP entry `{name}`: {error}"))
            })?;
            if out.len() != uncompressed_size {
                return Err(DecodeError::new(format!(
                    "ZIP entry `{name}` has the wrong uncompressed size"
                )));
            }
            Ok(out)
        }
        other => Err(DecodeError::new(format!(
            "unsupported ZIP compression method {other} for `{name}`"
        ))),
    }
}

fn find_end_of_central(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < 22 {
        return None;
    }
    let signature = END_OF_CENTRAL.to_le_bytes();
    for position in (0..=bytes.len() - 22).rev() {
        if bytes[position..position + 4] == signature {
            let comment_len =
                u16::from_le_bytes([bytes[position + 20], bytes[position + 21]]) as usize;
            if position + 22 + comment_len == bytes.len() {
                return Some(position);
            }
        }
    }
    None
}

fn to_usize(value: u64, what: &str) -> Result<usize, DecodeError> {
    usize::try_from(value).map_err(|_| DecodeError::new(format!("{what} is too large")))
}

fn u16_at(bytes: &[u8], offset: usize) -> Option<u16> {
    bytes
        .get(offset..offset.checked_add(2)?)
        .and_then(|slice| slice.try_into().ok())
        .map(u16::from_le_bytes)
}

fn u32_at(bytes: &[u8], offset: usize) -> Option<u32> {
    bytes
        .get(offset..offset.checked_add(4)?)
        .and_then(|slice| slice.try_into().ok())
        .map(u32::from_le_bytes)
}

fn u64_at(bytes: &[u8], offset: usize) -> Option<u64> {
    bytes
        .get(offset..offset.checked_add(8)?)
        .and_then(|slice| slice.try_into().ok())
        .map(u64::from_le_bytes)
}
