//! Client side of the scrcpy 3.3.4 wire protocol.
//!
//! Layouts were checked against `app/src/control_msg.c`, `app/src/device_msg.c`
//! and `doc/develop.md` of the scrcpy v3.3.4 tag. The protocol is internal to
//! scrcpy and only works with a matching server version.

use std::io::{self, Read};

pub const ACTION_DOWN: u8 = 0;
pub const ACTION_UP: u8 = 1;
pub const ACTION_MOVE: u8 = 2;

pub const KEY_DOWN: u8 = 0;
pub const KEY_UP: u8 = 1;

/// Android `KeyEvent` meta state bits.
pub const META_SHIFT: u32 = 0x1;
pub const META_ALT: u32 = 0x2;
pub const META_CTRL: u32 = 0x1000;

pub const DEVICE_NAME_LEN: usize = 64;
pub const CODEC_H264: u32 = 0x6832_3634;
pub const CODEC_RAW: u32 = 0x0072_6177;

pub const FLAG_CONFIG: u64 = 1 << 63;
pub const FLAG_KEY_FRAME: u64 = 1 << 62;

const INJECT_TEXT_MAX: usize = 300;
const CLIPBOARD_MAX: usize = (1 << 18) - 14;
const MAX_PACKET: u32 = 64 * 1024 * 1024;

/// Android key codes used by the tool.
pub mod keycode {
    pub const HOME: u32 = 3;
    pub const BACK: u32 = 4;
    pub const VOLUME_UP: u32 = 24;
    pub const VOLUME_DOWN: u32 = 25;
    pub const APP_SWITCH: u32 = 187;
    pub const ENTER: u32 = 66;
}

#[derive(Clone, Debug, PartialEq)]
pub enum ControlMsg {
    Key {
        action: u8,
        keycode: u32,
        repeat: u32,
        meta: u32,
    },
    Text(String),
    Touch {
        action: u8,
        id: u64,
        x: i32,
        y: i32,
        w: u16,
        h: u16,
        pressure: f32,
    },
    Scroll {
        x: i32,
        y: i32,
        w: u16,
        h: u16,
        hscroll: f32,
        vscroll: f32,
    },
    ExpandNotifications,
    CollapsePanels,
    /// `copy_key`: 0 = none, 1 = copy, 2 = cut.
    GetClipboard {
        copy_key: u8,
    },
    SetClipboard {
        seq: u64,
        paste: bool,
        text: String,
    },
    SetDisplayPower(bool),
    RotateDevice,
    ResetVideo,
}

fn truncate_utf8(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut i = max;
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    &s[..i]
}

/// scrcpy `sc_float_to_u16fp`: [0, 1] -> u16.
fn float_to_u16fp(f: f32) -> u16 {
    ((f.clamp(0.0, 1.0) * 65536.0) as u32).min(0xffff) as u16
}

/// scrcpy `sc_float_to_i16fp`: [-1, 1] -> i16.
fn float_to_i16fp(f: f32) -> i16 {
    ((f.clamp(-1.0, 1.0) * 32768.0) as i32).clamp(-0x8000, 0x7fff) as i16
}

fn put_position(out: &mut Vec<u8>, x: i32, y: i32, w: u16, h: u16) {
    out.extend_from_slice(&(x as u32).to_be_bytes());
    out.extend_from_slice(&(y as u32).to_be_bytes());
    out.extend_from_slice(&w.to_be_bytes());
    out.extend_from_slice(&h.to_be_bytes());
}

fn put_string(out: &mut Vec<u8>, s: &str, max: usize) {
    let s = truncate_utf8(s, max);
    out.extend_from_slice(&(s.len() as u32).to_be_bytes());
    out.extend_from_slice(s.as_bytes());
}

impl ControlMsg {
    /// Append the wire encoding of this message to `out`.
    pub fn serialize(&self, out: &mut Vec<u8>) {
        match self {
            ControlMsg::Key {
                action,
                keycode,
                repeat,
                meta,
            } => {
                out.push(0);
                out.push(*action);
                out.extend_from_slice(&keycode.to_be_bytes());
                out.extend_from_slice(&repeat.to_be_bytes());
                out.extend_from_slice(&meta.to_be_bytes());
            }
            ControlMsg::Text(t) => {
                out.push(1);
                put_string(out, t, INJECT_TEXT_MAX);
            }
            ControlMsg::Touch {
                action,
                id,
                x,
                y,
                w,
                h,
                pressure,
            } => {
                out.push(2);
                out.push(*action);
                out.extend_from_slice(&id.to_be_bytes());
                put_position(out, *x, *y, *w, *h);
                out.extend_from_slice(&float_to_u16fp(*pressure).to_be_bytes());
                out.extend_from_slice(&0u32.to_be_bytes()); // action button
                out.extend_from_slice(&0u32.to_be_bytes()); // buttons
            }
            ControlMsg::Scroll {
                x,
                y,
                w,
                h,
                hscroll,
                vscroll,
            } => {
                out.push(3);
                put_position(out, *x, *y, *w, *h);
                // Values in [-16, 16] are normalised to [-1, 1].
                let hs = float_to_i16fp(hscroll / 16.0);
                let vs = float_to_i16fp(vscroll / 16.0);
                out.extend_from_slice(&hs.to_be_bytes());
                out.extend_from_slice(&vs.to_be_bytes());
                out.extend_from_slice(&0u32.to_be_bytes()); // buttons
            }
            ControlMsg::ExpandNotifications => out.push(5),
            ControlMsg::CollapsePanels => out.push(7),
            ControlMsg::GetClipboard { copy_key } => {
                out.push(8);
                out.push(*copy_key);
            }
            ControlMsg::SetClipboard { seq, paste, text } => {
                out.push(9);
                out.extend_from_slice(&seq.to_be_bytes());
                out.push(*paste as u8);
                put_string(out, text, CLIPBOARD_MAX);
            }
            ControlMsg::SetDisplayPower(on) => {
                out.push(10);
                out.push(*on as u8);
            }
            ControlMsg::RotateDevice => out.push(11),
            ControlMsg::ResetVideo => out.push(17),
        }
    }
}

/// Message sent by the device on the control socket.
#[derive(Debug, PartialEq)]
pub enum DeviceMsg {
    Clipboard(String),
    AckClipboard(u64),
    UhidOutput,
}

fn read_u16<R: Read>(r: &mut R) -> io::Result<u16> {
    let mut b = [0u8; 2];
    r.read_exact(&mut b)?;
    Ok(u16::from_be_bytes(b))
}

pub fn read_u32<R: Read>(r: &mut R) -> io::Result<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_be_bytes(b))
}

fn read_u64<R: Read>(r: &mut R) -> io::Result<u64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b)?;
    Ok(u64::from_be_bytes(b))
}

pub fn read_device_msg<R: Read>(r: &mut R) -> io::Result<DeviceMsg> {
    let mut t = [0u8; 1];
    r.read_exact(&mut t)?;
    match t[0] {
        0 => {
            let len = read_u32(r)? as usize;
            if len > (1 << 18) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "clipboard too large",
                ));
            }
            let mut buf = vec![0u8; len];
            r.read_exact(&mut buf)?;
            Ok(DeviceMsg::Clipboard(
                String::from_utf8_lossy(&buf).into_owned(),
            ))
        }
        1 => Ok(DeviceMsg::AckClipboard(read_u64(r)?)),
        2 => {
            let _id = read_u16(r)?;
            let size = read_u16(r)? as usize;
            let mut buf = vec![0u8; size];
            r.read_exact(&mut buf)?;
            Ok(DeviceMsg::UhidOutput)
        }
        other => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unknown device message type {other}"),
        )),
    }
}

/// 12-byte header in front of every video/audio packet.
#[derive(Debug, PartialEq)]
pub struct PacketHeader {
    pub config: bool,
    pub key_frame: bool,
    pub pts: u64,
    pub size: u32,
}

pub fn read_packet_header<R: Read>(r: &mut R) -> io::Result<PacketHeader> {
    let flags = read_u64(r)?;
    let size = read_u32(r)?;
    if size > MAX_PACKET {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "packet too large",
        ));
    }
    Ok(PacketHeader {
        config: flags & FLAG_CONFIG != 0,
        key_frame: flags & FLAG_KEY_FRAME != 0,
        pts: flags & !(FLAG_CONFIG | FLAG_KEY_FRAME),
        size,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ser(m: &ControlMsg) -> Vec<u8> {
        let mut v = Vec::new();
        m.serialize(&mut v);
        v
    }

    #[test]
    fn touch_layout_is_32_bytes() {
        let m = ControlMsg::Touch {
            action: ACTION_DOWN,
            id: 7,
            x: 100,
            y: 200,
            w: 1280,
            h: 576,
            pressure: 1.0,
        };
        let b = ser(&m);
        assert_eq!(b.len(), 32);
        assert_eq!(b[0], 2);
        assert_eq!(b[1], ACTION_DOWN);
        assert_eq!(&b[2..10], &7u64.to_be_bytes());
        assert_eq!(&b[10..14], &100u32.to_be_bytes());
        assert_eq!(&b[14..18], &200u32.to_be_bytes());
        assert_eq!(&b[18..20], &1280u16.to_be_bytes());
        assert_eq!(&b[20..22], &576u16.to_be_bytes());
        assert_eq!(&b[22..24], &0xffffu16.to_be_bytes()); // pressure 1.0
        assert_eq!(&b[24..32], &[0u8; 8]);
    }

    #[test]
    fn touch_up_has_zero_pressure() {
        let m = ControlMsg::Touch {
            action: ACTION_UP,
            id: 1,
            x: 0,
            y: 0,
            w: 10,
            h: 10,
            pressure: 0.0,
        };
        assert_eq!(&ser(&m)[22..24], &[0, 0]);
    }

    #[test]
    fn key_layout_is_14_bytes() {
        let b = ser(&ControlMsg::Key {
            action: KEY_DOWN,
            keycode: keycode::BACK,
            repeat: 2,
            meta: META_CTRL,
        });
        assert_eq!(b.len(), 14);
        assert_eq!(b[0], 0);
        assert_eq!(&b[2..6], &4u32.to_be_bytes());
        assert_eq!(&b[6..10], &2u32.to_be_bytes());
        assert_eq!(&b[10..14], &META_CTRL.to_be_bytes());
    }

    #[test]
    fn text_is_length_prefixed_and_truncated() {
        let b = ser(&ControlMsg::Text("hi".into()));
        assert_eq!(b, vec![1, 0, 0, 0, 2, b'h', b'i']);
        let long = "é".repeat(400); // 800 bytes
        let b = ser(&ControlMsg::Text(long));
        let len = u32::from_be_bytes([b[1], b[2], b[3], b[4]]) as usize;
        assert!(len <= 300 && len % 2 == 0);
        assert_eq!(b.len(), 5 + len);
    }

    #[test]
    fn scroll_layout_is_21_bytes_and_clamped() {
        let b = ser(&ControlMsg::Scroll {
            x: 1,
            y: 2,
            w: 3,
            h: 4,
            hscroll: 0.0,
            vscroll: 100.0,
        });
        assert_eq!(b.len(), 21);
        assert_eq!(b[0], 3);
        assert_eq!(&b[15..17], &0x7fffi16.to_be_bytes());
        let b = ser(&ControlMsg::Scroll {
            x: 0,
            y: 0,
            w: 1,
            h: 1,
            hscroll: 0.0,
            vscroll: -1.0,
        });
        // -1 / 16 = -0.0625 -> -2048
        assert_eq!(&b[15..17], &(-2048i16).to_be_bytes());
    }

    #[test]
    fn clipboard_and_simple_messages() {
        let b = ser(&ControlMsg::SetClipboard {
            seq: 0,
            paste: true,
            text: "xin chào".into(),
        });
        assert_eq!(b[0], 9);
        assert_eq!(b[9], 1);
        assert_eq!(&b[10..14], &("xin chào".len() as u32).to_be_bytes());
        assert_eq!(ser(&ControlMsg::GetClipboard { copy_key: 1 }), vec![8, 1]);
        assert_eq!(ser(&ControlMsg::SetDisplayPower(false)), vec![10, 0]);
        assert_eq!(ser(&ControlMsg::RotateDevice), vec![11]);
        assert_eq!(ser(&ControlMsg::ResetVideo), vec![17]);
        assert_eq!(ser(&ControlMsg::ExpandNotifications), vec![5]);
        assert_eq!(ser(&ControlMsg::CollapsePanels), vec![7]);
    }

    #[test]
    fn parses_packet_header_flags() {
        let mut raw = Vec::new();
        raw.extend_from_slice(&(FLAG_CONFIG | 123).to_be_bytes());
        raw.extend_from_slice(&42u32.to_be_bytes());
        let h = read_packet_header(&mut raw.as_slice()).unwrap();
        assert_eq!(
            h,
            PacketHeader {
                config: true,
                key_frame: false,
                pts: 123,
                size: 42
            }
        );
        let mut raw = Vec::new();
        raw.extend_from_slice(&(FLAG_KEY_FRAME | 9).to_be_bytes());
        raw.extend_from_slice(&1u32.to_be_bytes());
        let h = read_packet_header(&mut raw.as_slice()).unwrap();
        assert!(h.key_frame && !h.config && h.pts == 9);
    }

    #[test]
    fn parses_device_messages() {
        let mut raw = vec![0u8];
        raw.extend_from_slice(&5u32.to_be_bytes());
        raw.extend_from_slice(b"hello");
        assert_eq!(
            read_device_msg(&mut raw.as_slice()).unwrap(),
            DeviceMsg::Clipboard("hello".into())
        );
        let mut raw = vec![1u8];
        raw.extend_from_slice(&77u64.to_be_bytes());
        assert_eq!(
            read_device_msg(&mut raw.as_slice()).unwrap(),
            DeviceMsg::AckClipboard(77)
        );
        assert!(read_device_msg(&mut [9u8].as_slice()).is_err());
    }
}
