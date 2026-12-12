//! Standard VST2 FXP preset files.
//!
//! An FXP program stores either every parameter as a float (`FxCk`) or the
//! plug-in's opaque state chunk (`FPCh`). The chunk form carries the complete
//! state, so it is preferred when the plug-in exports one; the parameter form
//! is the portable fallback.

#![cfg(windows)]

/// Standard FXP header size (`fxProgram`).
pub const FXP_HEADER: usize = 56;

/// One standard FXP program: either a parameter list or an opaque chunk.
#[derive(Debug, Clone, PartialEq)]
pub enum FxpProgram {
    /// Normalized parameter values (`FxCk`).
    Params(Vec<f32>),
    /// Opaque plug-in state (`FPCh`).
    Chunk(Vec<u8>),
}

fn header(magic: &[u8; 4], count: i32, unique_id: i32, version: i32, name: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(FXP_HEADER);
    out.extend_from_slice(b"CcnK");
    // The size field covers everything after it, payload included.
    out.extend_from_slice(&((FXP_HEADER - 8) as i32).to_le_bytes());
    out.extend_from_slice(magic);
    out.extend_from_slice(&1i32.to_le_bytes());
    out.extend_from_slice(&unique_id.to_le_bytes());
    out.extend_from_slice(&version.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    let mut name_bytes = [0u8; 28];
    for (target, source) in name_bytes.iter_mut().zip(name.bytes().take(27)) {
        *target = source;
    }
    out.extend_from_slice(&name_bytes);
    out
}

/// Builds an FXP program that stores every parameter as a float.
pub fn param_bytes(params: &[f32], unique_id: i32, version: i32, name: &str) -> Vec<u8> {
    let mut out = header(b"FxCk", params.len() as i32, unique_id, version, name);
    let size = ((FXP_HEADER - 8) as i32 + params.len() as i32 * 4) as i32;
    out[4..8].copy_from_slice(&size.to_le_bytes());
    for value in params {
        out.extend_from_slice(&value.clamp(0.0, 1.0).to_le_bytes());
    }
    out
}

/// Builds an FXP program that stores the plug-in's opaque state chunk.
pub fn chunk_bytes(chunk: &[u8], unique_id: i32, version: i32, name: &str) -> Vec<u8> {
    let mut out = header(b"FPCh", chunk.len() as i32, unique_id, version, name);
    let size = ((FXP_HEADER - 8) as i32 + (chunk.len() + 4) as i32) as i32;
    out[4..8].copy_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&(chunk.len() as i32).to_le_bytes());
    out.extend_from_slice(chunk);
    out
}

/// Reads a parameter or chunk FXP program.
pub fn parse(bytes: &[u8]) -> Result<FxpProgram, String> {
    if bytes.len() < FXP_HEADER || &bytes[0..4] != b"CcnK" {
        return Err("not a VST2 FXP file".to_owned());
    }
    let count = i32::from_le_bytes(bytes[24..28].try_into().expect("four bytes"));
    if count <= 0 {
        return Err("the preset is empty".to_owned());
    }
    let count = count as usize;
    let program = match &bytes[8..12] {
        b"FxCk" => {
            if bytes.len() < FXP_HEADER + count * 4 {
                return Err("the preset file is truncated".to_owned());
            }
            let mut params = Vec::with_capacity(count);
            for index in 0..count {
                let base = FXP_HEADER + index * 4;
                let value =
                    f32::from_le_bytes(bytes[base..base + 4].try_into().expect("four bytes"));
                params.push(value.clamp(0.0, 1.0));
            }
            FxpProgram::Params(params)
        }
        b"FPCh" => {
            if bytes.len() < FXP_HEADER + 4 {
                return Err("the preset file is truncated".to_owned());
            }
            let declared = i32::from_le_bytes(
                bytes[FXP_HEADER..FXP_HEADER + 4]
                    .try_into()
                    .expect("four bytes"),
            );
            if declared <= 0 {
                return Err("the preset chunk is empty".to_owned());
            }
            let length = declared as usize;
            let start = FXP_HEADER + 4;
            if bytes.len() < start + length {
                return Err("the preset file is truncated".to_owned());
            }
            FxpProgram::Chunk(bytes[start..start + length].to_vec())
        }
        _ => return Err("not a VST2 FXP program (expected FxCk or FPCh)".to_owned()),
    };
    Ok(program)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_preserves_parameters() {
        let params = [0.0, 0.25, 0.5, 1.0];
        let bytes = param_bytes(&params, 0x1234, 7, "My Preset");
        assert_eq!(&bytes[0..4], b"CcnK");
        assert_eq!(&bytes[8..12], b"FxCk");
        let size = (FXP_HEADER - 8 + params.len() * 4) as i32;
        assert_eq!(i32::from_le_bytes(bytes[4..8].try_into().unwrap()), size);
        assert_eq!(parse(&bytes).unwrap(), FxpProgram::Params(params.to_vec()));
    }

    #[test]
    fn round_trip_preserves_chunks() {
        let chunk = [0u8, 1, 2, 3, 255];
        let bytes = chunk_bytes(&chunk, 0x1234, 7, "Chunk Preset");
        assert_eq!(&bytes[8..12], b"FPCh");
        assert_eq!(parse(&bytes).unwrap(), FxpProgram::Chunk(chunk.to_vec()));
    }

    #[test]
    fn rejects_truncated_and_unknown_presets() {
        assert!(parse(b"CcnK").is_err());
        let mut bytes = param_bytes(&[0.5], 0, 1, "x");
        bytes[8..12].copy_from_slice(b"XXXX");
        assert!(parse(&bytes).is_err());
        let chunk = chunk_bytes(&[1, 2, 3], 0, 1, "x");
        assert!(parse(&chunk[..chunk.len() - 1]).is_err());
    }
}
