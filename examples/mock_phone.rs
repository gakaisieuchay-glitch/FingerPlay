//! Fake phone for manual tests: `mock_phone PORT LOGFILE [WIDTH HEIGHT] [--no-audio]`
//! Speaks the scrcpy 3.3.4 server protocol on 127.0.0.1:PORT and appends every
//! control message it receives to LOGFILE.
#[path = "../src/mock.rs"]
mod mock;

use std::io::Write;
use std::net::TcpListener;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let port: u16 = args
        .first()
        .and_then(|p| p.parse().ok())
        .expect("usage: mock_phone PORT LOGFILE [W H] [--no-audio]");
    let logfile = args.get(1).cloned().expect("missing LOGFILE");
    let nums: Vec<usize> = args.iter().skip(2).filter_map(|a| a.parse().ok()).collect();
    let (w, h) = (
        nums.first().copied().unwrap_or(640),
        nums.get(1).copied().unwrap_or(288),
    );
    let audio = !args.iter().any(|a| a == "--no-audio");
    let listener = TcpListener::bind(("127.0.0.1", port)).expect("port in use");
    let file = Arc::new(Mutex::new(
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(logfile)
            .unwrap(),
    ));
    let sink: mock::Sink = Arc::new(move |l| {
        let mut f = file.lock().unwrap();
        let _ = writeln!(f, "{l}");
        let _ = f.flush();
    });
    let stop = Arc::new(AtomicBool::new(false));
    let socks = mock::serve(listener, w, h, audio, sink, stop);
    // Stay alive while the client is connected.
    let mut probe = [0u8; 1];
    if let Some(s) = socks.first() {
        let _ = s.peek(&mut probe);
    }
    std::thread::sleep(std::time::Duration::from_millis(200));
    loop {
        if socks
            .first()
            .map_or(true, |s| s.peek(&mut probe).map_or(true, |n| n == 0))
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}
