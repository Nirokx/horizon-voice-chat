//! The sound card through ALSA (Linux and the BSDs), with libasound loaded at run time.
//!
//! Horizon's game already links the `alsa-sys` crate, and the launcher refuses to build a mod
//! that brings a second copy of a native library crate (which cpal would, through `alsa`). So
//! the mod finds libasound's functions with `dlopen` instead: no build script, no `links`, and
//! the library is the one the game itself has loaded. PulseAudio and PipeWire users go through
//! ALSA's `default` device as usual.
//!
//! Each direction is a blocking stream on a thread of its own, in 10 ms periods: the
//! microphone reads 16-bit samples and feeds the mic queue, the speakers pull from the mixer.
use super::{CHOSEN, Devices, MicQueue};
use crate::mix::{Mixer, Resampler};
use crate::opus::SAMPLE_RATE;
use libc::{c_char, c_int, c_long, c_uint, c_ulong, c_void};
use std::ffi::{CStr, CString};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;

type Pcm = *mut c_void;

const STREAM_PLAYBACK: c_int = 0;
const STREAM_CAPTURE: c_int = 1;
const FORMAT_S16_LE: c_int = 2;
const ACCESS_RW_INTERLEAVED: c_int = 3;
/// Frames per read or write: 10 ms at 48 kHz.
const PERIOD: usize = 480;

/// The libasound functions the mod uses, looked up once.
struct Alsa {
    open: unsafe extern "C" fn(*mut Pcm, *const c_char, c_int, c_int) -> c_int,
    set_params: unsafe extern "C" fn(Pcm, c_int, c_int, c_uint, c_uint, c_int, c_uint) -> c_int,
    readi: unsafe extern "C" fn(Pcm, *mut c_void, c_ulong) -> c_long,
    writei: unsafe extern "C" fn(Pcm, *const c_void, c_ulong) -> c_long,
    recover: unsafe extern "C" fn(Pcm, c_int, c_int) -> c_int,
    close: unsafe extern "C" fn(Pcm) -> c_int,
    strerror: unsafe extern "C" fn(c_int) -> *const c_char,
    name_hint: unsafe extern "C" fn(c_int, *const c_char, *mut *mut *mut c_void) -> c_int,
    get_hint: unsafe extern "C" fn(*const c_void, *const c_char) -> *mut c_char,
    free_hint: unsafe extern "C" fn(*mut *mut c_void) -> c_int,
}

fn alsa() -> Result<&'static Alsa, String> {
    static ALSA: OnceLock<Result<Alsa, String>> = OnceLock::new();
    ALSA.get_or_init(load).as_ref().map_err(Clone::clone)
}

#[allow(clippy::missing_transmute_annotations)]
fn load() -> Result<Alsa, String> {
    // SAFETY: dlopen and dlsym with valid C strings; each symbol is cast to the signature
    // alsa/asoundlib.h declares for it.
    unsafe {
        let mut lib = std::ptr::null_mut();
        for name in [c"libasound.so.2", c"libasound.so"] {
            lib = libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
            if !lib.is_null() {
                break;
            }
        }
        if lib.is_null() {
            return Err("libasound (ALSA) not found: install alsa-lib".into());
        }
        macro_rules! sym {
            ($name:literal) => {{
                let f = libc::dlsym(lib, concat!($name, "\0").as_ptr().cast());
                if f.is_null() {
                    return Err(concat!("libasound has no ", $name).into());
                }
                std::mem::transmute(f)
            }};
        }
        Ok(Alsa {
            open: sym!("snd_pcm_open"),
            set_params: sym!("snd_pcm_set_params"),
            readi: sym!("snd_pcm_readi"),
            writei: sym!("snd_pcm_writei"),
            recover: sym!("snd_pcm_recover"),
            close: sym!("snd_pcm_close"),
            strerror: sym!("snd_strerror"),
            name_hint: sym!("snd_device_name_hint"),
            get_hint: sym!("snd_device_name_get_hint"),
            free_hint: sym!("snd_device_name_free_hint"),
        })
    }
}

impl Alsa {
    fn error(&self, code: c_long) -> String {
        // SAFETY: snd_strerror returns a static string for any code.
        unsafe { CStr::from_ptr((self.strerror)(code as c_int)).to_string_lossy().into_owned() }
    }
}

/// The names of the microphones and speakers the system has now: ALSA's PCM device names, as
/// `aplay -L` and `arecord -L` list them, with `default` first.
pub fn names() -> (Vec<String>, Vec<String>) {
    let Ok(a) = alsa() else { return (Vec::new(), Vec::new()) };
    let (mut ins, mut outs) = (Vec::new(), Vec::new());
    // SAFETY: the hint list is walked up to its null terminator and freed once; each string
    // snd_device_name_get_hint returns is malloc'd and freed here.
    unsafe {
        let mut hints: *mut *mut c_void = std::ptr::null_mut();
        if (a.name_hint)(-1, c"pcm".as_ptr(), &mut hints) < 0 || hints.is_null() {
            return (ins, outs);
        }
        let take = |hint: *const c_void, key: &CStr| -> Option<String> {
            let p = (a.get_hint)(hint, key.as_ptr());
            if p.is_null() {
                return None;
            }
            let s = CStr::from_ptr(p).to_string_lossy().into_owned();
            libc::free(p.cast());
            Some(s)
        };
        let mut i = 0;
        while !(*hints.add(i)).is_null() {
            let hint = *hints.add(i);
            i += 1;
            let Some(name) = take(hint, c"NAME") else { continue };
            if name == "null" {
                continue;
            }
            // No IOID means the device does both.
            match take(hint, c"IOID").as_deref() {
                Some("Input") => ins.push(name),
                Some("Output") => outs.push(name),
                _ => {
                    ins.push(name.clone());
                    outs.push(name);
                }
            }
        }
        (a.free_hint)(hints);
    }
    for list in [&mut ins, &mut outs] {
        if let Some(i) = list.iter().position(|n| n == "default") {
            let d = list.remove(i);
            list.insert(0, d);
        }
    }
    (ins, outs)
}

/// An open PCM stream, closed on drop.
struct Stream {
    pcm: Pcm,
    channels: usize,
    rate: u32,
}

// SAFETY: a PCM handle is used by one thread at a time (the stream moves into its thread).
unsafe impl Send for Stream {}

impl Drop for Stream {
    fn drop(&mut self) {
        if let Ok(a) = alsa() {
            // SAFETY: the handle came from snd_pcm_open and is closed once.
            unsafe { (a.close)(self.pcm) };
        }
    }
}

impl Stream {
    /// Opens `device` at 48 kHz 16-bit with the first channel count it takes, letting ALSA
    /// convert the rate when the device needs it.
    fn open(device: &str, capture: bool, channels: &[u32], latency_us: u32) -> Result<Self, String> {
        let a = alsa()?;
        let name = CString::new(device).map_err(|_| "bad device name".to_string())?;
        let mut last = String::from("no usable format");
        for &ch in channels {
            let mut pcm: Pcm = std::ptr::null_mut();
            let stream = if capture { STREAM_CAPTURE } else { STREAM_PLAYBACK };
            // SAFETY: valid out-pointer and C string; the handle is closed if setup fails.
            unsafe {
                let r = (a.open)(&mut pcm, name.as_ptr(), stream, 0);
                if r < 0 {
                    return Err(format!("{device}: {}", a.error(r as c_long)));
                }
                let r = (a.set_params)(pcm, FORMAT_S16_LE, ACCESS_RW_INTERLEAVED, ch, SAMPLE_RATE, 1, latency_us);
                if r < 0 {
                    last = format!("{device}: {}", a.error(r as c_long));
                    (a.close)(pcm);
                    continue;
                }
            }
            return Ok(Self { pcm, channels: ch as usize, rate: SAMPLE_RATE });
        }
        Err(last)
    }

    /// The device picked for this direction when it opens, else `default`.
    fn open_chosen(capture: bool, channels: &[u32], latency_us: u32) -> Result<(Self, String), String> {
        let want = CHOSEN.lock().unwrap()[if capture { 0 } else { 1 }].clone();
        if let Some(Ok(s)) = want.as_deref().map(|w| Self::open(w, capture, channels, latency_us)) {
            return Ok((s, want.unwrap()));
        }
        Self::open("default", capture, channels, latency_us).map(|s| (s, "System default".into()))
    }

    /// Reads or writes `frames` frames, recovering from over- and underruns.
    /// Err means the stream is gone (the device was unplugged, say).
    fn transfer(&self, buf: *mut i16, frames: usize, capture: bool) -> Result<usize, String> {
        let a = alsa()?;
        loop {
            // SAFETY: buf holds `frames * channels` samples.
            let n = unsafe {
                if capture {
                    (a.readi)(self.pcm, buf.cast(), frames as c_ulong)
                } else {
                    (a.writei)(self.pcm, buf.cast_const().cast(), frames as c_ulong)
                }
            };
            if n >= 0 {
                return Ok(n as usize);
            }
            // SAFETY: a live handle and an error code it returned.
            if unsafe { (a.recover)(self.pcm, n as c_int, 1) } < 0 {
                return Err(a.error(n));
            }
        }
    }
}

pub struct AudioIo {
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
}

impl AudioIo {
    pub fn start(mixer: Arc<Mutex<Mixer>>, mic: Arc<MicQueue>, devices: Arc<Mutex<Devices>>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let mut threads = Vec::new();

        let output = Stream::open_chosen(false, &[2, 1], 60_000);
        let input = Stream::open_chosen(true, &[1, 2], 40_000);
        {
            let mut d = devices.lock().unwrap();
            d.output = output.as_ref().map(|(_, n)| n.clone()).map_err(Clone::clone);
            d.input = input.as_ref().map(|(_, n)| n.clone()).map_err(Clone::clone);
        }

        if let Ok((stream, _)) = output {
            let (flag, devices) = (stop.clone(), devices.clone());
            let spawned = std::thread::Builder::new().name("voicechat-speakers".into()).spawn(move || {
                let ch = stream.channels;
                let mut buf = vec![0i16; PERIOD * ch];
                let to_i16 = |v: f32| (v.clamp(-1.0, 1.0) * 32767.0) as i16;
                while !flag.load(Ordering::Relaxed) {
                    {
                        let mut m = mixer.lock().unwrap();
                        for frame in buf.chunks_mut(ch) {
                            let [l, r] = m.sample(stream.rate);
                            if ch == 1 {
                                frame[0] = to_i16((l + r) * 0.5);
                            } else {
                                frame[0] = to_i16(l);
                                frame[1] = to_i16(r);
                            }
                        }
                    }
                    let mut done = 0;
                    while done < PERIOD {
                        match stream.transfer(buf[done * ch..].as_mut_ptr(), PERIOD - done, false) {
                            Ok(n) => done += n,
                            Err(e) => {
                                eprintln!("voicechat: speaker error: {e}");
                                devices.lock().unwrap().output = Err(e);
                                return;
                            }
                        }
                    }
                }
            });
            threads.extend(spawned.ok());
        }

        if let Ok((stream, _)) = input {
            let (flag, devices) = (stop.clone(), devices.clone());
            let spawned = std::thread::Builder::new().name("voicechat-microphone".into()).spawn(move || {
                let ch = stream.channels;
                let mut buf = vec![0i16; PERIOD * ch];
                let mut resampler = Resampler::new(stream.rate);
                let mut mono = Vec::with_capacity(PERIOD);
                while !flag.load(Ordering::Relaxed) {
                    let n = match stream.transfer(buf.as_mut_ptr(), PERIOD, true) {
                        Ok(n) => n,
                        Err(e) => {
                            eprintln!("voicechat: microphone error: {e}");
                            devices.lock().unwrap().input = Err(e);
                            return;
                        }
                    };
                    mono.clear();
                    for frame in buf[..n * ch].chunks(ch) {
                        let sum: f32 = frame.iter().map(|&s| f32::from(s) / 32768.0).sum();
                        resampler.push(sum / ch as f32, &mut mono);
                    }
                    mic.push(&mono);
                }
            });
            threads.extend(spawned.ok());
        }

        Self { stop, threads }
    }
}

impl Drop for AudioIo {
    fn drop(&mut self) {
        // Each thread notices within one 10 ms period, as reads and writes block that long.
        self.stop.store(true, Ordering::Relaxed);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}
