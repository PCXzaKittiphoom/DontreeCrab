//! Shared-memory protocol between the player and the 32-bit `vst-host32`
//! helper process.
//!
//! The player creates one mapping, three events (data / done / control) and a
//! ready event per 32-bit plug-in instance, starts the helper with the object
//! names on the command line, and then exchanges stereo blocks synchronously:
//! the player writes a block, signals `data`, the helper processes it and
//! signals `done`. Control commands carry parameters and preset chunks: a
//! chunk of any size moves through the mapping in
//! [`VST32_CHUNK_WINDOW`]-byte windows.
#![cfg(windows)]

/// Largest block the bridge accepts in one round trip.
pub const VST32_MAX_FRAMES: usize = 16_384;
/// Magic value stored in [`Vst32Header::magic`].
pub const VST32_MAGIC: u32 = 0x4453_5433;
/// Protocol version; the helper refuses anything else.
pub const VST32_VERSION: u32 = 4;

/// Bytes of a preset chunk moved per control command. Presets of any size are
/// transferred in windows of this size, so the mapping stays small.
pub const VST32_CHUNK_WINDOW: usize = 64 * 1024;

/// Largest number of parameters exchanged in one control command.
pub const VST32_PARAM_MAX: usize = 4096;

/// The helper is still loading the plug-in.
pub const VST32_STATUS_STARTING: i32 = 0;
/// The helper is ready and processing.
pub const VST32_STATUS_READY: i32 = 1;
/// The helper failed; see [`Vst32Header::error`].
pub const VST32_STATUS_FAILED: i32 = -1;

/// The plug-in has an editor (VST2 `effFlagsHasEditor`).
pub const VST32_FLAG_HAS_EDITOR: u32 = 1;
/// The plug-in supports `processReplacing` (VST2 `effFlagsCanReplacing`).
pub const VST32_FLAG_CAN_REPLACING: u32 = 1 << 4;

pub const VST32_CMD_NONE: u32 = 0;
pub const VST32_CMD_OPEN_EDITOR: u32 = 1;
pub const VST32_CMD_CLOSE_EDITOR: u32 = 2;
pub const VST32_CMD_SET_FORMAT: u32 = 3;
pub const VST32_CMD_QUIT: u32 = 4;
/// Asks the helper to copy the plug-in's parameters into [`Vst32Header::params`].
pub const VST32_CMD_GET_PARAMS: u32 = 5;
/// Asks the helper to apply [`Vst32Header::params`] to the plug-in.
pub const VST32_CMD_SET_PARAMS: u32 = 6;
/// Asks the helper to read the plug-in state chunk and report its size in
/// [`Vst32Header::chunk_total`] (0 when the plug-in has none), together with
/// the plug-in's FXP identity.
pub const VST32_CMD_GET_CHUNK_INFO: u32 = 7;
/// Copies the next window of the cached chunk into [`Vst32Header::chunk`].
/// The player sets [`Vst32Header::chunk_offset`] first.
pub const VST32_CMD_GET_CHUNK_DATA: u32 = 8;
/// Starts a chunk upload; the player sets [`Vst32Header::chunk_total`].
pub const VST32_CMD_SET_CHUNK_BEGIN: u32 = 9;
/// Copies one window from [`Vst32Header::chunk`] into the pending upload.
/// The player sets `chunk_offset` and `chunk_size` first.
pub const VST32_CMD_SET_CHUNK_DATA: u32 = 10;
/// Applies the uploaded chunk to the plug-in.
pub const VST32_CMD_SET_CHUNK_APPLY: u32 = 11;

/// Control block shared by both processes.
///
/// Only fixed-size integers and floats are used so the layout is identical in
/// the 64-bit player and the 32-bit helper.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Vst32Header {
    pub magic: u32,
    pub version: u32,
    pub status: i32,
    pub error_len: u32,
    pub name_len: u32,
    pub vendor_len: u32,
    pub editor_width: i32,
    pub editor_height: i32,
    pub flags: u32,
    /// Plug-in latency in samples, used for delay compensation.
    pub latency: u32,
    pub sample_rate: f32,
    pub block_size: u32,
    /// Incremented by the player for every block it wants processed.
    pub seq: u32,
    /// Set by the helper once the block for `seq` is ready.
    pub done_seq: u32,
    /// 0 or 1: which of the two audio buffers is in use.
    pub buffer: u32,
    /// Number of valid frames in the current block.
    pub frames: u32,
    pub command: u32,
    pub command_seq: u32,
    /// Sequence number the helper stamps after a parameter command.
    pub param_ack: u32,
    /// Number of valid entries in `params`.
    pub param_count: u32,
    /// VST2 unique id of the plug-in, stored in FXP presets.
    pub unique_id: i32,
    /// VST2 version of the plug-in, stored in FXP presets.
    pub plugin_version: i32,
    /// Total size of the current preset chunk (0 when there is none).
    pub chunk_total: u32,
    /// Offset of the window in [`Self::chunk`] being transferred.
    pub chunk_offset: u32,
    /// Valid bytes in [`Self::chunk`] for the current window.
    pub chunk_size: u32,
    /// One window of preset chunk bytes.
    pub chunk: [u8; VST32_CHUNK_WINDOW],
    /// Parameter values exchanged with [`VST32_CMD_GET_PARAMS`] and
    /// [`VST32_CMD_SET_PARAMS`].
    pub params: [f32; VST32_PARAM_MAX],
    pub error: [u8; 512],
    pub name: [u8; 128],
    pub vendor: [u8; 128],
}

impl Vst32Header {
    fn text(bytes: &[u8], len: u32) -> String {
        let len = (len as usize).min(bytes.len());
        String::from_utf8_lossy(&bytes[..len]).into_owned()
    }

    fn store(target: &mut [u8; 128], len: &mut u32, text: &str) {
        let bytes = text.as_bytes();
        let count = bytes.len().min(target.len());
        target[..count].copy_from_slice(&bytes[..count]);
        *len = count as u32;
    }

    /// Plug-in display name.
    pub fn name(&self) -> String {
        Self::text(&self.name, self.name_len)
    }

    /// Plug-in vendor string.
    pub fn vendor(&self) -> String {
        Self::text(&self.vendor, self.vendor_len)
    }

    /// Last error reported by the helper.
    pub fn error(&self) -> String {
        Self::text(&self.error, self.error_len)
    }

    pub fn set_name(&mut self, text: &str) {
        Self::store(&mut self.name, &mut self.name_len, text);
    }

    pub fn set_vendor(&mut self, text: &str) {
        Self::store(&mut self.vendor, &mut self.vendor_len, text);
    }

    pub fn set_error(&mut self, text: &str) {
        let bytes = text.as_bytes();
        let count = bytes.len().min(self.error.len());
        self.error[..count].copy_from_slice(&bytes[..count]);
        self.error_len = count as u32;
    }
}

/// One stereo block in the shared mapping.
#[repr(C)]
pub struct Vst32Block {
    pub left: [f32; VST32_MAX_FRAMES],
    pub right: [f32; VST32_MAX_FRAMES],
}

pub const VST32_HEADER_SIZE: usize = size_of::<Vst32Header>();
pub const VST32_BLOCK_SIZE: usize = size_of::<Vst32Block>();
/// Total mapping size, rounded up to 8 bytes.
pub const VST32_MAP_SIZE: usize = (VST32_HEADER_SIZE + 2 * VST32_BLOCK_SIZE + 7) & !7;

/// Byte offset of block `index` (0 or 1) inside the mapping.
pub fn vst32_block_offset(index: usize) -> usize {
    VST32_HEADER_SIZE + index.min(1) * VST32_BLOCK_SIZE
}

/// Borrows the header at the start of a mapped view.
///
/// # Safety
/// `base` must point to at least [`VST32_MAP_SIZE`] writable bytes that stay
/// mapped for the returned lifetime.
pub unsafe fn vst32_header<'a>(base: *mut u8) -> &'a mut Vst32Header {
    unsafe { &mut *(base as *mut Vst32Header) }
}

/// Borrows one audio block of a mapped view.
///
/// # Safety
/// Same requirements as [`vst32_header`].
pub unsafe fn vst32_block<'a>(base: *mut u8, index: usize) -> &'a mut Vst32Block {
    unsafe { &mut *(base.add(vst32_block_offset(index)) as *mut Vst32Block) }
}
