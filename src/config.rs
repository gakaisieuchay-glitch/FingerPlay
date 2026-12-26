//! Key map file format (TOML) and helpers used by the editor.
//!
//! All positions are fractions of the screen: `[0.0, 0.0]` is the top-left
//! corner and `[1.0, 1.0]` the bottom-right, so a map keeps working when the
//! phone, the resolution or the window size changes. Radii are fractions of the
//! shorter screen side.

use crate::keys::canon;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

pub type P = [f64; 2];

fn yes() -> bool {
    true
}
fn is_false(b: &bool) -> bool {
    !*b
}
fn is_true(b: &bool) -> bool {
    *b
}
fn is_zero(v: &f64) -> bool {
    *v == 0.0
}
fn d_radius_look() -> f64 {
    0.25
}
fn d_radius_aim() -> f64 {
    0.12
}
fn d_radius_stick() -> f64 {
    0.12
}
fn one() -> f64 {
    1.0
}
fn d_idle() -> u64 {
    120
}
fn d_swipe_ms() -> u64 {
    200
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct GameCfg {
    /// Hide the cursor and use raw mouse movement (first-person games).
    /// When false the cursor stays visible and works like a finger on free spots.
    pub capture_mouse: bool,
    /// Keep the cursor inside the window while in game mode.
    pub confine_cursor: bool,
    /// Left click acts like a finger on spots that have no binding (menus, shop...).
    pub free_cursor_touch: bool,
    /// Global multiplier for `look` and `aim` mouse movement.
    pub sensitivity: f64,
}

impl Default for GameCfg {
    fn default() -> Self {
        Self {
            capture_mouse: false,
            confine_cursor: true,
            free_cursor_touch: true,
            sensitivity: 1.0,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct TouchCfg {
    /// "none", "back", "home", "recents".
    pub right_click: String,
    pub middle_click: String,
    /// "back", "escape" (Android ESCAPE key) or "none".
    pub esc: String,
    /// "scroll" (real scroll events) or "swipe" (emulated finger swipe).
    pub wheel: String,
    /// Length of an emulated swipe per wheel notch, as a fraction of the screen height.
    pub swipe_len: f64,
}

impl Default for TouchCfg {
    fn default() -> Self {
        Self {
            right_click: "none".into(),
            middle_click: "none".into(),
            esc: "back".into(),
            wheel: "scroll".into(),
            swipe_len: 0.12,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Hotkeys {
    pub toggle_game: String,
    pub chat: String,
    pub edit: String,
    pub overlay: String,
    pub reload: String,
    pub back: String,
    pub home: String,
    pub recents: String,
    pub notifications: String,
    pub volume_down: String,
    pub volume_up: String,
    pub display_off: String,
    pub rotate: String,
    /// Close the program. "none" by default: the window's close button works too.
    pub quit: String,
}

impl Default for Hotkeys {
    fn default() -> Self {
        let s = |x: &str| x.to_string();
        Self {
            toggle_game: s("F1"),
            chat: s("F2"),
            edit: s("F3"),
            overlay: s("F4"),
            reload: s("F5"),
            back: s("F6"),
            home: s("F7"),
            recents: s("F8"),
            notifications: s("F9"),
            volume_down: s("F10"),
            volume_up: s("F11"),
            display_off: s("F12"),
            rotate: s("none"),
            quit: s("none"),
        }
    }
}

impl Hotkeys {
    /// (action id, key) pairs; "none" means disabled.
    pub fn pairs(&self) -> Vec<(&'static str, &str)> {
        vec![
            ("toggle_game", &self.toggle_game),
            ("chat", &self.chat),
            ("edit", &self.edit),
            ("overlay", &self.overlay),
            ("reload", &self.reload),
            ("back", &self.back),
            ("home", &self.home),
            ("recents", &self.recents),
            ("notifications", &self.notifications),
            ("volume_down", &self.volume_down),
            ("volume_up", &self.volume_up),
            ("display_off", &self.display_off),
            ("rotate", &self.rotate),
            ("quit", &self.quit),
        ]
    }

    fn fields_mut(&mut self) -> Vec<&mut String> {
        vec![
            &mut self.toggle_game,
            &mut self.chat,
            &mut self.edit,
            &mut self.overlay,
            &mut self.reload,
            &mut self.back,
            &mut self.home,
            &mut self.recents,
            &mut self.notifications,
            &mut self.volume_down,
            &mut self.volume_up,
            &mut self.display_off,
            &mut self.rotate,
            &mut self.quit,
        ]
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum AimMode {
    /// The finger follows the cursor: direction/distance from `origin` to the cursor.
    #[default]
    Cursor,
    /// The finger moves by relative mouse movement while the key is held.
    Delta,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Bind {
    /// Key (or mouse button) -> finger on a fixed spot.
    Button {
        key: String,
        /// Omit to touch wherever the cursor currently is.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pos: Option<P>,
        /// true: finger stays down while the key is held. false: quick tap.
        #[serde(default = "yes", skip_serializing_if = "is_true")]
        hold: bool,
        /// Press once to hold, press again to release.
        #[serde(default, skip_serializing_if = "is_false")]
        toggle: bool,
        /// Repeated taps per second while the key is held (0 = off).
        #[serde(default, skip_serializing_if = "is_zero")]
        turbo_hz: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    /// Four keys -> a virtual analog stick.
    Joystick {
        up: String,
        down: String,
        left: String,
        right: String,
        pos: P,
        #[serde(default = "d_radius_stick")]
        radius: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    /// Mouse movement -> dragging a finger (camera look).
    Look {
        pos: P,
        #[serde(default = "d_radius_look")]
        radius: f64,
        #[serde(default = "one")]
        sensitivity: f64,
        /// Lift the finger after this many ms without mouse movement.
        #[serde(default = "d_idle")]
        idle_ms: u64,
        /// While this key is held the finger stays down (e.g. attack/mine while looking).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hold_key: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    /// Hold a key to press a skill button, aim with the mouse, release to cast.
    Aim {
        key: String,
        pos: P,
        #[serde(default = "d_radius_aim")]
        radius: f64,
        #[serde(default)]
        mode: AimMode,
        /// Cursor mode: where your hero is on screen. Defaults to the screen centre.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origin: Option<P>,
        /// Cursor mode: how far the finger moves per pixel of cursor distance.
        #[serde(default = "one")]
        gain: f64,
        /// Delta mode: mouse sensitivity.
        #[serde(default = "one")]
        sensitivity: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    /// Key -> a finger swipe from one spot to another.
    Swipe {
        key: String,
        from: P,
        to: P,
        #[serde(default = "d_swipe_ms")]
        ms: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    /// Key -> tap the chat button (optional) and switch to typing mode.
    Chat {
        key: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pos: Option<P>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    /// Key -> an Android key (BACK, HOME, VOLUME_UP, MENU ... or a number).
    AndroidKey {
        key: String,
        android: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Keymap {
    pub name: String,
    pub game: GameCfg,
    pub touch: TouchCfg,
    pub hotkeys: Hotkeys,
    #[serde(rename = "bind")]
    pub binds: Vec<Bind>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandleKind {
    Pos,
    Origin,
    From,
    To,
}

/// A draggable point of a binding (used by the on-screen editor).
#[derive(Clone, Debug)]
pub struct Handle {
    pub bind: usize,
    pub kind: HandleKind,
    pub pos: P,
    pub label: String,
}

fn r4(x: f64) -> f64 {
    (x * 10000.0).round() / 10000.0
}

fn round_p(p: &mut P) {
    p[0] = r4(p[0]);
    p[1] = r4(p[1]);
}

fn canon_in_place(s: &mut String) {
    *s = canon(s);
}

impl Keymap {
    /// Parse and normalise a key map. Returns warnings for suspicious values.
    pub fn parse(text: &str) -> Result<(Keymap, Vec<String>)> {
        let mut km: Keymap = toml::from_str(text).context("invalid key map file")?;
        let warnings = km.normalize();
        Ok((km, warnings))
    }

    pub fn to_toml(&self) -> Result<String> {
        let mut km = self.clone();
        km.round();
        toml::to_string_pretty(&km).context("could not serialise the key map")
    }

    /// Canonicalise key names and collect warnings.
    pub fn normalize(&mut self) -> Vec<String> {
        let mut w = Vec::new();

        for f in self.hotkeys.fields_mut() {
            canon_in_place(f);
        }
        let mut seen: Vec<(String, &'static str)> = Vec::new();
        for (id, key) in self.hotkeys.pairs() {
            if key == "none" {
                continue;
            }
            if let Some((_, other)) = seen.iter().find(|(k, _)| k == key) {
                w.push(format!(
                    "hotkey {key} is used for both `{other}` and `{id}`"
                ));
            }
            seen.push((key.to_string(), id));
        }
        for t in [
            &mut self.touch.right_click,
            &mut self.touch.middle_click,
            &mut self.touch.esc,
            &mut self.touch.wheel,
        ] {
            *t = t.trim().to_ascii_lowercase();
        }

        let in_range = |p: &P| (0.0..=1.0).contains(&p[0]) && (0.0..=1.0).contains(&p[1]);
        for (i, b) in self.binds.iter_mut().enumerate() {
            let n = i + 1;
            match b {
                Bind::Button { key, pos, .. } => {
                    canon_in_place(key);
                    if let Some(p) = pos {
                        if !in_range(p) {
                            w.push(format!("bind #{n}: pos is outside the screen (0..1)"));
                        }
                    }
                }
                Bind::Joystick {
                    up,
                    down,
                    left,
                    right,
                    pos,
                    radius,
                    ..
                } => {
                    for k in [up, down, left, right] {
                        canon_in_place(k);
                    }
                    if !in_range(pos) {
                        w.push(format!("bind #{n}: pos is outside the screen (0..1)"));
                    }
                    if *radius <= 0.0 {
                        w.push(format!("bind #{n}: radius must be > 0"));
                        *radius = d_radius_stick();
                    }
                }
                Bind::Look {
                    pos,
                    radius,
                    hold_key,
                    ..
                } => {
                    if let Some(k) = hold_key {
                        canon_in_place(k);
                    }
                    if !in_range(pos) {
                        w.push(format!("bind #{n}: pos is outside the screen (0..1)"));
                    }
                    if *radius <= 0.0 {
                        w.push(format!("bind #{n}: radius must be > 0"));
                        *radius = d_radius_look();
                    }
                }
                Bind::Aim {
                    key, pos, radius, ..
                } => {
                    canon_in_place(key);
                    if !in_range(pos) {
                        w.push(format!("bind #{n}: pos is outside the screen (0..1)"));
                    }
                    if *radius <= 0.0 {
                        w.push(format!("bind #{n}: radius must be > 0"));
                        *radius = d_radius_aim();
                    }
                }
                Bind::Swipe { key, from, to, .. } => {
                    canon_in_place(key);
                    if !in_range(from) || !in_range(to) {
                        w.push(format!("bind #{n}: from/to are outside the screen (0..1)"));
                    }
                }
                Bind::Chat { key, .. } => canon_in_place(key),
                Bind::AndroidKey { key, android, .. } => {
                    canon_in_place(key);
                    if crate::keys::android_code_by_name(android).is_none() {
                        w.push(format!("bind #{n}: unknown Android key `{android}`"));
                    }
                }
            }
        }
        w
    }

    fn round(&mut self) {
        self.game.sensitivity = r4(self.game.sensitivity);
        self.touch.swipe_len = r4(self.touch.swipe_len);
        for b in &mut self.binds {
            match b {
                Bind::Button { pos, turbo_hz, .. } => {
                    if let Some(p) = pos {
                        round_p(p);
                    }
                    *turbo_hz = r4(*turbo_hz);
                }
                Bind::Joystick { pos, radius, .. } => {
                    round_p(pos);
                    *radius = r4(*radius);
                }
                Bind::Look {
                    pos,
                    radius,
                    sensitivity,
                    ..
                } => {
                    round_p(pos);
                    *radius = r4(*radius);
                    *sensitivity = r4(*sensitivity);
                }
                Bind::Aim {
                    pos,
                    radius,
                    origin,
                    gain,
                    sensitivity,
                    ..
                } => {
                    round_p(pos);
                    if let Some(o) = origin {
                        round_p(o);
                    }
                    *radius = r4(*radius);
                    *gain = r4(*gain);
                    *sensitivity = r4(*sensitivity);
                }
                Bind::Swipe { from, to, .. } => {
                    round_p(from);
                    round_p(to);
                }
                Bind::Chat { pos, .. } => {
                    if let Some(p) = pos {
                        round_p(p);
                    }
                }
                Bind::AndroidKey { .. } => {}
            }
        }
    }

    /// All draggable points, in binding order.
    pub fn handles(&self) -> Vec<Handle> {
        let mut v = Vec::new();
        for (i, b) in self.binds.iter().enumerate() {
            let mut add = |kind, pos: P, label: String| {
                v.push(Handle {
                    bind: i,
                    kind,
                    pos,
                    label,
                })
            };
            match b {
                Bind::Button {
                    key, pos: Some(p), ..
                } => add(HandleKind::Pos, *p, key.clone()),
                Bind::Button { .. } => {}
                Bind::Joystick { pos, .. } => add(HandleKind::Pos, *pos, "STICK".into()),
                Bind::Look { pos, .. } => add(HandleKind::Pos, *pos, "LOOK".into()),
                Bind::Aim {
                    key,
                    pos,
                    mode,
                    origin,
                    ..
                } => {
                    add(HandleKind::Pos, *pos, key.clone());
                    if *mode == AimMode::Cursor {
                        add(
                            HandleKind::Origin,
                            origin.unwrap_or([0.5, 0.5]),
                            "HERO".into(),
                        );
                    }
                }
                Bind::Swipe { key, from, to, .. } => {
                    add(HandleKind::From, *from, key.clone());
                    add(HandleKind::To, *to, "TO".into());
                }
                Bind::Chat {
                    key, pos: Some(p), ..
                } => add(HandleKind::Pos, *p, key.clone()),
                Bind::Chat { .. } => {}
                Bind::AndroidKey { .. } => {}
            }
        }
        v
    }

    pub fn set_handle(&mut self, bind: usize, kind: HandleKind, p: P) {
        let p = [p[0].clamp(0.0, 1.0), p[1].clamp(0.0, 1.0)];
        let Some(b) = self.binds.get_mut(bind) else {
            return;
        };
        match (b, kind) {
            (Bind::Button { pos, .. }, HandleKind::Pos) => *pos = Some(p),
            (Bind::Joystick { pos, .. }, HandleKind::Pos) => *pos = p,
            (Bind::Look { pos, .. }, HandleKind::Pos) => *pos = p,
            (Bind::Aim { pos, .. }, HandleKind::Pos) => *pos = p,
            (Bind::Aim { origin, .. }, HandleKind::Origin) => *origin = Some(p),
            (Bind::Swipe { from, .. }, HandleKind::From) => *from = p,
            (Bind::Swipe { to, .. }, HandleKind::To) => *to = p,
            (Bind::Chat { pos, .. }, HandleKind::Pos) => *pos = Some(p),
            _ => {}
        }
    }

    /// Give a binding another key (buttons, aim, swipe, chat, android keys).
    pub fn rebind(&mut self, bind: usize, new_key: &str) -> bool {
        let k = canon(new_key);
        match self.binds.get_mut(bind) {
            Some(
                Bind::Button { key, .. }
                | Bind::Aim { key, .. }
                | Bind::Swipe { key, .. }
                | Bind::Chat { key, .. }
                | Bind::AndroidKey { key, .. },
            ) => {
                *key = k;
                true
            }
            _ => false,
        }
    }

    /// Append a plain hold-button for `key` at `pos`.
    pub fn add_button(&mut self, key: &str, pos: P) -> usize {
        self.binds.push(Bind::Button {
            key: canon(key),
            pos: Some([pos[0].clamp(0.0, 1.0), pos[1].clamp(0.0, 1.0)]),
            hold: true,
            toggle: false,
            turbo_hz: 0.0,
            note: None,
        });
        self.binds.len() - 1
    }

    pub fn remove_bind(&mut self, bind: usize) -> bool {
        if bind < self.binds.len() {
            self.binds.remove(bind);
            true
        } else {
            false
        }
    }

    /// Grow/shrink the radius of a stick, look area or aim button.
    pub fn adjust_radius(&mut self, bind: usize, delta: f64) -> bool {
        let Some(b) = self.binds.get_mut(bind) else {
            return false;
        };
        match b {
            Bind::Joystick { radius, .. }
            | Bind::Look { radius, .. }
            | Bind::Aim { radius, .. } => {
                *radius = (*radius + delta).clamp(0.01, 1.0);
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
name = "t"
[game]
capture_mouse = true
[hotkeys]
toggle_game = "f1"

[[bind]]
type = "button"
key = "mouse1"
pos = [0.5, 0.5]

[[bind]]
type = "joystick"
up = "w"
down = "s"
left = "a"
right = "d"
pos = [0.15, 0.7]

[[bind]]
type = "aim"
key = "q"
pos = [0.8, 0.8]
mode = "delta"

[[bind]]
type = "android_key"
key = "Backquote"
android = "MENU"
"#;

    #[test]
    fn parses_and_canonicalises() {
        let (km, warnings) = Keymap::parse(SAMPLE).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(km.game.capture_mouse);
        assert_eq!(km.hotkeys.toggle_game, "F1");
        assert_eq!(km.binds.len(), 4);
        match &km.binds[0] {
            Bind::Button { key, hold, .. } => {
                assert_eq!(key, "MouseLeft");
                assert!(*hold);
            }
            _ => panic!(),
        }
        match &km.binds[1] {
            Bind::Joystick {
                up, right, radius, ..
            } => {
                assert_eq!((up.as_str(), right.as_str()), ("W", "D"));
                assert!((radius - 0.12).abs() < 1e-9);
            }
            _ => panic!(),
        }
    }

    #[test]
    fn roundtrips_through_toml() {
        let (km, _) = Keymap::parse(SAMPLE).unwrap();
        let text = km.to_toml().unwrap();
        let (km2, w) = Keymap::parse(&text).unwrap();
        assert!(w.is_empty(), "{w:?}\n{text}");
        assert_eq!(km2.binds.len(), km.binds.len());
        assert!(text.contains("[[bind]]"));
        assert!(
            !text.contains("0.1500000"),
            "numbers must be rounded: {text}"
        );
    }

    #[test]
    fn warns_about_bad_values() {
        let (_, w) = Keymap::parse(
            "[[bind]]\ntype=\"button\"\nkey=\"x\"\npos=[1.5,0.2]\n[[bind]]\ntype=\"android_key\"\nkey=\"z\"\nandroid=\"WAT\"\n",
        )
        .unwrap();
        assert_eq!(w.len(), 2, "{w:?}");
    }

    #[test]
    fn rejects_garbage() {
        assert!(Keymap::parse("[[bind]]\ntype=\"nope\"\n").is_err());
    }

    #[test]
    fn handles_can_be_moved() {
        let (mut km, _) = Keymap::parse(SAMPLE).unwrap();
        let hs = km.handles();
        // button + joystick + aim pos + aim has no origin handle in delta mode
        assert_eq!(hs.len(), 3);
        km.set_handle(0, HandleKind::Pos, [0.25, 0.75]);
        match &km.binds[0] {
            Bind::Button { pos, .. } => assert_eq!(*pos, Some([0.25, 0.75])),
            _ => panic!(),
        }
        assert!(km.adjust_radius(1, 0.05));
        assert!(!km.adjust_radius(0, 0.05));
    }

    #[test]
    fn editor_operations() {
        let (mut km, _) = Keymap::parse(SAMPLE).unwrap();
        let n = km.binds.len();
        let i = km.add_button("x", [2.0, -1.0]); // clamped into the screen
        assert_eq!(i, n);
        match &km.binds[i] {
            Bind::Button { key, pos, hold, .. } => {
                assert_eq!((key.as_str(), *pos, *hold), ("X", Some([1.0, 0.0]), true));
            }
            _ => panic!(),
        }
        assert!(km.rebind(i, "mouse2"));
        assert!(matches!(&km.binds[i], Bind::Button { key, .. } if key == "MouseRight"));
        assert!(
            !km.rebind(1, "k"),
            "a joystick has several keys: not rebindable"
        );
        assert!(km.remove_bind(i));
        assert!(!km.remove_bind(99));
        assert_eq!(km.binds.len(), n);
        // the new hotkey is part of the table and survives a round trip
        assert!(km
            .hotkeys
            .pairs()
            .iter()
            .any(|(id, k)| *id == "quit" && *k == "none"));
    }
}
