//! Turns keyboard/mouse input into Android touch/key events.
//!
//! The engine is pure logic (no window, no sockets) so it can be unit tested.
//! The window layer feeds it events and drains [`Out`] values.
//!
//! Modes:
//! * `Touch` - the mouse is one finger, the keyboard types into the phone
//!   (browsing, YouTube, messaging, any normal app).
//! * `Game`  - keys/mouse follow the key map (joystick, skills, camera...).
//! * `Chat`  - like `Touch`, but Enter/Esc returns to `Game` (typing in a game chat).

use crate::config::{AimMode, Bind, Keymap, P};
use crate::keys::{android_code_by_name, android_keycode, is_modifier, is_special_key};
use crate::protocol::{
    keycode, ControlMsg, ACTION_DOWN, ACTION_MOVE, ACTION_UP, KEY_DOWN, KEY_UP, META_ALT,
    META_CTRL, META_SHIFT,
};
use std::collections::HashSet;
use std::rc::Rc;
use std::time::{Duration, Instant};

const POINTER_MOUSE: u64 = 1;
const POINTER_WHEEL: u64 = 2;
const POINTER_BASE: u64 = 100;
const TAP: Duration = Duration::from_millis(40);
const TURBO_HOLD: Duration = Duration::from_millis(25);
const ANDROID_ESCAPE: u32 = 111;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Touch,
    Game,
    Chat,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Mode::Touch => "TOUCH",
            Mode::Game => "GAME",
            Mode::Chat => "CHAT",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cmd {
    ToggleOverlay,
    ToggleEdit,
    Reload,
    Quit,
}

#[derive(Clone, Debug)]
pub enum Out {
    Control(ControlMsg),
    Mode(Mode),
    Cmd(Cmd),
    Notice(String),
    /// Paste the PC clipboard into the phone.
    Paste,
}

enum Sched {
    Ctl(ControlMsg),
    /// Switch mode, but only if the engine is currently in `from`.
    Mode {
        from: Mode,
        to: Mode,
    },
    /// Release a key as if it had been let go.
    GameKeyUp(String),
}

#[derive(Clone, Default)]
struct Rt {
    /// A finger is currently down for this binding.
    down: bool,
    /// The key that drives the binding is held.
    held: bool,
    turbo_next: Option<Instant>,
    accum: (f64, f64),
    last_move: Option<Instant>,
    /// Last finger position (fraction of the screen).
    pos: (f64, f64),
}

pub struct Engine {
    km: Keymap,
    binds: Rc<Vec<Bind>>,
    mode: Mode,
    screen: (u16, u16),
    cursor: (f64, f64),
    pressed: HashSet<String>,
    swallowed: HashSet<String>,
    rt: Vec<Rt>,
    out: Vec<Out>,
    sched: Vec<(Instant, Sched)>,
    held_android: Vec<u32>,
    mouse_down: bool,
    display_off: bool,
    panels_open: bool,
}

fn tup(p: P) -> (f64, f64) {
    (p[0], p[1])
}

fn bind_uses_key(b: &Bind, name: &str) -> bool {
    match b {
        Bind::Button { key, .. }
        | Bind::Aim { key, .. }
        | Bind::Swipe { key, .. }
        | Bind::Chat { key, .. }
        | Bind::AndroidKey { key, .. } => key.as_str() == name,
        Bind::Joystick {
            up,
            down,
            left,
            right,
            ..
        } => [up, down, left, right].iter().any(|k| k.as_str() == name),
        Bind::Look { hold_key, .. } => hold_key.as_deref() == Some(name),
    }
}

impl Engine {
    pub fn new(km: Keymap) -> Self {
        let binds = Rc::new(km.binds.clone());
        let n = binds.len();
        Engine {
            km,
            binds,
            mode: Mode::Touch,
            screen: (0, 0),
            cursor: (0.5, 0.5),
            pressed: HashSet::new(),
            swallowed: HashSet::new(),
            rt: vec![Rt::default(); n],
            out: Vec::new(),
            sched: Vec::new(),
            held_android: Vec::new(),
            mouse_down: false,
            display_off: false,
            panels_open: false,
        }
    }

    /// Swap the key map (after a reload or an edit) keeping the current mode.
    pub fn replace_keymap(&mut self, km: Keymap) {
        self.release_all();
        self.binds = Rc::new(km.binds.clone());
        self.rt = vec![Rt::default(); self.binds.len()];
        self.km = km;
    }

    pub fn keymap(&self) -> &Keymap {
        &self.km
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn is_pressed(&self, name: &str) -> bool {
        self.pressed.contains(name)
    }

    /// True when the window should hide and lock the cursor.
    pub fn capture(&self) -> bool {
        self.mode == Mode::Game && self.km.game.capture_mouse
    }

    /// True while the finger of binding `i` is down (for highlighting).
    pub fn is_active(&self, i: usize) -> bool {
        self.rt.get(i).is_some_and(|r| r.down)
    }

    pub fn take_out(&mut self) -> Vec<Out> {
        std::mem::take(&mut self.out)
    }

    pub fn set_screen(&mut self, w: u16, h: u16) {
        if self.screen != (w, h) {
            if self.screen != (0, 0) {
                self.release_all();
            }
            self.screen = (w, h);
        }
    }

    fn dims(&self) -> (f64, f64) {
        (self.screen.0 as f64, self.screen.1 as f64)
    }

    fn min_dim(&self) -> f64 {
        let (w, h) = self.dims();
        w.min(h)
    }

    fn ctl(&mut self, m: ControlMsg) {
        self.out.push(Out::Control(m));
    }

    fn notice(&mut self, s: &str) {
        self.out.push(Out::Notice(s.to_string()));
    }

    fn touch_msg(&self, action: u8, id: u64, f: (f64, f64)) -> Option<ControlMsg> {
        let (w, h) = self.screen;
        if w == 0 || h == 0 {
            return None;
        }
        let x = (f.0 * w as f64).round().clamp(0.0, (w - 1) as f64) as i32;
        let y = (f.1 * h as f64).round().clamp(0.0, (h - 1) as f64) as i32;
        Some(ControlMsg::Touch {
            action,
            id,
            x,
            y,
            w,
            h,
            pressure: if action == ACTION_UP { 0.0 } else { 1.0 },
        })
    }

    fn touch(&mut self, action: u8, id: u64, f: (f64, f64)) {
        if let Some(m) = self.touch_msg(action, id, f) {
            self.ctl(m);
        }
    }

    fn touch_at(&mut self, at: Instant, action: u8, id: u64, f: (f64, f64)) {
        if let Some(m) = self.touch_msg(action, id, f) {
            self.sched.push((at, Sched::Ctl(m)));
        }
    }

    fn key_tap(&mut self, code: u32, meta: u32) {
        self.ctl(ControlMsg::Key {
            action: KEY_DOWN,
            keycode: code,
            repeat: 0,
            meta,
        });
        self.ctl(ControlMsg::Key {
            action: KEY_UP,
            keycode: code,
            repeat: 0,
            meta,
        });
    }

    // ---------------------------------------------------------------- modes

    pub fn set_mode(&mut self, m: Mode) {
        if self.mode == m {
            return;
        }
        self.release_all();
        self.mode = m;
        self.out.push(Out::Mode(m));
        self.notice(match m {
            Mode::Touch => "TOUCH MODE",
            Mode::Game => "GAME MODE",
            Mode::Chat => "CHAT - ENTER SENDS, ESC CANCELS",
        });
    }

    /// Lift every finger and release every key (mode change, focus loss, reload).
    pub fn release_all(&mut self) {
        let binds = self.binds.clone();
        for i in 0..binds.len() {
            let (down, pos) = (self.rt[i].down, self.rt[i].pos);
            self.rt[i] = Rt::default();
            if down {
                self.touch(ACTION_UP, POINTER_BASE + i as u64, pos);
            }
        }
        if self.mouse_down {
            self.mouse_down = false;
            let c = self.cursor;
            self.touch(ACTION_UP, POINTER_MOUSE, c);
        }
        // Finish pending releases so nothing stays pressed on the phone.
        for (_, s) in std::mem::take(&mut self.sched) {
            if let Sched::Ctl(
                m @ ControlMsg::Touch {
                    action: ACTION_UP, ..
                },
            ) = s
            {
                self.ctl(m);
            }
        }
        for code in std::mem::take(&mut self.held_android) {
            self.ctl(ControlMsg::Key {
                action: KEY_UP,
                keycode: code,
                repeat: 0,
                meta: 0,
            });
        }
        self.pressed.clear();
    }

    // -------------------------------------------------------------- hotkeys

    fn hotkey(&self, name: &str) -> Option<&'static str> {
        self.km
            .hotkeys
            .pairs()
            .into_iter()
            .find(|(_, k)| *k == name)
            .map(|(id, _)| id)
    }

    fn do_hotkey(&mut self, id: &str) {
        match id {
            "toggle_game" => {
                let to = if self.mode == Mode::Game {
                    Mode::Touch
                } else {
                    Mode::Game
                };
                self.set_mode(to);
            }
            "chat" => match self.mode {
                Mode::Game => self.set_mode(Mode::Chat),
                Mode::Chat => self.set_mode(Mode::Game),
                Mode::Touch => self.notice("CHAT KEY WORKS IN GAME MODE"),
            },
            "edit" => self.out.push(Out::Cmd(Cmd::ToggleEdit)),
            "overlay" => self.out.push(Out::Cmd(Cmd::ToggleOverlay)),
            "reload" => self.out.push(Out::Cmd(Cmd::Reload)),
            "quit" => self.out.push(Out::Cmd(Cmd::Quit)),
            "back" => self.key_tap(keycode::BACK, 0),
            "home" => self.key_tap(keycode::HOME, 0),
            "recents" => self.key_tap(keycode::APP_SWITCH, 0),
            "notifications" => {
                self.panels_open = !self.panels_open;
                let m = if self.panels_open {
                    ControlMsg::ExpandNotifications
                } else {
                    ControlMsg::CollapsePanels
                };
                self.ctl(m);
            }
            "volume_down" => self.key_tap(keycode::VOLUME_DOWN, 0),
            "volume_up" => self.key_tap(keycode::VOLUME_UP, 0),
            "display_off" => {
                self.display_off = !self.display_off;
                self.ctl(ControlMsg::SetDisplayPower(!self.display_off));
                self.notice(if self.display_off {
                    "PHONE SCREEN OFF"
                } else {
                    "PHONE SCREEN ON"
                });
            }
            "rotate" => self.ctl(ControlMsg::RotateDevice),
            _ => {}
        }
    }

    fn named_action(&mut self, name: &str) {
        match name {
            "back" => self.key_tap(keycode::BACK, 0),
            "home" => self.key_tap(keycode::HOME, 0),
            "recents" => self.key_tap(keycode::APP_SWITCH, 0),
            _ => {}
        }
    }

    // ---------------------------------------------------------------- input

    /// Keyboard key or mouse button (`MouseLeft`...). `text` is what the key
    /// would type with the current layout.
    pub fn on_key(
        &mut self,
        name: &str,
        pressed: bool,
        repeat: bool,
        text: Option<&str>,
        now: Instant,
    ) {
        if pressed {
            if let Some(id) = self.hotkey(name) {
                if !repeat {
                    self.swallowed.insert(name.to_string());
                    self.do_hotkey(id);
                }
                return;
            }
        } else if self.swallowed.remove(name) {
            return;
        }

        if pressed {
            self.pressed.insert(name.to_string());
        } else {
            self.pressed.remove(name);
        }

        match self.mode {
            Mode::Touch | Mode::Chat => self.touch_key(name, pressed, repeat, text, now),
            Mode::Game => self.game_key(name, pressed, repeat, now),
        }
    }

    /// Text committed by an input method (Vietnamese Telex/VNI, emoji...).
    pub fn on_text(&mut self, t: &str) {
        if self.mode != Mode::Game {
            self.send_text(t);
        }
    }

    fn send_text(&mut self, t: &str) {
        let s: String = t.chars().filter(|c| !c.is_control()).collect();
        if s.is_empty() {
            return;
        }
        if s.is_ascii() {
            self.ctl(ControlMsg::Text(s));
        } else {
            // Characters outside ASCII can't be typed key by key: paste them.
            self.ctl(ControlMsg::SetClipboard {
                seq: 0,
                paste: true,
                text: s,
            });
        }
    }

    fn meta(&self) -> u32 {
        let mut m = 0;
        if self.pressed.contains("Shift") {
            m |= META_SHIFT;
        }
        if self.pressed.contains("Ctrl") {
            m |= META_CTRL;
        }
        if self.pressed.contains("Alt") {
            m |= META_ALT;
        }
        m
    }

    fn pointer_finger(&mut self, pressed: bool) {
        let c = self.cursor;
        if pressed && !self.mouse_down {
            self.mouse_down = true;
            self.touch(ACTION_DOWN, POINTER_MOUSE, c);
        } else if !pressed && self.mouse_down {
            self.mouse_down = false;
            self.touch(ACTION_UP, POINTER_MOUSE, c);
        }
    }

    fn touch_key(
        &mut self,
        name: &str,
        pressed: bool,
        repeat: bool,
        text: Option<&str>,
        now: Instant,
    ) {
        match name {
            "MouseLeft" => return self.pointer_finger(pressed),
            "MouseRight" => {
                if pressed {
                    let a = self.km.touch.right_click.clone();
                    self.named_action(&a);
                }
                return;
            }
            "MouseMiddle" => {
                if pressed {
                    let a = self.km.touch.middle_click.clone();
                    self.named_action(&a);
                }
                return;
            }
            "MouseBack" | "MouseForward" | "WheelUp" | "WheelDown" => return,
            _ => {}
        }
        if is_modifier(name) {
            return;
        }

        let ctrl = self.pressed.contains("Ctrl");
        let alt = self.pressed.contains("Alt");
        let meta = self.meta();

        if self.mode == Mode::Chat && pressed && !repeat {
            if name == "Enter" {
                self.key_tap(keycode::ENTER, meta);
                self.sched.push((
                    now + Duration::from_millis(80),
                    Sched::Mode {
                        from: Mode::Chat,
                        to: Mode::Game,
                    },
                ));
                return;
            }
            if name == "Esc" {
                self.key_tap(keycode::BACK, 0);
                self.sched.push((
                    now + Duration::from_millis(80),
                    Sched::Mode {
                        from: Mode::Chat,
                        to: Mode::Game,
                    },
                ));
                return;
            }
        }

        if ctrl && pressed && !repeat {
            match name {
                "V" => return self.out.push(Out::Paste),
                "C" => return self.ctl(ControlMsg::GetClipboard { copy_key: 1 }),
                "X" => return self.ctl(ControlMsg::GetClipboard { copy_key: 2 }),
                _ => {}
            }
        }

        if is_special_key(name) || ctrl || alt {
            let code = if name == "Esc" {
                match self.km.touch.esc.as_str() {
                    "none" => return,
                    "escape" => ANDROID_ESCAPE,
                    _ => keycode::BACK,
                }
            } else {
                match android_keycode(name) {
                    Some(c) => c,
                    None => return,
                }
            };
            self.ctl(ControlMsg::Key {
                action: if pressed { KEY_DOWN } else { KEY_UP },
                keycode: code,
                repeat: u32::from(pressed && repeat),
                meta,
            });
            return;
        }

        if pressed {
            if let Some(t) = text {
                self.send_text(t);
            }
        }
    }

    // ----------------------------------------------------------- game mode

    fn game_key(&mut self, name: &str, pressed: bool, repeat: bool, now: Instant) {
        if repeat {
            return;
        }
        let binds = self.binds.clone();
        let mut consumed = false;
        for (i, b) in binds.iter().enumerate() {
            if !bind_uses_key(b, name) {
                continue;
            }
            consumed = true;
            let id = POINTER_BASE + i as u64;
            match b {
                Bind::Button {
                    pos,
                    hold,
                    toggle,
                    turbo_hz,
                    ..
                } => self.button(i, pressed, *pos, *hold, *toggle, *turbo_hz, now),
                Bind::Joystick { pos, radius, .. } => self.joystick(i, b, *pos, *radius),
                Bind::Aim {
                    pos,
                    radius,
                    mode,
                    origin,
                    gain,
                    ..
                } => {
                    if pressed {
                        self.rt[i] = Rt {
                            down: true,
                            held: true,
                            pos: tup(*pos),
                            ..Rt::default()
                        };
                        self.touch(ACTION_DOWN, id, tup(*pos));
                        if *mode == AimMode::Cursor {
                            self.aim_cursor(i, *pos, *radius, origin.unwrap_or([0.5, 0.5]), *gain);
                        }
                    } else if self.rt[i].down {
                        let p = self.rt[i].pos;
                        self.rt[i] = Rt::default();
                        self.touch(ACTION_UP, id, p);
                    }
                }
                Bind::Swipe { from, to, ms, .. } => {
                    if pressed {
                        self.schedule_swipe(id, tup(*from), tup(*to), *ms, now);
                    }
                }
                Bind::Chat { pos, .. } => {
                    if pressed {
                        if let Some(p) = pos {
                            self.touch(ACTION_DOWN, id, tup(*p));
                            self.touch_at(now + TAP, ACTION_UP, id, tup(*p));
                        }
                        self.sched.push((
                            now + Duration::from_millis(150),
                            Sched::Mode {
                                from: Mode::Game,
                                to: Mode::Chat,
                            },
                        ));
                    }
                }
                Bind::AndroidKey { android, .. } => {
                    if let Some(code) = android_code_by_name(android) {
                        if pressed {
                            self.held_android.push(code);
                        } else {
                            self.held_android.retain(|c| *c != code);
                        }
                        self.ctl(ControlMsg::Key {
                            action: if pressed { KEY_DOWN } else { KEY_UP },
                            keycode: code,
                            repeat: 0,
                            meta: 0,
                        });
                    }
                }
                Bind::Look { pos, .. } => {
                    // hold_key: keep the finger down while the key is held
                    if pressed {
                        self.rt[i].held = true;
                        if !self.rt[i].down {
                            self.rt[i].down = true;
                            self.rt[i].accum = (0.0, 0.0);
                            self.rt[i].pos = tup(*pos);
                            self.touch(ACTION_DOWN, id, tup(*pos));
                        }
                        self.rt[i].last_move = Some(now);
                    } else {
                        self.rt[i].held = false;
                        if self.rt[i].down {
                            let p = self.rt[i].pos;
                            self.rt[i].down = false;
                            self.touch(ACTION_UP, id, p);
                        }
                    }
                }
            }
        }
        if !consumed
            && name == "MouseLeft"
            && self.km.game.free_cursor_touch
            && !self.km.game.capture_mouse
        {
            self.pointer_finger(pressed);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn button(
        &mut self,
        i: usize,
        pressed: bool,
        pos: Option<P>,
        hold: bool,
        toggle: bool,
        turbo: f64,
        now: Instant,
    ) {
        let id = POINTER_BASE + i as u64;
        if toggle {
            if pressed {
                if self.rt[i].down {
                    let p = self.rt[i].pos;
                    self.rt[i].down = false;
                    self.touch(ACTION_UP, id, p);
                } else {
                    let p = pos.map(tup).unwrap_or(self.cursor);
                    self.rt[i].down = true;
                    self.rt[i].pos = p;
                    self.touch(ACTION_DOWN, id, p);
                }
            }
            return;
        }
        if pressed {
            let p = pos.map(tup).unwrap_or(self.cursor);
            self.rt[i].pos = p;
            self.touch(ACTION_DOWN, id, p);
            if turbo > 0.0 {
                self.rt[i].down = true;
                self.rt[i].held = true;
                self.rt[i].turbo_next = Some(now + Self::turbo_hold(turbo));
            } else if hold {
                self.rt[i].down = true;
                self.rt[i].held = true;
            } else {
                self.touch_at(now + TAP, ACTION_UP, id, p);
            }
        } else {
            let (down, p) = (self.rt[i].down, self.rt[i].pos);
            self.rt[i].down = false;
            self.rt[i].held = false;
            self.rt[i].turbo_next = None;
            if down {
                self.touch(ACTION_UP, id, p);
            }
        }
    }

    fn turbo_hold(hz: f64) -> Duration {
        let period = Duration::from_secs_f64(1.0 / hz.max(0.5));
        TURBO_HOLD.min(period / 2)
    }

    fn joystick(&mut self, i: usize, b: &Bind, pos: P, radius: f64) {
        let Bind::Joystick {
            up,
            down,
            left,
            right,
            ..
        } = b
        else {
            return;
        };
        let k = |n: &String, s: &HashSet<String>| i32::from(s.contains(n.as_str()));
        let dx = k(right, &self.pressed) - k(left, &self.pressed);
        let dy = k(down, &self.pressed) - k(up, &self.pressed);
        let id = POINTER_BASE + i as u64;
        if dx == 0 && dy == 0 {
            if self.rt[i].down {
                let p = self.rt[i].pos;
                self.rt[i].down = false;
                self.touch(ACTION_UP, id, p);
            }
            return;
        }
        let len = f64::from(dx * dx + dy * dy).sqrt();
        let (ux, uy) = (f64::from(dx) / len, f64::from(dy) / len);
        let (w, h) = self.dims();
        let r = radius * self.min_dim();
        let target = (pos[0] + ux * r / w, pos[1] + uy * r / h);
        if !self.rt[i].down {
            self.rt[i].down = true;
            self.touch(ACTION_DOWN, id, tup(pos));
        }
        self.rt[i].pos = target;
        self.touch(ACTION_MOVE, id, target);
    }

    fn aim_cursor(&mut self, i: usize, pos: P, radius: f64, origin: P, gain: f64) {
        let (w, h) = self.dims();
        let vx = (self.cursor.0 - origin[0]) * w * gain;
        let vy = (self.cursor.1 - origin[1]) * h * gain;
        let r = radius * self.min_dim();
        let len = vx.hypot(vy);
        let (vx, vy) = if len > r && len > 0.0 {
            (vx / len * r, vy / len * r)
        } else {
            (vx, vy)
        };
        let target = (pos[0] + vx / w, pos[1] + vy / h);
        self.rt[i].pos = target;
        self.touch(ACTION_MOVE, POINTER_BASE + i as u64, target);
    }

    fn schedule_swipe(&mut self, id: u64, from: (f64, f64), to: (f64, f64), ms: u64, now: Instant) {
        let steps = (ms / 16).clamp(2, 40);
        self.touch(ACTION_DOWN, id, from);
        for s in 1..steps {
            let t = s as f64 / steps as f64;
            let p = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
            self.touch_at(
                now + Duration::from_millis(ms * s / steps),
                ACTION_MOVE,
                id,
                p,
            );
        }
        self.touch_at(now + Duration::from_millis(ms), ACTION_UP, id, to);
    }

    // -------------------------------------------------------------- pointer

    /// Absolute cursor position as a fraction of the screen.
    pub fn on_cursor(&mut self, fx: f64, fy: f64, now: Instant) {
        let prev = self.cursor;
        self.cursor = (fx.clamp(0.0, 1.0), fy.clamp(0.0, 1.0));
        if self.mouse_down {
            let c = self.cursor;
            self.touch(ACTION_MOVE, POINTER_MOUSE, c);
        }
        if self.mode == Mode::Game {
            let (w, h) = self.dims();
            if !self.km.game.capture_mouse {
                self.motion(
                    (self.cursor.0 - prev.0) * w,
                    (self.cursor.1 - prev.1) * h,
                    now,
                );
            }
            let binds = self.binds.clone();
            for (i, b) in binds.iter().enumerate() {
                if let Bind::Aim {
                    pos,
                    radius,
                    mode: AimMode::Cursor,
                    origin,
                    gain,
                    ..
                } = b
                {
                    if self.rt[i].down {
                        self.aim_cursor(i, *pos, *radius, origin.unwrap_or([0.5, 0.5]), *gain);
                    }
                }
            }
        }
    }

    /// Raw mouse movement in frame pixels (used while the cursor is captured).
    pub fn on_raw_motion(&mut self, dx: f64, dy: f64, now: Instant) {
        if self.capture() {
            self.motion(dx, dy, now);
        }
    }

    fn motion(&mut self, dx: f64, dy: f64, now: Instant) {
        if self.mode != Mode::Game || (dx == 0.0 && dy == 0.0) {
            return;
        }
        let gs = self.km.game.sensitivity;
        let binds = self.binds.clone();
        for (i, b) in binds.iter().enumerate() {
            match b {
                Bind::Look {
                    pos,
                    radius,
                    sensitivity,
                    ..
                } => self.look_motion(
                    i,
                    *pos,
                    *radius,
                    dx * sensitivity * gs,
                    dy * sensitivity * gs,
                    now,
                ),
                Bind::Aim {
                    pos,
                    radius,
                    mode: AimMode::Delta,
                    sensitivity,
                    ..
                } if self.rt[i].down => {
                    let (w, h) = self.dims();
                    let r = radius * self.min_dim();
                    let mut a = (
                        self.rt[i].accum.0 + dx * sensitivity * gs,
                        self.rt[i].accum.1 + dy * sensitivity * gs,
                    );
                    let len = a.0.hypot(a.1);
                    if len > r && len > 0.0 {
                        a = (a.0 / len * r, a.1 / len * r);
                    }
                    self.rt[i].accum = a;
                    let target = (pos[0] + a.0 / w, pos[1] + a.1 / h);
                    self.rt[i].pos = target;
                    self.touch(ACTION_MOVE, POINTER_BASE + i as u64, target);
                }
                _ => {}
            }
        }
    }

    fn look_motion(&mut self, i: usize, pos: P, radius: f64, dx: f64, dy: f64, now: Instant) {
        let id = POINTER_BASE + i as u64;
        let (w, h) = self.dims();
        if !self.rt[i].down {
            self.rt[i].down = true;
            self.rt[i].accum = (0.0, 0.0);
            self.touch(ACTION_DOWN, id, tup(pos));
        }
        let a = (self.rt[i].accum.0 + dx, self.rt[i].accum.1 + dy);
        let r = radius * self.min_dim();
        self.rt[i].last_move = Some(now);
        if a.0.hypot(a.1) > r {
            // Reached the edge of the look area: lift and start again from the centre.
            let held = self.rt[i].held;
            let edge = (pos[0] + a.0 / w, pos[1] + a.1 / h);
            self.touch(ACTION_MOVE, id, edge);
            self.touch(ACTION_UP, id, edge);
            self.rt[i].accum = (0.0, 0.0);
            self.rt[i].pos = tup(pos);
            if held {
                self.touch(ACTION_DOWN, id, tup(pos));
            } else {
                self.rt[i].down = false;
            }
        } else {
            self.rt[i].accum = a;
            let target = (pos[0] + a.0 / w, pos[1] + a.1 / h);
            self.rt[i].pos = target;
            self.touch(ACTION_MOVE, id, target);
        }
    }

    pub fn on_wheel(&mut self, dx: f64, dy: f64, now: Instant) {
        if dx == 0.0 && dy == 0.0 {
            return;
        }
        if self.mode == Mode::Game {
            let name = if dy > 0.0 { "WheelUp" } else { "WheelDown" };
            if dy != 0.0 && self.binds.iter().any(|b| bind_uses_key(b, name)) {
                self.game_key(name, true, false, now);
                self.sched
                    .push((now + TAP, Sched::GameKeyUp(name.to_string())));
                return;
            }
            if self.km.game.capture_mouse || !self.km.game.free_cursor_touch {
                return;
            }
        }
        if self.km.touch.wheel == "swipe" {
            if dy != 0.0 {
                self.wheel_swipe(dy, now);
            }
            return;
        }
        let (w, h) = self.screen;
        if w == 0 || h == 0 {
            return;
        }
        let x = (self.cursor.0 * w as f64)
            .round()
            .clamp(0.0, (w - 1) as f64) as i32;
        let y = (self.cursor.1 * h as f64)
            .round()
            .clamp(0.0, (h - 1) as f64) as i32;
        self.ctl(ControlMsg::Scroll {
            x,
            y,
            w,
            h,
            hscroll: dx as f32,
            vscroll: dy as f32,
        });
    }

    fn wheel_swipe(&mut self, dy: f64, now: Instant) {
        let len = self.km.touch.swipe_len * dy.clamp(-3.0, 3.0);
        let start = self.cursor;
        let end = (start.0, (start.1 + len).clamp(0.02, 0.98));
        self.schedule_swipe(POINTER_WHEEL, start, end, 140, now);
    }

    // ---------------------------------------------------------------- timers

    /// Run scheduled work. Returns when `tick` should be called again, if ever.
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        let mut due = Vec::new();
        let mut rest = Vec::new();
        for (t, s) in std::mem::take(&mut self.sched) {
            if t <= now {
                due.push((t, s));
            } else {
                rest.push((t, s));
            }
        }
        self.sched = rest;
        due.sort_by_key(|(t, _)| *t);
        for (_, s) in due {
            match s {
                Sched::Ctl(m) => self.ctl(m),
                Sched::Mode { from, to } => {
                    if self.mode == from {
                        self.set_mode(to);
                    }
                }
                Sched::GameKeyUp(name) => {
                    self.pressed.remove(&name);
                    if self.mode == Mode::Game {
                        self.game_key(&name, false, false, now);
                    }
                }
            }
        }

        let mut next: Option<Instant> = self.sched.iter().map(|(t, _)| *t).min();
        let consider = |t: Instant, next: &mut Option<Instant>| {
            *next = Some(next.map_or(t, |n| n.min(t)));
        };

        let binds = self.binds.clone();
        for (i, b) in binds.iter().enumerate() {
            let id = POINTER_BASE + i as u64;
            match b {
                Bind::Button { turbo_hz, .. } if *turbo_hz > 0.0 => {
                    let Some(t) = self.rt[i].turbo_next else {
                        continue;
                    };
                    if t > now {
                        consider(t, &mut next);
                        continue;
                    }
                    if !self.rt[i].held {
                        self.rt[i].turbo_next = None;
                        continue;
                    }
                    let hold = Self::turbo_hold(*turbo_hz);
                    let period = Duration::from_secs_f64(1.0 / turbo_hz.max(0.5));
                    let p = self.rt[i].pos;
                    let after = if self.rt[i].down {
                        self.rt[i].down = false;
                        self.touch(ACTION_UP, id, p);
                        period.saturating_sub(hold)
                    } else {
                        self.rt[i].down = true;
                        self.touch(ACTION_DOWN, id, p);
                        hold
                    };
                    self.rt[i].turbo_next = Some(now + after);
                    consider(now + after, &mut next);
                }
                Bind::Look { idle_ms, .. } => {
                    let (down, held, last) =
                        (self.rt[i].down, self.rt[i].held, self.rt[i].last_move);
                    if down && !held {
                        if let Some(lm) = last {
                            let deadline = lm + Duration::from_millis(*idle_ms);
                            if now >= deadline {
                                let p = self.rt[i].pos;
                                self.rt[i].down = false;
                                self.rt[i].accum = (0.0, 0.0);
                                self.touch(ACTION_UP, id, p);
                            } else {
                                consider(deadline, &mut next);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: &str = r#"
[game]
capture_mouse = true

[[bind]]
type = "joystick"
up = "W"
down = "S"
left = "A"
right = "D"
pos = [0.15, 0.7]
radius = 0.12

[[bind]]
type = "button"
key = "Space"
pos = [0.9, 0.8]

[[bind]]
type = "button"
key = "E"
pos = [0.5, 0.5]
hold = false

[[bind]]
type = "button"
key = "R"
pos = [0.6, 0.6]
turbo_hz = 10.0

[[bind]]
type = "look"
pos = [0.7, 0.5]
radius = 0.2
idle_ms = 100
hold_key = "MouseLeft"

[[bind]]
type = "aim"
key = "Q"
pos = [0.8, 0.9]
radius = 0.1
mode = "delta"

[[bind]]
type = "aim"
key = "T"
pos = [0.8, 0.5]
radius = 0.1
mode = "cursor"
origin = [0.5, 0.5]

[[bind]]
type = "chat"
key = "Enter"
pos = [0.3, 0.05]

[[bind]]
type = "android_key"
key = "M"
android = "MENU"

[[bind]]
type = "swipe"
key = "G"
from = [0.5, 0.8]
to = [0.5, 0.4]
ms = 160
"#;

    fn engine() -> Engine {
        let (km, w) = Keymap::parse(MAP).unwrap();
        assert!(w.is_empty(), "{w:?}");
        let mut e = Engine::new(km);
        e.set_screen(1280, 576);
        e
    }

    fn ctls(o: Vec<Out>) -> Vec<ControlMsg> {
        o.into_iter()
            .filter_map(|o| match o {
                Out::Control(m) => Some(m),
                _ => None,
            })
            .collect()
    }

    fn touches(v: &[ControlMsg]) -> Vec<(u8, u64, i32, i32)> {
        v.iter()
            .filter_map(|m| match m {
                ControlMsg::Touch {
                    action, id, x, y, ..
                } => Some((*action, *id, *x, *y)),
                _ => None,
            })
            .collect()
    }

    fn game(e: &mut Engine) {
        e.set_mode(Mode::Game);
        e.take_out();
    }

    #[test]
    fn joystick_moves_and_releases() {
        let mut e = engine();
        game(&mut e);
        let t0 = Instant::now();
        e.on_key("W", true, false, None, t0);
        let t = touches(&ctls(e.take_out()));
        // down at the stick centre then move one radius up (0.12 * 576 = 69 px)
        assert_eq!(t[0], (ACTION_DOWN, POINTER_BASE, 192, 403));
        assert_eq!(t[1].0, ACTION_MOVE);
        assert_eq!((t[1].2, t[1].3), (192, 403 - 69));
        // add D: diagonal, shorter on each axis (69 / sqrt 2 = 49)
        e.on_key("D", true, false, None, t0);
        let t = touches(&ctls(e.take_out()));
        assert_eq!(t.len(), 1);
        assert_eq!((t[0].2, t[0].3), (192 + 49, 403 - 49));
        e.on_key("W", false, false, None, t0);
        e.on_key("D", false, false, None, t0);
        let t = touches(&ctls(e.take_out()));
        assert_eq!(t.last().unwrap().0, ACTION_UP);
    }

    #[test]
    fn hold_and_quick_tap_buttons() {
        let mut e = engine();
        game(&mut e);
        let t0 = Instant::now();
        e.on_key("Space", true, false, None, t0);
        e.on_key("Space", true, true, None, t0); // OS key repeat is ignored
        let t = touches(&ctls(e.take_out()));
        assert_eq!(t, vec![(ACTION_DOWN, POINTER_BASE + 1, 1152, 461)]);
        e.on_key("Space", false, false, None, t0);
        assert_eq!(touches(&ctls(e.take_out()))[0].0, ACTION_UP);

        // quick tap: up is scheduled
        e.on_key("E", true, false, None, t0);
        let t = touches(&ctls(e.take_out()));
        assert_eq!(t.len(), 1);
        e.on_key("E", false, false, None, t0);
        assert!(touches(&ctls(e.take_out())).is_empty());
        assert!(e.tick(t0).is_some());
        assert!(touches(&ctls(e.take_out())).is_empty());
        e.tick(t0 + Duration::from_millis(50));
        let t = touches(&ctls(e.take_out()));
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].0, ACTION_UP);
    }

    #[test]
    fn turbo_repeats_while_held() {
        let mut e = engine();
        game(&mut e);
        let t0 = Instant::now();
        e.on_key("R", true, false, None, t0);
        assert_eq!(touches(&ctls(e.take_out()))[0].0, ACTION_DOWN);
        e.tick(t0 + Duration::from_millis(30));
        assert_eq!(touches(&ctls(e.take_out()))[0].0, ACTION_UP);
        e.tick(t0 + Duration::from_millis(110));
        assert_eq!(touches(&ctls(e.take_out()))[0].0, ACTION_DOWN);
        e.on_key("R", false, false, None, t0 + Duration::from_millis(120));
        assert_eq!(touches(&ctls(e.take_out()))[0].0, ACTION_UP);
        assert!(touches(&ctls({
            e.tick(t0 + Duration::from_millis(500));
            e.take_out()
        }))
        .is_empty());
    }

    #[test]
    fn look_drags_then_lifts_when_idle() {
        let mut e = engine();
        game(&mut e);
        let t0 = Instant::now();
        e.on_raw_motion(10.0, 0.0, t0);
        let t = touches(&ctls(e.take_out()));
        assert_eq!(t[0], (ACTION_DOWN, POINTER_BASE + 4, 896, 288));
        assert_eq!(t[1], (ACTION_MOVE, POINTER_BASE + 4, 906, 288));
        assert_eq!(e.tick(t0), Some(t0 + Duration::from_millis(100)));
        e.tick(t0 + Duration::from_millis(150));
        assert_eq!(touches(&ctls(e.take_out()))[0].0, ACTION_UP);
    }

    #[test]
    fn look_recentres_at_the_edge_and_hold_key_keeps_finger() {
        let mut e = engine();
        game(&mut e);
        let t0 = Instant::now();
        e.on_key("MouseLeft", true, false, None, t0); // hold_key of the look binding
        let t = touches(&ctls(e.take_out()));
        assert_eq!(t, vec![(ACTION_DOWN, POINTER_BASE + 4, 896, 288)]);
        // radius 0.2 * 576 = 115 px; push 200 px
        e.on_raw_motion(200.0, 0.0, t0);
        let t = touches(&ctls(e.take_out()));
        let actions: Vec<u8> = t.iter().map(|x| x.0).collect();
        assert_eq!(actions, vec![ACTION_MOVE, ACTION_UP, ACTION_DOWN]);
        // still held after the idle period
        e.tick(t0 + Duration::from_secs(5));
        assert!(touches(&ctls(e.take_out())).is_empty());
        e.on_key("MouseLeft", false, false, None, t0);
        assert_eq!(touches(&ctls(e.take_out()))[0].0, ACTION_UP);
    }

    #[test]
    fn aim_delta_and_cursor() {
        let mut e = engine();
        game(&mut e);
        let t0 = Instant::now();
        e.on_key("Q", true, false, None, t0);
        e.take_out();
        e.on_raw_motion(1000.0, 0.0, t0); // clamped to radius 0.1 * 576 = 57.6
        let t = touches(&ctls(e.take_out()));
        let q = t
            .iter()
            .find(|x| x.1 == POINTER_BASE + 5 && x.0 == ACTION_MOVE)
            .unwrap();
        assert_eq!(q.2, (0.8f64 * 1280.0).round() as i32 + 58);
        e.on_key("Q", false, false, None, t0);
        assert_eq!(touches(&ctls(e.take_out())).last().unwrap().0, ACTION_UP);

        // cursor mode: cursor to the right of the hero -> finger to the right
        e.on_cursor(0.75, 0.5, t0);
        e.take_out();
        e.on_key("T", true, false, None, t0);
        let t = touches(&ctls(e.take_out()));
        assert_eq!(t[0].0, ACTION_DOWN);
        let mv = t.iter().find(|x| x.0 == ACTION_MOVE).unwrap();
        assert_eq!(mv.2, (0.8f64 * 1280.0).round() as i32 + 58); // clamped
        assert_eq!(mv.3, 288);
    }

    #[test]
    fn hotkeys_switch_modes_and_swallow_both_edges() {
        let (km, _) = Keymap::parse("").unwrap();
        let mut e = Engine::new(km);
        e.set_screen(100, 100);
        let t0 = Instant::now();
        assert_eq!(e.mode(), Mode::Touch);
        e.on_key("F1", true, false, None, t0);
        e.on_key("F1", false, false, None, t0);
        assert_eq!(e.mode(), Mode::Game);
        let out = e.take_out();
        assert!(out.iter().any(|o| matches!(o, Out::Mode(Mode::Game))));
        assert!(ctls(out).is_empty());
        e.on_key("F1", true, false, None, t0);
        assert_eq!(e.mode(), Mode::Touch);
        // F6 = back
        e.take_out();
        e.on_key("F6", true, false, None, t0);
        let c = ctls(e.take_out());
        assert_eq!(c.len(), 2);
        assert!(matches!(
            c[0],
            ControlMsg::Key {
                action: KEY_DOWN,
                keycode: 4,
                ..
            }
        ));
    }

    #[test]
    fn touch_mode_mouse_text_and_keys() {
        let (km, _) = Keymap::parse("").unwrap();
        let mut e = Engine::new(km);
        e.set_screen(1000, 500);
        let t0 = Instant::now();
        e.on_cursor(0.5, 0.5, t0);
        e.on_key("MouseLeft", true, false, None, t0);
        e.on_cursor(0.6, 0.5, t0);
        e.on_key("MouseLeft", false, false, None, t0);
        let t = touches(&ctls(e.take_out()));
        assert_eq!(
            t.iter().map(|x| (x.0, x.2)).collect::<Vec<_>>(),
            vec![(ACTION_DOWN, 500), (ACTION_MOVE, 600), (ACTION_UP, 600)]
        );
        // typing
        e.on_key("H", true, false, Some("h"), t0);
        e.on_key("H", false, false, None, t0);
        assert_eq!(ctls(e.take_out()), vec![ControlMsg::Text("h".into())]);
        e.on_text("xin chào");
        assert!(matches!(
            ctls(e.take_out())[0],
            ControlMsg::SetClipboard { paste: true, .. }
        ));
        // Backspace is a key event, Esc is Back, right click does nothing by default
        e.on_key("Backspace", true, false, None, t0);
        e.on_key("Esc", true, false, None, t0);
        e.on_key("MouseRight", true, false, None, t0);
        let c = ctls(e.take_out());
        assert_eq!(c.len(), 2);
        assert!(matches!(c[0], ControlMsg::Key { keycode: 67, .. }));
        assert!(matches!(c[1], ControlMsg::Key { keycode: 4, .. }));
        // Ctrl+V pastes the PC clipboard
        e.on_key("Ctrl", true, false, None, t0);
        e.on_key("V", true, false, Some("\u{16}"), t0);
        assert!(e.take_out().iter().any(|o| matches!(o, Out::Paste)));
        // wheel scrolls at the cursor
        e.on_wheel(0.0, 1.0, t0);
        assert!(
            matches!(ctls(e.take_out())[0], ControlMsg::Scroll { vscroll, .. } if vscroll == 1.0)
        );
    }

    #[test]
    fn chat_flow_returns_to_game() {
        let mut e = engine();
        game(&mut e);
        let t0 = Instant::now();
        e.on_key("Enter", true, false, None, t0); // chat binding: tap the chat button
        e.on_key("Enter", false, false, None, t0);
        assert_eq!(touches(&ctls(e.take_out())).len(), 1);
        e.tick(t0 + Duration::from_millis(60));
        assert_eq!(touches(&ctls(e.take_out()))[0].0, ACTION_UP);
        e.tick(t0 + Duration::from_millis(200));
        assert_eq!(e.mode(), Mode::Chat);
        e.take_out();
        // letters now type
        e.on_key("A", true, false, Some("a"), t0);
        assert_eq!(ctls(e.take_out()), vec![ControlMsg::Text("a".into())]);
        // Enter sends and goes back to the game
        e.on_key("Enter", true, false, None, t0);
        let c = ctls(e.take_out());
        assert!(matches!(c[0], ControlMsg::Key { keycode: 66, .. }));
        e.tick(t0 + Duration::from_millis(400));
        assert_eq!(e.mode(), Mode::Game);
    }

    #[test]
    fn leaving_game_mode_lifts_every_finger() {
        let mut e = engine();
        game(&mut e);
        let t0 = Instant::now();
        e.on_key("W", true, false, None, t0);
        e.on_key("Space", true, false, None, t0);
        e.on_key("M", true, false, None, t0);
        e.take_out();
        e.set_mode(Mode::Touch);
        let c = ctls(e.take_out());
        let ups = touches(&c).iter().filter(|t| t.0 == ACTION_UP).count();
        assert_eq!(ups, 2);
        assert!(c.iter().any(|m| matches!(
            m,
            ControlMsg::Key {
                action: KEY_UP,
                keycode: 82,
                ..
            }
        )));
    }

    #[test]
    fn swipe_and_android_key() {
        let mut e = engine();
        game(&mut e);
        let t0 = Instant::now();
        e.on_key("G", true, false, None, t0);
        assert_eq!(touches(&ctls(e.take_out())).len(), 1);
        e.tick(t0 + Duration::from_millis(500));
        let t = touches(&ctls(e.take_out()));
        assert_eq!(t.last().unwrap(), &(ACTION_UP, POINTER_BASE + 9, 640, 230));
        assert!(t.len() >= 3);
    }

    #[test]
    fn nothing_is_sent_before_the_screen_size_is_known() {
        let (km, _) = Keymap::parse(MAP).unwrap();
        let mut e = Engine::new(km);
        e.set_mode(Mode::Game);
        e.take_out();
        e.on_key("Space", true, false, None, Instant::now());
        assert!(ctls(e.take_out()).is_empty());
    }
}
