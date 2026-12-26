//! A connection to a running scrcpy server: handshake, background threads for
//! video, control, clipboard events and (optionally) audio.

use crate::protocol::{self, ControlMsg, DeviceMsg, DEVICE_NAME_LEN};
use crate::video::{SharedFrame, VideoDecoder};
use anyhow::{anyhow, bail, Context, Result};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub enum Event {
    /// A new picture is available in [`Session::frame`].
    Frame,
    /// The phone's clipboard (after Ctrl+C / Ctrl+X on the phone).
    Clipboard(String),
    /// The connection ended; the string says why.
    Disconnected(String),
}

pub type Notify = Arc<dyn Fn(Event) + Send + Sync>;

pub struct Connection {
    pub video: TcpStream,
    pub audio: Option<TcpStream>,
    pub control: TcpStream,
    pub device_name: String,
    pub size: (u32, u32),
}

fn read_exact_n<R: Read>(r: &mut R, n: usize) -> std::io::Result<Vec<u8>> {
    let mut v = vec![0u8; n];
    r.read_exact(&mut v)?;
    Ok(v)
}

/// Connect to the scrcpy server behind an `adb forward` (or any TCP port) and
/// run the handshake. The server accepts the sockets in the order
/// video, audio, control, and sends a dummy byte on the first one.
pub fn connect(port: u16, audio: bool, attempts: u32, delay: Duration) -> Result<Connection> {
    let addr = ("127.0.0.1", port);
    let mut first: Option<TcpStream> = None;
    let mut last_err = String::from("no attempt made");
    for i in 0..attempts {
        match TcpStream::connect(addr) {
            Ok(mut s) => {
                s.set_read_timeout(Some(Duration::from_secs(3))).ok();
                let mut b = [0u8; 1];
                match s.read(&mut b) {
                    Ok(1) => {
                        first = Some(s);
                        break;
                    }
                    Ok(_) => last_err = "the server closed the connection".into(),
                    Err(e) => last_err = e.to_string(),
                }
            }
            Err(e) => last_err = e.to_string(),
        }
        if i + 1 < attempts {
            std::thread::sleep(delay);
        }
    }
    let mut video =
        first.ok_or_else(|| anyhow!("could not reach the scrcpy server ({last_err})"))?;

    let audio_sock = if audio {
        Some(TcpStream::connect(addr).context("audio socket")?)
    } else {
        None
    };
    let control = TcpStream::connect(addr).context("control socket")?;
    control.set_nodelay(true).ok();

    let name_raw = read_exact_n(&mut video, DEVICE_NAME_LEN).context("reading the device name")?;
    let end = name_raw
        .iter()
        .position(|b| *b == 0)
        .unwrap_or(name_raw.len());
    let device_name = String::from_utf8_lossy(&name_raw[..end]).into_owned();
    let codec = protocol::read_u32(&mut video).context("reading the video codec")?;
    if codec != protocol::CODEC_H264 {
        bail!("unexpected video codec 0x{codec:08x} (only H.264 is supported)");
    }
    let w = protocol::read_u32(&mut video)?;
    let h = protocol::read_u32(&mut video)?;
    video.set_read_timeout(None).ok();
    Ok(Connection {
        video,
        audio: audio_sock,
        control,
        device_name,
        size: (w, h),
    })
}

/// Drop redundant MOVE events: only the newest MOVE of a pointer matters as
/// long as nothing else happened to that pointer in between.
pub fn coalesce(msgs: Vec<ControlMsg>) -> Vec<ControlMsg> {
    let mut out: Vec<Option<ControlMsg>> = Vec::with_capacity(msgs.len());
    let mut last_move: HashMap<u64, usize> = HashMap::new();
    for m in msgs {
        if let ControlMsg::Touch { action, id, .. } = &m {
            if *action == protocol::ACTION_MOVE {
                if let Some(i) = last_move.insert(*id, out.len()) {
                    out[i] = None;
                }
            } else {
                last_move.remove(id);
            }
        }
        out.push(Some(m));
    }
    out.into_iter().flatten().collect()
}

pub struct Session {
    pub device_name: String,
    pub size: (u32, u32),
    pub frame: Arc<SharedFrame>,
    tx: Sender<ControlMsg>,
    shutdown: Vec<TcpStream>,
}

impl Session {
    pub fn start(conn: Connection, notify: Notify, enable_audio: bool) -> Result<Session> {
        let frame = Arc::new(SharedFrame::default());
        let (tx, rx) = mpsc::channel::<ControlMsg>();
        let mut shutdown = vec![conn.video.try_clone()?, conn.control.try_clone()?];

        // video
        {
            let frame = frame.clone();
            let notify = notify.clone();
            let tx = tx.clone();
            let mut sock = conn.video;
            let mut decoder = VideoDecoder::new()?;
            std::thread::Builder::new()
                .name("video".into())
                .spawn(move || {
                    let why = match video_loop(&mut sock, &mut decoder, &frame, &notify, &tx) {
                        Ok(()) => "the phone closed the video stream".to_string(),
                        Err(e) => format!("video stream ended: {e:#}"),
                    };
                    notify(Event::Disconnected(why));
                })?;
        }

        // control: writer
        {
            let mut sock = conn.control.try_clone()?;
            std::thread::Builder::new()
                .name("control-out".into())
                .spawn(move || control_writer(&mut sock, rx))?;
        }
        // control: reader (clipboard from the phone)
        {
            let mut sock = conn.control;
            let notify = notify.clone();
            std::thread::Builder::new()
                .name("control-in".into())
                .spawn(move || loop {
                    match protocol::read_device_msg(&mut sock) {
                        Ok(DeviceMsg::Clipboard(t)) => notify(Event::Clipboard(t)),
                        Ok(_) => {}
                        Err(_) => break,
                    }
                })?;
        }

        // audio
        if let Some(sock) = conn.audio {
            shutdown.push(sock.try_clone()?);
            if enable_audio {
                crate::audio::spawn(sock)?;
            } else {
                // Drain so the server never blocks on a full socket.
                std::thread::Builder::new()
                    .name("audio-drain".into())
                    .spawn(move || {
                        let mut s = sock;
                        let mut buf = [0u8; 8192];
                        while matches!(s.read(&mut buf), Ok(n) if n > 0) {}
                    })?;
            }
        }

        Ok(Session {
            device_name: conn.device_name,
            size: conn.size,
            frame,
            tx,
            shutdown,
        })
    }

    pub fn send(&self, m: ControlMsg) {
        let _ = self.tx.send(m);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        for s in &self.shutdown {
            let _ = s.shutdown(Shutdown::Both);
        }
    }
}

fn video_loop(
    sock: &mut TcpStream,
    dec: &mut VideoDecoder,
    shared: &SharedFrame,
    notify: &Notify,
    tx: &Sender<ControlMsg>,
) -> Result<()> {
    let mut buf: Vec<u8> = Vec::new();
    let mut last_reset: Option<Instant> = None;
    loop {
        let h = match protocol::read_packet_header(sock) {
            Ok(h) => h,
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        buf.resize(h.size as usize, 0);
        sock.read_exact(&mut buf)?;
        let produced = {
            let mut f = shared.frame.lock().unwrap();
            dec.push(&buf, &mut f)
        };
        match produced {
            Ok(true) => {
                if !shared.pending.swap(true, Ordering::AcqRel) {
                    notify(Event::Frame);
                }
            }
            Ok(false) => {}
            Err(_) => {
                // Corrupt or missing reference frames: ask for a fresh key frame (at most once a second).
                if last_reset.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
                    last_reset = Some(Instant::now());
                    let _ = tx.send(ControlMsg::ResetVideo);
                }
            }
        }
    }
}

fn control_writer(sock: &mut TcpStream, rx: Receiver<ControlMsg>) {
    let mut bytes = Vec::with_capacity(256);
    while let Ok(first) = rx.recv() {
        let mut batch = vec![first];
        while let Ok(m) = rx.try_recv() {
            batch.push(m);
        }
        bytes.clear();
        for m in coalesce(batch) {
            m.serialize(&mut bytes);
        }
        if sock.write_all(&bytes).is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{ACTION_DOWN, ACTION_MOVE, ACTION_UP};

    fn t(action: u8, id: u64, x: i32) -> ControlMsg {
        ControlMsg::Touch {
            action,
            id,
            x,
            y: 0,
            w: 100,
            h: 100,
            pressure: 1.0,
        }
    }

    #[test]
    fn coalesce_keeps_only_the_latest_move_per_pointer() {
        let v = coalesce(vec![
            t(ACTION_DOWN, 1, 0),
            t(ACTION_MOVE, 1, 1),
            t(ACTION_MOVE, 2, 5),
            t(ACTION_MOVE, 1, 2),
            t(ACTION_MOVE, 1, 3),
            t(ACTION_UP, 1, 3),
            t(ACTION_MOVE, 2, 6),
        ]);
        let xs: Vec<(u8, u64, i32)> = v
            .iter()
            .map(|m| match m {
                ControlMsg::Touch { action, id, x, .. } => (*action, *id, *x),
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(
            xs,
            vec![
                (ACTION_DOWN, 1, 0),
                (ACTION_MOVE, 1, 3),
                (ACTION_UP, 1, 3),
                (ACTION_MOVE, 2, 6)
            ]
        );
    }

    #[test]
    fn coalesce_never_merges_across_down_or_up() {
        let v = coalesce(vec![
            t(ACTION_MOVE, 1, 1),
            t(ACTION_UP, 1, 1),
            t(ACTION_DOWN, 1, 2),
            t(ACTION_MOVE, 1, 3),
        ]);
        assert_eq!(v.len(), 4);
        let v = coalesce(vec![
            ControlMsg::RotateDevice,
            t(ACTION_MOVE, 1, 1),
            ControlMsg::RotateDevice,
        ]);
        assert_eq!(v.len(), 3);
    }
}
