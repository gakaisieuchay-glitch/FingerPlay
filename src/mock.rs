#![allow(dead_code)]
//! A fake phone that speaks the scrcpy 3.3.4 server protocol over TCP.
//!
//! Used by the unit tests and by `examples/mock_phone.rs` so the whole client
//! (handshake, H.264 decode, input, clipboard) can be exercised without a real
//! Android device. Self-contained on purpose: it does not use the client's own
//! protocol code, so it is an independent check of the wire format.

use openh264::encoder::Encoder;
use openh264::formats::YUVBuffer;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub type Sink = Arc<dyn Fn(String) + Send + Sync>;

pub const BG: (u8, u8, u8) = (50, 160, 110); // dark blue in Y U V

/// I420 picture: blue background with a white square at `x`.
pub fn make_picture(w: usize, h: usize, x: usize) -> Vec<u8> {
    let mut yuv = vec![0u8; w * h * 3 / 2];
    let (ys, rest) = yuv.split_at_mut(w * h);
    let (us, vs) = rest.split_at_mut(w * h / 4);
    ys.fill(BG.0);
    us.fill(BG.1);
    vs.fill(BG.2);
    let (sx, sy, sz) = (x.min(w - 32), h / 2 - 16, 32usize);
    for row in sy..sy + sz {
        for col in sx..sx + sz {
            ys[row * w + col] = 235;
        }
    }
    for row in sy / 2..(sy + sz) / 2 {
        for col in sx / 2..(sx + sz) / 2 {
            us[row * (w / 2) + col] = 128;
            vs[row * (w / 2) + col] = 128;
        }
    }
    yuv
}

/// Split an Annex B stream into NAL units (start code included).
pub fn split_nals(data: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= data.len() {
        if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
            starts.push(if i > 0 && data[i - 1] == 0 { i - 1 } else { i });
            i += 3;
        } else {
            i += 1;
        }
    }
    starts
        .iter()
        .enumerate()
        .map(|(k, s)| &data[*s..starts.get(k + 1).copied().unwrap_or(data.len())])
        .collect()
}

fn nal_type(nal: &[u8]) -> u8 {
    let off = if nal.starts_with(&[0, 0, 0, 1]) { 4 } else { 3 };
    nal.get(off).map_or(0, |b| b & 0x1f)
}

fn packet(flags: u64, pts: u64, payload: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(12 + payload.len());
    v.extend_from_slice(&(flags | pts).to_be_bytes());
    v.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    v.extend_from_slice(payload);
    v
}

fn be32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

fn read_n(s: &mut TcpStream, n: usize) -> Option<Vec<u8>> {
    let mut v = vec![0u8; n];
    s.read_exact(&mut v).ok()?;
    Some(v)
}

/// Read and describe control messages until the socket closes.
fn control_loop(mut s: TcpStream, log: Sink) {
    loop {
        let Some(t) = read_n(&mut s, 1) else { return };
        let line = match t[0] {
            0 => {
                let Some(b) = read_n(&mut s, 13) else { return };
                format!(
                    "key action={} code={} repeat={} meta={}",
                    b[0],
                    be32(&b[1..5]),
                    be32(&b[5..9]),
                    be32(&b[9..13])
                )
            }
            1 => {
                let Some(l) = read_n(&mut s, 4) else { return };
                let Some(b) = read_n(&mut s, be32(&l) as usize) else {
                    return;
                };
                format!("text {}", String::from_utf8_lossy(&b))
            }
            2 => {
                let Some(b) = read_n(&mut s, 31) else { return };
                let id = u64::from_be_bytes(b[1..9].try_into().unwrap());
                format!(
                    "touch action={} id={} x={} y={} w={} h={} pressure={}",
                    b[0],
                    id,
                    be32(&b[9..13]),
                    be32(&b[13..17]),
                    u16::from_be_bytes([b[17], b[18]]),
                    u16::from_be_bytes([b[19], b[20]]),
                    u16::from_be_bytes([b[21], b[22]])
                )
            }
            3 => {
                let Some(b) = read_n(&mut s, 20) else { return };
                format!(
                    "scroll x={} y={} h={} v={}",
                    be32(&b[0..4]),
                    be32(&b[4..8]),
                    i16::from_be_bytes([b[12], b[13]]),
                    i16::from_be_bytes([b[14], b[15]])
                )
            }
            5 => "expand_notifications".into(),
            7 => "collapse_panels".into(),
            8 => {
                let Some(b) = read_n(&mut s, 1) else { return };
                let text = b"mock clipboard";
                let mut m = vec![0u8];
                m.extend_from_slice(&(text.len() as u32).to_be_bytes());
                m.extend_from_slice(text);
                let _ = s.write_all(&m);
                format!("get_clipboard copy_key={}", b[0])
            }
            9 => {
                let Some(h) = read_n(&mut s, 13) else { return };
                let Some(b) = read_n(&mut s, be32(&h[9..13]) as usize) else {
                    return;
                };
                format!(
                    "set_clipboard paste={} {}",
                    h[8],
                    String::from_utf8_lossy(&b)
                )
            }
            10 => {
                let Some(b) = read_n(&mut s, 1) else { return };
                format!("display_power {}", b[0])
            }
            11 => "rotate".into(),
            17 => "reset_video".into(),
            other => {
                log(format!("unknown control message type {other}"));
                return;
            }
        };
        log(line);
    }
}

fn video_loop(mut s: TcpStream, w: usize, h: usize, stop: Arc<AtomicBool>) {
    let Ok(mut enc) = Encoder::new() else { return };
    let mut frame_no = 0usize;
    while !stop.load(Ordering::Relaxed) {
        let x = (frame_no * 4) % (w - 32);
        let yuv = YUVBuffer::from_vec(make_picture(w, h, x), w, h);
        let Ok(bits) = enc.encode(&yuv) else { return };
        let data = bits.to_vec();
        let pts = (frame_no as u64) * 33_333;
        if frame_no == 0 {
            // The real server sends SPS/PPS as a separate "config" packet first.
            let nals = split_nals(&data);
            let cfg: Vec<u8> = nals
                .iter()
                .filter(|n| matches!(nal_type(n), 7 | 8))
                .flat_map(|n| n.iter().copied())
                .collect();
            let rest: Vec<u8> = nals
                .iter()
                .filter(|n| !matches!(nal_type(n), 7 | 8))
                .flat_map(|n| n.iter().copied())
                .collect();
            if s.write_all(&packet(1 << 63, 0, &cfg)).is_err()
                || s.write_all(&packet(1 << 62, pts, &rest)).is_err()
            {
                return;
            }
        } else if s.write_all(&packet(0, pts, &data)).is_err() {
            return;
        }
        frame_no += 1;
        std::thread::sleep(Duration::from_millis(33));
    }
}

fn audio_loop(mut s: TcpStream, stop: Arc<AtomicBool>) {
    let mut t = 0usize;
    while !stop.load(Ordering::Relaxed) {
        let mut pcm = Vec::with_capacity(960 * 4);
        for _ in 0..960 {
            let v = (((t as f64) * 440.0 * std::f64::consts::TAU / 48_000.0).sin() * 8000.0) as i16;
            pcm.extend_from_slice(&v.to_le_bytes());
            pcm.extend_from_slice(&v.to_le_bytes());
            t += 1;
        }
        if s.write_all(&packet(0, (t as u64) * 20, &pcm)).is_err() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Accept the video, (audio), control sockets like the real server does and
/// keep serving until they close. Returns the sockets so the caller can shut them down.
pub fn serve(
    listener: TcpListener,
    w: usize,
    h: usize,
    audio: bool,
    log: Sink,
    stop: Arc<AtomicBool>,
) -> Vec<TcpStream> {
    let mut keep = Vec::new();
    let Ok((mut video, _)) = listener.accept() else {
        return keep;
    };
    let mut hello = vec![0u8]; // dummy byte
    let mut name = b"Mock Phone".to_vec();
    name.resize(64, 0);
    hello.extend_from_slice(&name);
    hello.extend_from_slice(&0x6832_3634u32.to_be_bytes()); // "h264"
    hello.extend_from_slice(&(w as u32).to_be_bytes());
    hello.extend_from_slice(&(h as u32).to_be_bytes());
    if video.write_all(&hello).is_err() {
        return keep;
    }
    keep.push(video.try_clone().unwrap());
    {
        let stop = stop.clone();
        std::thread::spawn(move || video_loop(video, w, h, stop));
    }
    if audio {
        let Ok((mut a, _)) = listener.accept() else {
            return keep;
        };
        if a.write_all(&0x0072_6177u32.to_be_bytes()).is_err() {
            return keep;
        }
        keep.push(a.try_clone().unwrap());
        let stop = stop.clone();
        std::thread::spawn(move || audio_loop(a, stop));
    }
    let Ok((c, _)) = listener.accept() else {
        return keep;
    };
    keep.push(c.try_clone().unwrap());
    std::thread::spawn(move || control_loop(c, log));
    keep
}

/// Test helper: a mock phone on an ephemeral port that records its control log.
pub struct MockPhone {
    pub port: u16,
    pub log: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    socks: Arc<Mutex<Vec<TcpStream>>>,
}

impl MockPhone {
    pub fn start(w: usize, h: usize, audio: bool) -> MockPhone {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let log = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let socks = Arc::new(Mutex::new(Vec::new()));
        {
            let (log2, stop2, socks2) = (log.clone(), stop.clone(), socks.clone());
            std::thread::spawn(move || {
                let sink: Sink = Arc::new(move |l| log2.lock().unwrap().push(l));
                let s = serve(listener, w, h, audio, sink, stop2);
                socks2.lock().unwrap().extend(s);
            });
        }
        MockPhone {
            port,
            log,
            stop,
            socks,
        }
    }

    pub fn wait_for(&self, pred: impl Fn(&[String]) -> bool, secs: u64) -> bool {
        let end = std::time::Instant::now() + Duration::from_secs(secs);
        while std::time::Instant::now() < end {
            if pred(&self.log.lock().unwrap()) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    pub fn lines(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
}

impl Drop for MockPhone {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for s in self.socks.lock().unwrap().iter() {
            let _ = s.shutdown(Shutdown::Both);
        }
    }
}
