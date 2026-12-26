//! Talking to `adb`: find it, pick a phone, push and start the scrcpy server,
//! open the forward tunnel.

use anyhow::{anyhow, bail, Context, Result};
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

/// The server matching this client. The scrcpy protocol is not stable across
/// versions, so the client and the server must be the same release.
pub const SERVER_VERSION: &str = "3.3.4";
pub const SERVER_JAR: &[u8] = include_bytes!("../assets/scrcpy-server-v3.3.4");
const DEVICE_JAR_PATH: &str = "/data/local/tmp/scrcpy-server.jar";

#[derive(Clone, Debug)]
pub struct Adb {
    exe: PathBuf,
}

#[derive(Debug, PartialEq)]
pub struct Device {
    pub serial: String,
    pub state: String,
    pub model: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ServerOpts {
    pub max_size: u32,
    pub max_fps: u32,
    pub bit_rate: u32,
    pub audio: bool,
    pub stay_awake: bool,
    pub show_touches: bool,
    pub power_off_on_close: bool,
}

impl Default for ServerOpts {
    fn default() -> Self {
        Self {
            max_size: 1280,
            max_fps: 60,
            bit_rate: 8_000_000,
            audio: true,
            stay_awake: true,
            show_touches: false,
            power_off_on_close: false,
        }
    }
}

fn exe_name() -> &'static str {
    if cfg!(windows) {
        "adb.exe"
    } else {
        "adb"
    }
}

fn plain_command(exe: &Path) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console flashing
    }
    c
}

impl Adb {
    /// Look for adb: explicit path, `FINGERPLAY_ADB`, next to this program,
    /// the current directory, `PATH`, then the Android SDK.
    pub fn locate(explicit: Option<&Path>) -> Result<Adb> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(p) = explicit {
            candidates.push(p.to_path_buf());
        }
        if let Some(p) = std::env::var_os("FINGERPLAY_ADB") {
            candidates.push(PathBuf::from(p));
        }
        if let Ok(me) = std::env::current_exe() {
            if let Some(dir) = me.parent() {
                candidates.push(dir.join(exe_name()));
            }
        }
        candidates.push(PathBuf::from(".").join(exe_name()));
        if let Some(path) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path) {
                candidates.push(dir.join(exe_name()));
            }
        }
        for var in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
            if let Some(root) = std::env::var_os(var) {
                candidates.push(PathBuf::from(root).join("platform-tools").join(exe_name()));
            }
        }
        for c in &candidates {
            if c.is_file() {
                return Ok(Adb { exe: c.clone() });
            }
        }
        Err(anyhow!(
            "adb was not found. Put {0} next to fingerplay (the scrcpy folder has it), install Android platform-tools, or pass --adb PATH",
            exe_name()
        ))
    }

    fn run(&self, serial: Option<&str>, args: &[&str]) -> Result<String> {
        let mut c = plain_command(&self.exe);
        if let Some(s) = serial {
            c.args(["-s", s]);
        }
        let out = c
            .args(args)
            .output()
            .with_context(|| format!("could not run {}", self.exe.display()))?;
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        if !out.status.success() {
            bail!("adb {} failed: {}", args.join(" "), text.trim());
        }
        Ok(text)
    }

    pub fn connect_tcp(&self, addr: &str) -> Result<String> {
        self.run(None, &["connect", addr])
            .map(|s| s.trim().to_string())
    }

    pub fn devices(&self) -> Result<Vec<Device>> {
        let text = self.run(None, &["devices", "-l"])?;
        Ok(parse_devices(&text))
    }

    /// Choose the phone to use: the requested serial, or the only connected one.
    pub fn pick_device(&self, wanted: Option<&str>) -> Result<Device> {
        let list = self.devices()?;
        choose_device(list, wanted)
    }
}

pub fn parse_devices(text: &str) -> Vec<Device> {
    text.lines()
        .skip_while(|l| !l.starts_with("List of devices"))
        .skip(1)
        .filter(|l| !l.trim().is_empty() && !l.starts_with('*'))
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let serial = it.next()?.to_string();
            let state = it.next()?.to_string();
            let model = it.find_map(|w| w.strip_prefix("model:").map(|m| m.replace('_', " ")));
            Some(Device {
                serial,
                state,
                model,
            })
        })
        .collect()
}

pub fn choose_device(list: Vec<Device>, wanted: Option<&str>) -> Result<Device> {
    if let Some(w) = wanted {
        return match list.into_iter().find(|d| d.serial == w) {
            Some(d) if d.state == "device" => Ok(d),
            Some(d) => bail!(
                "device {w} is `{}` (unlock the phone and accept the USB debugging prompt)",
                d.state
            ),
            None => bail!("device {w} is not connected"),
        };
    }
    let mut ready: Vec<Device> = Vec::new();
    let mut others: Vec<Device> = Vec::new();
    for d in list {
        if d.state == "device" {
            ready.push(d);
        } else {
            others.push(d);
        }
    }
    match ready.len() {
        1 => Ok(ready.remove(0)),
        0 => match others.first() {
            Some(d) => bail!(
                "device {} is `{}`. Unlock the phone and accept the USB debugging prompt, then try again",
                d.serial,
                d.state
            ),
            None => bail!("no phone found. Enable USB debugging, plug the phone in, and run `adb devices`"),
        },
        _ => {
            let names: Vec<String> = ready.iter().map(|d| d.serial.clone()).collect();
            bail!("several phones are connected ({}). Choose one with --serial", names.join(", "))
        }
    }
}

/// A running scrcpy server plus its forward tunnel. Dropping it stops both.
pub struct ServerHandle {
    adb: Adb,
    serial: String,
    child: Child,
    pub port: u16,
    log: Arc<Mutex<Vec<String>>>,
}

fn free_port() -> Result<u16> {
    let l = TcpListener::bind(("127.0.0.1", 0)).context("no free local port")?;
    Ok(l.local_addr()?.port())
}

fn random_scid() -> u32 {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1);
    let mixed = t ^ (u64::from(std::process::id()) << 20) ^ (t >> 17);
    // The server parses scid as a signed 31-bit hex number.
    ((mixed.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 33) as u32) & 0x7fff_ffff
}

/// Arguments after `adb -s SERIAL`, for starting the server (kept separate for tests).
pub fn server_command(scid: u32, o: &ServerOpts) -> Vec<String> {
    let mut a: Vec<String> = vec![
        "shell".into(),
        format!("CLASSPATH={DEVICE_JAR_PATH}"),
        "app_process".into(),
        "/".into(),
        "com.genymobile.scrcpy.Server".into(),
        SERVER_VERSION.into(),
        format!("scid={scid:08x}"),
        "log_level=info".into(),
        "video_codec=h264".into(),
        format!("max_size={}", o.max_size),
        format!("max_fps={}", o.max_fps),
        format!("video_bit_rate={}", o.bit_rate),
        "tunnel_forward=true".into(),
        "control=true".into(),
        "clipboard_autosync=false".into(),
        "cleanup=true".into(),
    ];
    if o.audio {
        a.push("audio=true".into());
        a.push("audio_codec=raw".into());
    } else {
        a.push("audio=false".into());
    }
    if o.stay_awake {
        a.push("stay_awake=true".into());
    }
    if o.show_touches {
        a.push("show_touches=true".into());
    }
    if o.power_off_on_close {
        a.push("power_off_on_close=true".into());
    }
    a
}

impl ServerHandle {
    pub fn start(
        adb: &Adb,
        serial: &str,
        jar: Option<&Path>,
        opts: &ServerOpts,
    ) -> Result<ServerHandle> {
        // Push the server.
        let tmp;
        let jar_path: PathBuf = match jar {
            Some(p) => p.to_path_buf(),
            None => {
                tmp = std::env::temp_dir()
                    .join(format!("fingerplay-server-{}.jar", std::process::id()));
                std::fs::write(&tmp, SERVER_JAR)
                    .context("could not write the server to a temporary file")?;
                tmp.clone()
            }
        };
        let jar_str = jar_path
            .to_str()
            .ok_or_else(|| anyhow!("server path is not valid UTF-8"))?;
        let pushed = adb.run(Some(serial), &["push", jar_str, DEVICE_JAR_PATH]);
        if jar.is_none() {
            let _ = std::fs::remove_file(&jar_path);
        }
        pushed.context("could not copy the server to the phone")?;

        // Tunnel.
        let scid = random_scid();
        let port = free_port()?;
        adb.run(
            Some(serial),
            &[
                "forward",
                &format!("tcp:{port}"),
                &format!("localabstract:scrcpy_{scid:08x}"),
            ],
        )
        .context("could not open the adb tunnel")?;

        // Server.
        let mut c = plain_command(&adb.exe);
        c.args(["-s", serial]);
        c.args(server_command(scid, opts));
        c.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = match c.spawn() {
            Ok(ch) => ch,
            Err(e) => {
                let _ = adb.run(
                    Some(serial),
                    &["forward", "--remove", &format!("tcp:{port}")],
                );
                return Err(e).context("could not start the server on the phone");
            }
        };
        let log = Arc::new(Mutex::new(Vec::<String>::new()));
        if let Some(out) = child.stdout.take() {
            spawn_log_reader(out, log.clone());
        }
        if let Some(err) = child.stderr.take() {
            spawn_log_reader(err, log.clone());
        }
        Ok(ServerHandle {
            adb: adb.clone(),
            serial: serial.to_string(),
            child,
            port,
            log,
        })
    }

    /// Output of the server so far, to explain a failed connection.
    pub fn log_tail(&self) -> String {
        let l = self.log.lock().unwrap();
        let start = l.len().saturating_sub(12);
        l[start..].join("\n")
    }

    pub fn has_exited(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(Some(_)))
    }
}

fn spawn_log_reader<R: std::io::Read + Send + 'static>(r: R, log: Arc<Mutex<Vec<String>>>) {
    std::thread::spawn(move || {
        for line in BufReader::new(r).lines().map_while(Result::ok) {
            if let Ok(mut l) = log.lock() {
                l.push(line);
            }
        }
    });
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = self.adb.run(
            Some(&self.serial),
            &["forward", "--remove", &format!("tcp:{}", self.port)],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "List of devices attached\n\
        emulator-5554          device product:sdk model:Pixel_6 device:emu transport_id:1\n\
        R58M123ABC             unauthorized transport_id:2\n\
        * daemon started successfully\n";

    #[test]
    fn parses_adb_devices_output() {
        let d = parse_devices(LIST);
        assert_eq!(d.len(), 2, "the `* daemon started` line is not a device");
        assert_eq!(
            d[0],
            Device {
                serial: "emulator-5554".into(),
                state: "device".into(),
                model: Some("Pixel 6".into())
            }
        );
        assert_eq!(d[1].state, "unauthorized");
    }

    #[test]
    fn device_choice_rules() {
        let mk = |s: &str, st: &str| Device {
            serial: s.into(),
            state: st.into(),
            model: None,
        };
        assert_eq!(
            choose_device(vec![mk("a", "device")], None).unwrap().serial,
            "a"
        );
        assert!(choose_device(vec![], None)
            .unwrap_err()
            .to_string()
            .contains("no phone found"));
        assert!(choose_device(vec![mk("a", "unauthorized")], None)
            .unwrap_err()
            .to_string()
            .contains("USB debugging"));
        assert!(
            choose_device(vec![mk("a", "device"), mk("b", "device")], None)
                .unwrap_err()
                .to_string()
                .contains("--serial")
        );
        assert_eq!(
            choose_device(vec![mk("a", "device"), mk("b", "device")], Some("b"))
                .unwrap()
                .serial,
            "b"
        );
        assert!(choose_device(vec![mk("a", "device")], Some("zzz")).is_err());
        // an unauthorized phone is ignored when another one is ready
        assert_eq!(
            choose_device(vec![mk("a", "unauthorized"), mk("b", "device")], None)
                .unwrap()
                .serial,
            "b"
        );
    }

    #[test]
    fn server_command_matches_scrcpy_3_3_4() {
        let c = server_command(0x1234abcd, &ServerOpts::default());
        assert_eq!(
            &c[..6],
            [
                "shell",
                "CLASSPATH=/data/local/tmp/scrcpy-server.jar",
                "app_process",
                "/",
                "com.genymobile.scrcpy.Server",
                "3.3.4"
            ]
        );
        assert!(c.contains(&"scid=1234abcd".to_string()));
        assert!(c.contains(&"tunnel_forward=true".to_string()));
        assert!(c.contains(&"audio_codec=raw".to_string()));
        let c = server_command(
            1,
            &ServerOpts {
                audio: false,
                ..ServerOpts::default()
            },
        );
        assert!(c.contains(&"audio=false".to_string()));
        assert!(!c.iter().any(|a| a.starts_with("audio_codec")));
    }

    #[test]
    fn scid_fits_in_31_bits_and_varies() {
        let a = random_scid();
        assert!(a <= 0x7fff_ffff);
        std::thread::sleep(std::time::Duration::from_millis(2));
        assert_ne!(a, random_scid());
    }

    #[test]
    fn bundled_server_is_a_jar() {
        assert_eq!(&SERVER_JAR[..2], b"PK");
        assert!(SERVER_JAR.len() > 50_000);
    }
}
