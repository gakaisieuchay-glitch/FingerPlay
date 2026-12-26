//! End-to-end tests against the mock phone: real sockets, real H.264, the real
//! engine. Everything except the window and the Android device itself.

use crate::config::Keymap;
use crate::engine::{Engine, Mode, Out};
use crate::mock::{MockPhone, BG};
use crate::protocol::ControlMsg;
use crate::session::{connect, Connection, Event, Session};
use crate::video::SharedFrame;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const W: usize = 320;
const H: usize = 176;

fn start(audio: bool) -> (MockPhone, Session, Receiver<Event>) {
    let phone = MockPhone::start(W, H, audio);
    let conn: Connection =
        connect(phone.port, audio, 50, Duration::from_millis(50)).expect("handshake");
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let session = Session::start(
        conn,
        Arc::new(move |e| drop(tx.lock().unwrap().send(e))),
        false,
    )
    .expect("session");
    (phone, session, rx)
}

fn wait_event(rx: &Receiver<Event>, secs: u64, pred: impl Fn(&Event) -> bool) -> Option<Event> {
    let end = Instant::now() + Duration::from_secs(secs);
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        match rx.recv_timeout(left) {
            Ok(e) if pred(&e) => return Some(e),
            Ok(_) => {}
            Err(_) => return None,
        }
    }
    None
}

fn luma_of(px: u32) -> i32 {
    // quick luma estimate from 0x00RRGGBB
    let (r, g, b) = (
        ((px >> 16) & 0xff) as i32,
        ((px >> 8) & 0xff) as i32,
        (px & 0xff) as i32,
    );
    (299 * r + 587 * g + 114 * b) / 1000
}

fn grab(frame: &SharedFrame) -> (usize, usize, u64, Vec<u32>) {
    let f = frame.frame.lock().unwrap();
    (f.w, f.h, f.seq, f.px.clone())
}

#[test]
fn handshake_reports_device_name_and_size() {
    let (_phone, session, _rx) = start(true);
    assert_eq!(session.device_name, "Mock Phone");
    assert_eq!(session.size, (W as u32, H as u32));
}

#[test]
fn video_is_decoded_and_keeps_moving() {
    let (_phone, session, rx) = start(false);
    assert!(
        wait_event(&rx, 15, |e| matches!(e, Event::Frame)).is_some(),
        "no picture arrived"
    );
    let (w, h, seq1, px1) = grab(&session.frame);
    assert_eq!((w, h), (W, H));
    // top-left corner is the dark blue background, the square is much brighter
    let bg = luma_of(px1[0]);
    assert!((30..90).contains(&bg), "background luma {bg}");
    let (_, _, _, brightest) = (0, 0, 0, px1.iter().map(|p| luma_of(*p)).max().unwrap());
    assert!(brightest > 200, "square missing, brightest {brightest}");
    let blue = px1[0] & 0xff;
    assert!(
        blue > ((px1[0] >> 16) & 0xff),
        "background should be blue-ish: {:06x}",
        px1[0]
    );
    let _ = BG;

    // later frames differ (the square moves)
    session
        .frame
        .pending
        .store(false, std::sync::atomic::Ordering::Release);
    std::thread::sleep(Duration::from_millis(600));
    let (_, _, seq2, px2) = grab(&session.frame);
    assert!(seq2 > seq1 + 3, "decoder stalled: {seq1} -> {seq2}");
    assert_ne!(px1, px2, "picture did not change");
}

#[test]
fn control_messages_reach_the_phone_with_the_right_values() {
    let (phone, session, _rx) = start(false);
    session.send(ControlMsg::Touch {
        action: 0,
        id: 7,
        x: 100,
        y: 50,
        w: W as u16,
        h: H as u16,
        pressure: 1.0,
    });
    session.send(ControlMsg::Key {
        action: 0,
        keycode: 4,
        repeat: 0,
        meta: 0,
    });
    session.send(ControlMsg::Text("hello".into()));
    session.send(ControlMsg::SetClipboard {
        seq: 0,
        paste: true,
        text: "xin chào".into(),
    });
    session.send(ControlMsg::Scroll {
        x: 10,
        y: 20,
        w: W as u16,
        h: H as u16,
        hscroll: 0.0,
        vscroll: 3.0,
    });
    session.send(ControlMsg::SetDisplayPower(false));
    session.send(ControlMsg::RotateDevice);
    assert!(
        phone.wait_for(|l| l.len() >= 7, 5),
        "got {:?}",
        phone.lines()
    );
    let l = phone.lines();
    assert_eq!(
        l[0],
        "touch action=0 id=7 x=100 y=50 w=320 h=176 pressure=65535"
    );
    assert_eq!(l[1], "key action=0 code=4 repeat=0 meta=0");
    assert_eq!(l[2], "text hello");
    assert_eq!(l[3], "set_clipboard paste=1 xin chào");
    assert!(
        l[4].starts_with("scroll x=10 y=20") && l[4].ends_with("v=6144"),
        "{}",
        l[4]
    );
    assert_eq!(l[5], "display_power 0");
    assert_eq!(l[6], "rotate");
}

#[test]
fn phone_clipboard_comes_back_as_an_event() {
    let (_phone, session, rx) = start(false);
    session.send(ControlMsg::GetClipboard { copy_key: 1 });
    match wait_event(&rx, 5, |e| matches!(e, Event::Clipboard(_))) {
        Some(Event::Clipboard(t)) => assert_eq!(t, "mock clipboard"),
        _ => panic!("no clipboard event"),
    }
}

#[test]
fn audio_socket_is_accepted_and_drained_without_trouble() {
    let (_phone, session, rx) = start(true);
    assert!(wait_event(&rx, 15, |e| matches!(e, Event::Frame)).is_some());
    std::thread::sleep(Duration::from_millis(300));
    session.send(ControlMsg::RotateDevice);
}

#[test]
fn losing_the_phone_is_reported() {
    let (phone, _session, rx) = start(false);
    assert!(wait_event(&rx, 15, |e| matches!(e, Event::Frame)).is_some());
    drop(phone);
    match wait_event(&rx, 10, |e| matches!(e, Event::Disconnected(_))) {
        Some(Event::Disconnected(why)) => assert!(!why.is_empty()),
        _ => panic!("disconnect not reported"),
    }
}

#[test]
fn moba_preset_drives_the_phone_through_the_whole_stack() {
    let (phone, session, rx) = start(false);
    assert!(wait_event(&rx, 15, |e| matches!(e, Event::Frame)).is_some());

    let mut e = Engine::new(
        Keymap::parse(crate::presets::text("moba").unwrap())
            .unwrap()
            .0,
    );
    e.set_screen(W as u16, H as u16);
    e.set_mode(Mode::Game);
    let t0 = Instant::now();
    let flush = |e: &mut Engine| {
        for o in e.take_out() {
            if let Out::Control(m) = o {
                session.send(m);
            }
        }
    };
    flush(&mut e);

    // W moves the stick up from its centre
    e.on_key("W", true, false, None, t0);
    flush(&mut e);
    assert!(
        phone.wait_for(
            |l| l.iter().filter(|x| x.starts_with("touch")).count() >= 2,
            5
        ),
        "{:?}",
        phone.lines()
    );
    let l = phone.lines();
    let down = l.iter().find(|x| x.starts_with("touch action=0")).unwrap();
    let mv = l.iter().find(|x| x.starts_with("touch action=2")).unwrap();
    let coord = |s: &str, k: &str| -> i32 {
        s.split_whitespace()
            .find_map(|w| w.strip_prefix(k))
            .unwrap()
            .parse()
            .unwrap()
    };
    assert_eq!(coord(down, "x="), (0.13f64 * W as f64).round() as i32);
    assert!(
        coord(mv, "y=") < coord(down, "y="),
        "stick must move up: {down} / {mv}"
    );

    // Q (skill with cursor aiming): finger goes down on the skill button
    e.on_cursor(0.8, 0.5, t0);
    e.on_key("Q", true, false, None, t0);
    flush(&mut e);
    e.on_key("Q", false, false, None, t0);
    e.on_key("W", false, false, None, t0);
    flush(&mut e);
    assert!(
        phone.wait_for(
            |l| l.iter().filter(|x| x.starts_with("touch action=1")).count() >= 2,
            5
        ),
        "{:?}",
        phone.lines()
    );
    let ids: std::collections::HashSet<String> = phone
        .lines()
        .iter()
        .filter(|x| x.starts_with("touch"))
        .map(|x| coord(x, "id=").to_string())
        .collect();
    assert!(
        ids.len() >= 2,
        "stick and skill are different fingers: {ids:?}"
    );

    // leaving game mode ends with every finger up
    e.set_mode(Mode::Touch);
    flush(&mut e);
    let l = phone.lines();
    let downs = l.iter().filter(|x| x.starts_with("touch action=0")).count();
    let ups = l.iter().filter(|x| x.starts_with("touch action=1")).count();
    assert_eq!(downs, ups, "a finger was left pressed: {l:?}");
}
