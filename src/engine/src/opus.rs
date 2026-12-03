//! Opus for the voice: 48 kHz mono, 20 ms frames, as Simple Voice Chat codes
//! them. Pure Rust (`rusty-opus`, the version Horizon's own game locks:
//! RFC 6716 conformant, interoperates with libopus), so the mod needs no
//! opus.dll: 1.x loaded the system's libopus and failed without one.
use rusty_opus::{Application, OpusDecoder, OpusEncoder};

pub const SAMPLE_RATE: u32 = 48_000;
pub const FRAME: usize = 960;

pub const APPLICATION_VOIP: i32 = 2048;
pub const APPLICATION_AUDIO: i32 = 2049;
pub const APPLICATION_RESTRICTED_LOWDELAY: i32 = 2051;

/// Always available now that Opus is built in.
pub fn check() -> Result<(), String> {
    Ok(())
}

fn application(code: i32) -> Application {
    match code {
        APPLICATION_AUDIO => Application::Audio,
        APPLICATION_RESTRICTED_LOWDELAY => Application::RestrictedLowDelay,
        _ => Application::Voip,
    }
}

pub struct Encoder {
    inner: OpusEncoder,
    application: i32,
    max_bytes: usize,
}

impl Encoder {
    /// `max_bytes`: the server's MTU, Opus's 1275 at most.
    pub fn new(application_code: i32, max_bytes: usize) -> Result<Self, String> {
        let inner = OpusEncoder::new(SAMPLE_RATE as i32, 1, application(application_code))
            .map_err(|e| format!("Opus encoder: {e:?}"))?;
        Ok(Self { inner, application: application_code, max_bytes: max_bytes.clamp(64, 1275) })
    }

    pub fn encode(&mut self, frame: &[i16; FRAME]) -> Result<Vec<u8>, String> {
        let pcm: Vec<f32> = frame.iter().map(|&v| f32::from(v) / 32768.0).collect();
        let mut out = vec![0u8; self.max_bytes];
        let n = self.inner.encode(&pcm, FRAME, &mut out).map_err(|e| format!("Opus encode: {e:?}"))?;
        out.truncate(n);
        Ok(out)
    }

    /// A fresh encoder state (`OPUS_RESET_STATE`).
    pub fn reset(&mut self) {
        if let Ok(e) = Self::new(self.application, self.max_bytes) {
            *self = e;
        }
    }
}

pub struct Decoder {
    inner: OpusDecoder,
}

impl Decoder {
    pub fn new() -> Result<Self, String> {
        let inner = OpusDecoder::new(SAMPLE_RATE as i32, 1).map_err(|e| format!("Opus decoder: {e:?}"))?;
        Ok(Self { inner })
    }

    /// A frame from `packet`; None conceals a lost one, and `fec` rebuilds
    /// the lost frame before `packet` from the redundancy in it.
    pub fn decode(&mut self, packet: Option<&[u8]>, fec: bool) -> Vec<i16> {
        let mut pcm = vec![0f32; FRAME];
        let data = packet.unwrap_or(&[]);
        let n = if fec {
            self.inner.decode_fec(data, FRAME, &mut pcm)
        } else {
            self.inner.decode(data, FRAME, &mut pcm)
        };
        match n {
            Ok(n) => {
                pcm.truncate(n.min(FRAME));
                pcm.resize(FRAME, 0.0);
                pcm.iter().map(|&v| (v.clamp(-1.0, 1.0) * 32767.0) as i16).collect()
            }
            Err(_) => vec![0; FRAME],
        }
    }

    /// A fresh decoder state (`OPUS_RESET_STATE`).
    pub fn reset(&mut self) {
        if let Ok(d) = Self::new() {
            *self = d;
        }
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
