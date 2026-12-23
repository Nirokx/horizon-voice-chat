//! Opus from the system's libopus, loaded when voice chat first starts: 48 kHz
//! mono, 20 ms frames, as Simple Voice Chat codes them.
use libloading::Library;
use std::ffi::{c_int, c_void};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const SAMPLE_RATE: u32 = 48_000;
pub const FRAME: usize = 960;

pub const APPLICATION_VOIP: i32 = 2048;
pub const APPLICATION_AUDIO: i32 = 2049;
pub const APPLICATION_RESTRICTED_LOWDELAY: i32 = 2051;
const OPUS_RESET_STATE: c_int = 4028;

type EncoderCreate = unsafe extern "C" fn(i32, c_int, c_int, *mut c_int) -> *mut c_void;
type Encode = unsafe extern "C" fn(*mut c_void, *const i16, c_int, *mut u8, i32) -> i32;
type DecoderCreate = unsafe extern "C" fn(i32, c_int, *mut c_int) -> *mut c_void;
type Decode = unsafe extern "C" fn(*mut c_void, *const u8, i32, *mut i16, c_int, c_int) -> c_int;
type Destroy = unsafe extern "C" fn(*mut c_void);
type Ctl = unsafe extern "C" fn(*mut c_void, c_int, ...) -> c_int;

struct Api {
    _lib: Library,
    encoder_create: EncoderCreate,
    encode: Encode,
    encoder_destroy: Destroy,
    encoder_ctl: Ctl,
    decoder_create: DecoderCreate,
    decode: Decode,
    decoder_destroy: Destroy,
    decoder_ctl: Ctl,
}

/// The system's libopus, by soname: the loader looks in the system's folders.
#[cfg(not(any(windows, target_os = "macos")))]
fn places() -> Vec<PathBuf> {
    ["libopus.so.0", "libopus.so"].map(PathBuf::from).to_vec()
}

/// Homebrew's and MacPorts' libopus by full path: a bare name would also be
/// looked for in the folder the game runs in.
#[cfg(target_os = "macos")]
fn places() -> Vec<PathBuf> {
    ["/opt/homebrew/lib", "/usr/local/lib", "/opt/local/lib"].map(|dir| PathBuf::from(dir).join("libopus.0.dylib")).to_vec()
}

/// The system folder's (`C:\Windows\System32`) libopus by full path: a bare name
/// would also be looked for beside the game, in its folder and on the PATH,
/// where another program could leave its own.
#[cfg(windows)]
fn places() -> Vec<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let mut buf = [0u16; 512];
    // SAFETY: the buffer is as long as said; the call writes no more.
    let n = unsafe { windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    // 0 is a failure, more than the buffer a longer path: load nothing then.
    let Some(dir) = buf.get(..n).filter(|dir| !dir.is_empty()) else { return Vec::new() };
    let dir = PathBuf::from(std::ffi::OsString::from_wide(dir));
    ["opus.dll", "libopus-0.dll", "libopus.dll"].map(|name| dir.join(name)).to_vec()
}

#[cfg(not(windows))]
fn open(path: &Path) -> Result<Library, libloading::Error> {
    // SAFETY: libopus runs no code of its own when it loads.
    unsafe { Library::new(path) }
}

#[cfg(windows)]
fn open(path: &Path) -> Result<Library, libloading::Error> {
    use libloading::os::windows::{LOAD_LIBRARY_SEARCH_SYSTEM32, Library as Dll};
    // SAFETY: libopus runs no code of its own when it loads. The flag keeps the
    // libraries it needs to the system folder too.
    unsafe { Dll::load_with_flags(path, LOAD_LIBRARY_SEARCH_SYSTEM32) }.map(Library::from)
}

#[cfg(windows)]
const HOW: &str = "put a 64-bit opus.dll in Windows' System32 folder";
#[cfg(not(windows))]
const HOW: &str = "install the opus package";

fn api() -> Result<&'static Api, String> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    API.get_or_init(load).as_ref().map_err(Clone::clone)
}

fn load() -> Result<Api, String> {
    let mut errors = Vec::new();
    for path in places() {
        match open(&path) {
            Ok(lib) => return unsafe { symbols(lib) }.map_err(|e| format!("{}: {e}", path.display())),
            Err(e) => errors.push(e.to_string()),
        }
    }
    Err(format!("libopus not found ({HOW}): {}", errors.join("; ")))
}

unsafe fn symbols(lib: Library) -> Result<Api, libloading::Error> {
    unsafe {
        Ok(Api {
            encoder_create: *lib.get(b"opus_encoder_create\0")?,
            encode: *lib.get(b"opus_encode\0")?,
            encoder_destroy: *lib.get(b"opus_encoder_destroy\0")?,
            encoder_ctl: *lib.get(b"opus_encoder_ctl\0")?,
            decoder_create: *lib.get(b"opus_decoder_create\0")?,
            decode: *lib.get(b"opus_decode\0")?,
            decoder_destroy: *lib.get(b"opus_decoder_destroy\0")?,
            decoder_ctl: *lib.get(b"opus_decoder_ctl\0")?,
            _lib: lib,
        })
    }
}

/// Whether libopus loads, and why not.
pub fn check() -> Result<(), String> {
    api().map(|_| ())
}

pub struct Encoder {
    api: &'static Api,
    raw: *mut c_void,
    max_bytes: usize,
}

// SAFETY: an encoder is used by one thread at a time.
unsafe impl Send for Encoder {}

impl Encoder {
    /// `max_bytes`: the server's MTU, Opus's 1275 at most.
    pub fn new(application: i32, max_bytes: usize) -> Result<Self, String> {
        let api = api()?;
        let mut err = 0;
        let raw = unsafe { (api.encoder_create)(SAMPLE_RATE as i32, 1, application, &mut err) };
        if raw.is_null() || err != 0 {
            return Err(format!("opus_encoder_create failed ({err})"));
        }
        Ok(Self { api, raw, max_bytes: max_bytes.clamp(64, 1275) })
    }

    pub fn encode(&mut self, frame: &[i16; FRAME]) -> Result<Vec<u8>, String> {
        let mut out = vec![0u8; self.max_bytes];
        let n = unsafe {
            (self.api.encode)(self.raw, frame.as_ptr(), FRAME as c_int, out.as_mut_ptr(), out.len() as i32)
        };
        if n < 0 {
            return Err(format!("opus_encode failed ({n})"));
        }
        out.truncate(n as usize);
        Ok(out)
    }

    pub fn reset(&mut self) {
        unsafe { (self.api.encoder_ctl)(self.raw, OPUS_RESET_STATE) };
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        unsafe { (self.api.encoder_destroy)(self.raw) };
    }
}

pub struct Decoder {
    api: &'static Api,
    raw: *mut c_void,
}

// SAFETY: a decoder is used by one thread at a time.
unsafe impl Send for Decoder {}

impl Decoder {
    pub fn new() -> Result<Self, String> {
        let api = api()?;
        let mut err = 0;
        let raw = unsafe { (api.decoder_create)(SAMPLE_RATE as i32, 1, &mut err) };
        if raw.is_null() || err != 0 {
            return Err(format!("opus_decoder_create failed ({err})"));
        }
        Ok(Self { api, raw })
    }

    /// A frame from `packet`; None conceals a lost one, and `fec` rebuilds
    /// the lost frame before `packet` from the redundancy in it.
    pub fn decode(&mut self, packet: Option<&[u8]>, fec: bool) -> Vec<i16> {
        let mut pcm = vec![0i16; FRAME];
        let (ptr, len) = packet.map_or((std::ptr::null(), 0), |p| (p.as_ptr(), p.len() as i32));
        let n = unsafe {
            (self.api.decode)(self.raw, ptr, len, pcm.as_mut_ptr(), FRAME as c_int, fec as c_int)
        };
        if n < 0 {
            pcm.fill(0);
        } else {
            pcm.truncate(n as usize);
            pcm.resize(FRAME, 0);
        }
        pcm
    }

    pub fn reset(&mut self) {
        unsafe { (self.api.decoder_ctl)(self.raw, OPUS_RESET_STATE) };
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe { (self.api.decoder_destroy)(self.raw) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_survives_encoding() {
        if check().is_err() {
            eprintln!("no libopus here: skipped");
            return;
        }
        let mut enc = Encoder::new(APPLICATION_VOIP, 1275).unwrap();
        let mut dec = Decoder::new().unwrap();
        let mut last = Vec::new();
        for f in 0..10 {
            let frame: [i16; FRAME] = std::array::from_fn(|i| {
                let t = (f * FRAME + i) as f32 / SAMPLE_RATE as f32;
                ((t * 440.0 * std::f32::consts::TAU).sin() * 8000.0) as i16
            });
            let packet = enc.encode(&frame).unwrap();
            assert!(!packet.is_empty() && packet.len() <= 1275);
            last = dec.decode(Some(&packet), false);
        }
        let peak = last.iter().map(|s| s.unsigned_abs()).max().unwrap();
        assert!(peak > 4000, "peak {peak}");
        assert_eq!(dec.decode(None, false).len(), FRAME);
    }
}
