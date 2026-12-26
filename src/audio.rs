//! Phone audio playback (scrcpy raw stream: signed 16-bit little-endian, stereo, 48 kHz).
//!
//! The pure parts (latency-limited buffer, resampling, channel mapping) are
//! plain code with unit tests; only [`spawn`] touches the sound card.

use std::collections::VecDeque;

pub const SRC_RATE: u32 = 48_000;
/// Above this much queued audio we drop the oldest samples to catch up.
const MAX_LATENCY_MS: usize = 200;
/// ... down to this much.
const TARGET_LATENCY_MS: usize = 60;

/// FIFO of stereo frames with a hard latency cap.
pub struct AudioBuf {
    q: VecDeque<(i16, i16)>,
}

impl AudioBuf {
    pub fn new() -> Self {
        Self { q: VecDeque::new() }
    }

    /// Append interleaved s16le stereo bytes. Incomplete trailing frames are ignored.
    pub fn push_bytes(&mut self, bytes: &[u8]) {
        for f in bytes.chunks_exact(4) {
            self.q.push_back((
                i16::from_le_bytes([f[0], f[1]]),
                i16::from_le_bytes([f[2], f[3]]),
            ));
        }
        let max = SRC_RATE as usize * MAX_LATENCY_MS / 1000;
        if self.q.len() > max {
            let keep = SRC_RATE as usize * TARGET_LATENCY_MS / 1000;
            let drop = self.q.len() - keep;
            self.q.drain(..drop);
        }
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.q.len()
    }

    fn peek(&self, i: usize) -> Option<(i16, i16)> {
        self.q.get(i).copied()
    }

    fn advance(&mut self, n: usize) {
        let n = n.min(self.q.len());
        self.q.drain(..n);
    }
}

/// Linear-interpolating resampler from 48 kHz stereo to the device format.
pub struct Resampler {
    step: f64,
    pos: f64,
    channels: usize,
}

impl Resampler {
    pub fn new(device_rate: u32, device_channels: usize) -> Self {
        Self {
            step: f64::from(SRC_RATE) / f64::from(device_rate.max(1)),
            pos: 0.0,
            channels: device_channels.max(1),
        }
    }

    /// Fill `out` (interleaved f32 in the device channel layout). Missing input becomes silence.
    pub fn fill(&mut self, buf: &mut AudioBuf, out: &mut [f32]) {
        let ch = self.channels;
        for frame in out.chunks_mut(ch) {
            let i = self.pos as usize;
            let (l, r) = match (buf.peek(i), buf.peek(i + 1)) {
                (Some(a), Some(b)) => {
                    let t = (self.pos - i as f64) as f32;
                    (
                        f32::from(a.0) + (f32::from(b.0) - f32::from(a.0)) * t,
                        f32::from(a.1) + (f32::from(b.1) - f32::from(a.1)) * t,
                    )
                }
                (Some(a), None) => (f32::from(a.0), f32::from(a.1)),
                _ => {
                    frame.fill(0.0);
                    continue;
                }
            };
            let (l, r) = (l / 32768.0, r / 32768.0);
            match ch {
                1 => frame[0] = (l + r) * 0.5,
                _ => {
                    frame[0] = l;
                    frame[1] = r;
                    for s in frame.iter_mut().skip(2) {
                        *s = 0.0;
                    }
                }
            }
            self.pos += self.step;
            let whole = self.pos as usize;
            if whole > 0 {
                buf.advance(whole);
                self.pos -= whole as f64;
            }
        }
    }
}

#[cfg(feature = "audio")]
mod player {
    use super::*;
    use crate::protocol;
    use anyhow::{anyhow, Result};
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{FromSample, SampleFormat, SizedSample};
    use std::io::Read;
    use std::net::TcpStream;
    use std::sync::{Arc, Mutex};

    fn build<T: SizedSample + FromSample<f32>>(
        device: &cpal::Device,
        cfg: &cpal::StreamConfig,
        shared: Arc<Mutex<AudioBuf>>,
    ) -> Result<cpal::Stream> {
        let mut rs = Resampler::new(cfg.sample_rate, usize::from(cfg.channels));
        let mut tmp: Vec<f32> = Vec::new();
        device
            .build_output_stream(
                *cfg,
                move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                    tmp.resize(data.len(), 0.0);
                    match shared.lock() {
                        Ok(mut b) => rs.fill(&mut b, &mut tmp),
                        Err(_) => tmp.fill(0.0),
                    }
                    for (o, s) in data.iter_mut().zip(tmp.iter()) {
                        *o = T::from_sample(*s);
                    }
                },
                |e| eprintln!("audio output error: {e}"),
                None,
            )
            .map_err(|e| anyhow!("{e}"))
    }

    fn open(shared: Arc<Mutex<AudioBuf>>) -> Result<cpal::Stream> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| anyhow!("no audio output device"))?;
        let supported = device.default_output_config().map_err(|e| anyhow!("{e}"))?;
        let fmt = supported.sample_format();
        let cfg: cpal::StreamConfig = supported.into();
        let stream = match fmt {
            SampleFormat::F32 => build::<f32>(&device, &cfg, shared)?,
            SampleFormat::I16 => build::<i16>(&device, &cfg, shared)?,
            SampleFormat::U16 => build::<u16>(&device, &cfg, shared)?,
            other => return Err(anyhow!("unsupported sample format {other}")),
        };
        stream.play().map_err(|e| anyhow!("{e}"))?;
        Ok(stream)
    }

    pub fn spawn(mut sock: TcpStream) -> Result<()> {
        std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || {
                // 0 = audio disabled on the phone, 1 = capture failed (e.g. Android older than 11).
                match protocol::read_u32(&mut sock) {
                    Ok(c) if c == protocol::CODEC_RAW => {}
                    Ok(_) | Err(_) => return,
                }
                let shared = Arc::new(Mutex::new(AudioBuf::new()));
                // The stream is not Send, so it lives on this thread.
                let _stream = match open(shared.clone()) {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("audio disabled: {e}");
                        let mut buf = [0u8; 8192];
                        while matches!(sock.read(&mut buf), Ok(n) if n > 0) {}
                        return;
                    }
                };
                let mut data = Vec::new();
                while let Ok(h) = protocol::read_packet_header(&mut sock) {
                    data.resize(h.size as usize, 0);
                    if sock.read_exact(&mut data).is_err() {
                        break;
                    }
                    if h.config {
                        continue;
                    }
                    if let Ok(mut b) = shared.lock() {
                        b.push_bytes(&data);
                    }
                }
            })?;
        Ok(())
    }
}

#[cfg(feature = "audio")]
pub use player::spawn;

#[cfg(not(feature = "audio"))]
pub fn spawn(sock: std::net::TcpStream) -> anyhow::Result<()> {
    use std::io::Read;
    std::thread::Builder::new()
        .name("audio-drain".into())
        .spawn(move || {
            let mut s = sock;
            let mut buf = [0u8; 8192];
            while matches!(s.read(&mut buf), Ok(n) if n > 0) {}
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stereo(frames: &[(i16, i16)]) -> Vec<u8> {
        frames
            .iter()
            .flat_map(|(l, r)| [l.to_le_bytes(), r.to_le_bytes()].concat())
            .collect()
    }

    #[test]
    fn same_rate_passes_samples_through() {
        let mut b = AudioBuf::new();
        b.push_bytes(&stereo(&[(16384, -16384), (0, 0), (32767, 0), (1, 1)]));
        let mut rs = Resampler::new(48_000, 2);
        let mut out = vec![9.0f32; 6];
        rs.fill(&mut b, &mut out);
        assert_eq!(out[0], 0.5);
        assert_eq!(out[1], -0.5);
        assert_eq!(&out[2..4], &[0.0, 0.0]);
        assert!((out[4] - 32767.0 / 32768.0).abs() < 1e-6);
    }

    #[test]
    fn underrun_gives_silence_and_mono_downmix_works() {
        let mut b = AudioBuf::new();
        let mut rs = Resampler::new(48_000, 1);
        let mut out = vec![1.0f32; 4];
        rs.fill(&mut b, &mut out);
        assert_eq!(out, vec![0.0; 4]);
        b.push_bytes(&stereo(&[(16384, 0), (16384, 0)]));
        let mut out = vec![0.0f32; 2];
        rs.fill(&mut b, &mut out);
        assert_eq!(out[0], 0.25);
    }

    #[test]
    fn resamples_to_44100_consuming_the_right_amount() {
        let mut b = AudioBuf::new();
        let frames: Vec<(i16, i16)> = (0..4800).map(|i| (i as i16, i as i16)).collect();
        b.push_bytes(&stereo(&frames));
        let mut rs = Resampler::new(44_100, 2);
        let mut out = vec![0.0f32; 2 * 4410]; // 0.1 s at 44.1 kHz
        rs.fill(&mut b, &mut out);
        let left = 4800 - b.len();
        assert!((4795..=4800).contains(&left), "consumed {left}");
        // rising ramp stays monotonic
        assert!(out
            .chunks(2)
            .collect::<Vec<_>>()
            .windows(2)
            .all(|w| w[1][0] >= w[0][0]));
    }

    #[test]
    fn latency_is_capped() {
        let mut b = AudioBuf::new();
        let big = vec![0u8; 4 * 48_000]; // one second
        b.push_bytes(&big);
        assert_eq!(b.len(), 48_000 * 60 / 1000);
        b.push_bytes(&[1, 2, 3]); // partial frame ignored
        assert_eq!(b.len(), 48_000 * 60 / 1000);
    }
}
