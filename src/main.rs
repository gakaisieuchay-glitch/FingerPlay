mod adb;
mod app;
mod audio;
mod config;
#[cfg(test)]
mod e2e;
mod engine;
mod keys;
#[cfg(test)]
mod mock;
mod presets;
mod protocol;
mod session;
mod ui;
mod video;

use adb::{Adb, ServerHandle, ServerOpts};
use anyhow::{anyhow, bail, Context, Result};
use config::Keymap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const HELP: &str = "\
FingerPlay - mirror an Android phone and play on it with keyboard and mouse.

USAGE
  fingerplay [OPTIONS]

KEY MAPS
  --preset NAME       moba (Lien Quan, Mobile Legends), minecraft, fps (Free Fire, PUBG, CoD), touch
  --keymap FILE       use your own key map file
  --init NAME         write preset NAME to keymap-NAME.toml so you can edit it, then exit
  --list-presets      show the built-in presets
  --list-keys         show every key name a key map can use
  Without these options, keymap.toml next to the program is used if it exists.

PHONE
  --serial ID         choose the phone when several are connected
  --connect IP:PORT   adb connect to a phone over Wi-Fi first
  --devices           list connected phones and exit
  --adb PATH          path to adb (default: next to this program, then PATH)
  --server FILE       use another scrcpy-server file (must be version 3.3.4)

PICTURE AND SOUND
  --max-size N        longest side of the picture in pixels (default 1280)
  --fps N             frame rate limit (default 60)
  --bitrate MBPS      video bit rate in Mbit/s (default 8)
  --no-audio          do not play the phone's sound
  --no-awake          let the phone's screen turn off by itself
  --show-touches      show touch dots on the phone
  --power-off-on-close  turn the phone's screen off when this program closes

WINDOW
  --fullscreen        start fullscreen (Alt+Enter toggles it any time)
  --on-top            keep the window above others
  --window-height N   starting height in pixels (default 720)

  -h, --help          this text
  -V, --version       version

KEYS INSIDE THE WINDOW (all changeable in the key map file)
  F1 game/touch mode    F2 chat mode      F3 edit buttons   F4 show/hide markers
  F5 reload key map     F6 back   F7 home   F8 recent apps   F9 notifications
  F10/F11 volume        F12 phone screen on/off
";

struct Cli {
    preset: Option<String>,
    keymap: Option<PathBuf>,
    init: Option<String>,
    list_presets: bool,
    list_keys: bool,
    devices: bool,
    serial: Option<String>,
    connect: Option<String>,
    adb: Option<PathBuf>,
    server: Option<PathBuf>,
    opts: ServerOpts,
    fullscreen: bool,
    on_top: bool,
    window_height: f64,
}

fn parse_cli(args: Vec<String>) -> Result<Option<Cli>> {
    let mut c = Cli {
        preset: None,
        keymap: None,
        init: None,
        list_presets: false,
        list_keys: false,
        devices: false,
        serial: None,
        connect: None,
        adb: None,
        server: None,
        opts: ServerOpts::default(),
        fullscreen: false,
        on_top: false,
        window_height: 720.0,
    };
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        let (flag, inline) = match a.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f.to_string(), Some(v.to_string())),
            _ => (a.clone(), None),
        };
        let mut value = |name: &str| -> Result<String> {
            inline
                .clone()
                .or_else(|| it.next())
                .ok_or_else(|| anyhow!("{name} needs a value"))
        };
        let num = |name: &str, s: String| -> Result<u32> {
            s.parse::<u32>()
                .map_err(|_| anyhow!("{name}: `{s}` is not a whole number"))
        };
        match flag.as_str() {
            "-h" | "--help" => {
                print!("{HELP}");
                return Ok(None);
            }
            "-V" | "--version" => {
                println!(
                    "fingerplay {} (scrcpy server {})",
                    env!("CARGO_PKG_VERSION"),
                    adb::SERVER_VERSION
                );
                return Ok(None);
            }
            "--preset" | "--game" => c.preset = Some(value("--preset")?),
            "--keymap" => c.keymap = Some(PathBuf::from(value("--keymap")?)),
            "--init" => c.init = Some(value("--init")?),
            "--list-presets" => c.list_presets = true,
            "--list-keys" => c.list_keys = true,
            "--devices" => c.devices = true,
            "--serial" | "-s" => c.serial = Some(value("--serial")?),
            "--connect" => c.connect = Some(value("--connect")?),
            "--adb" => c.adb = Some(PathBuf::from(value("--adb")?)),
            "--server" => c.server = Some(PathBuf::from(value("--server")?)),
            "--max-size" | "-m" => {
                c.opts.max_size = num("--max-size", value("--max-size")?)?.clamp(240, 4096)
            }
            "--fps" => c.opts.max_fps = num("--fps", value("--fps")?)?.clamp(5, 144),
            "--bitrate" => {
                c.opts.bit_rate = num("--bitrate", value("--bitrate")?)?.clamp(1, 100) * 1_000_000
            }
            "--no-audio" => c.opts.audio = false,
            "--no-awake" => c.opts.stay_awake = false,
            "--show-touches" => c.opts.show_touches = true,
            "--power-off-on-close" => c.opts.power_off_on_close = true,
            "--fullscreen" | "-f" => c.fullscreen = true,
            "--on-top" => c.on_top = true,
            "--window-height" => {
                c.window_height =
                    f64::from(num("--window-height", value("--window-height")?)?.clamp(240, 4000))
            }
            other => bail!("unknown option `{other}`. Try --help"),
        }
    }
    Ok(Some(c))
}

/// Folder for key map files: next to the program, so the whole thing stays portable.
fn home_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn print_warnings(src: &str, w: &[String]) {
    for x in w {
        eprintln!("key map {src}: {x}");
    }
}

/// Decide which key map to use and where edits are saved.
fn load_keymap(cli: &Cli, dir: &Path) -> Result<(Keymap, PathBuf)> {
    if let Some(p) = &cli.keymap {
        let text =
            std::fs::read_to_string(p).with_context(|| format!("cannot read {}", p.display()))?;
        let (km, w) = Keymap::parse(&text).with_context(|| p.display().to_string())?;
        print_warnings(&p.display().to_string(), &w);
        return Ok((km, p.clone()));
    }
    if let Some(name) = &cli.preset {
        let canon = presets::canonical(name)?;
        let file = dir.join(format!("keymap-{canon}.toml"));
        if file.is_file() {
            let text = std::fs::read_to_string(&file)?;
            let (km, w) = Keymap::parse(&text).with_context(|| file.display().to_string())?;
            print_warnings(&file.display().to_string(), &w);
            return Ok((km, file));
        }
        return Ok((presets::load(canon)?, file));
    }
    let file = dir.join("keymap.toml");
    if file.is_file() {
        let text = std::fs::read_to_string(&file)?;
        let (km, w) = Keymap::parse(&text).with_context(|| file.display().to_string())?;
        print_warnings(&file.display().to_string(), &w);
        return Ok((km, file));
    }
    Ok((presets::load("touch")?, file))
}

fn wait_for_server(server: &mut ServerHandle, audio: bool) -> Result<session::Connection> {
    let started = Instant::now();
    loop {
        match session::connect(server.port, audio, 3, Duration::from_millis(100)) {
            Ok(c) => return Ok(c),
            Err(e) => {
                if server.has_exited() {
                    // Give the log reader a moment to collect the last lines.
                    std::thread::sleep(Duration::from_millis(200));
                    bail!("the server on the phone stopped.\n{}", server.log_tail());
                }
                if started.elapsed() > Duration::from_secs(25) {
                    bail!(
                        "could not connect to the phone ({e:#}).\n{}",
                        server.log_tail()
                    );
                }
            }
        }
    }
}

fn real_main() -> Result<()> {
    let Some(cli) = parse_cli(std::env::args().skip(1).collect())? else {
        return Ok(());
    };
    let dir = home_dir();

    if cli.list_presets {
        for (name, about, _) in presets::PRESETS {
            println!("{name:<10} {about}");
        }
        return Ok(());
    }
    if cli.list_keys {
        println!("{}", keys::KEY_HELP);
        return Ok(());
    }
    if let Some(name) = &cli.init {
        let canon = presets::canonical(name)?;
        let file = dir.join(format!("keymap-{canon}.toml"));
        if file.exists() {
            bail!(
                "{} already exists; delete it first if you want a fresh copy",
                file.display()
            );
        }
        std::fs::write(&file, presets::text(canon)?)
            .with_context(|| format!("cannot write {}", file.display()))?;
        println!(
            "Wrote {}. Edit it in any text editor, or press F3 in the window and drag the buttons.",
            file.display()
        );
        println!("Run: fingerplay --preset {canon}");
        return Ok(());
    }

    let (km, save_path) = load_keymap(&cli, &dir)?;

    let adb = Adb::locate(cli.adb.as_deref())?;
    if let Some(addr) = &cli.connect {
        println!("{}", adb.connect_tcp(addr)?);
    }
    if cli.devices {
        let list = adb.devices()?;
        if list.is_empty() {
            println!("No phones found. Enable USB debugging and plug the phone in.");
        }
        for d in list {
            println!(
                "{:<24} {:<14} {}",
                d.serial,
                d.state,
                d.model.unwrap_or_default()
            );
        }
        return Ok(());
    }
    let device = adb.pick_device(cli.serial.as_deref())?;
    println!(
        "Phone: {} {}",
        device.serial,
        device.model.as_deref().unwrap_or("")
    );

    let (event_loop, proxy) = app::make_event_loop()?;

    println!("Starting the server on the phone...");
    let mut server = ServerHandle::start(&adb, &device.serial, cli.server.as_deref(), &cli.opts)?;
    let conn = wait_for_server(&mut server, cli.opts.audio)?;
    println!(
        "Connected to {} ({}x{}). Close the window to stop.",
        conn.device_name, conn.size.0, conn.size.1
    );

    let notify: session::Notify = Arc::new(move |e| {
        let _ = proxy.send_event(app::UserEvent::Session(e));
    });
    let session = session::Session::start(conn, notify, cli.opts.audio)?;

    let result = app::run(
        event_loop,
        session,
        app::AppConfig {
            keymap: km,
            save_path,
            fullscreen: cli.fullscreen,
            always_on_top: cli.on_top,
            window_height: cli.window_height,
        },
    );
    drop(server);
    result
}

fn main() {
    if let Err(e) = real_main() {
        eprintln!("error: {e:#}");
        if cfg!(windows) {
            eprintln!("\nPress Enter to close this window.");
            let mut s = String::new();
            let _ = std::io::stdin().read_line(&mut s);
        }
        std::process::exit(1);
    }
}
