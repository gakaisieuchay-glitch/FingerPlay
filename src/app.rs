//! The window: input in, picture out, key-map editor.

use crate::config::{HandleKind, Keymap};
use crate::engine::{Cmd, Engine, Mode, Out};
use crate::keys::{android_keycode, canon, is_modifier};
use crate::protocol::ControlMsg;
use crate::session::{Event, Session};
use crate::ui::{self, Canvas, OverlayState, View};
use anyhow::{anyhow, Result};
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event::{
    DeviceEvent, DeviceId, ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::PhysicalKey;
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};

pub enum UserEvent {
    Session(Event),
}

pub fn make_event_loop() -> Result<(EventLoop<UserEvent>, EventLoopProxy<UserEvent>)> {
    let el = EventLoop::<UserEvent>::with_user_event()
        .build()
        .map_err(|e| anyhow!("cannot open a window: {e}"))?;
    let proxy = el.create_proxy();
    Ok((el, proxy))
}

pub struct AppConfig {
    pub keymap: Keymap,
    /// Where F3 saves edits and F5 reloads from.
    pub save_path: PathBuf,
    pub fullscreen: bool,
    pub always_on_top: bool,
    /// Window height in logical pixels for the first picture.
    pub window_height: f64,
}

struct Edit {
    km: Keymap,
    drag: Option<(usize, HandleKind)>,
    hover: Option<usize>,
    selected: Option<usize>,
    dirty: bool,
}

struct Gfx {
    window: Arc<Window>,
    surface: softbuffer::Surface<Arc<Window>, Arc<Window>>,
}

#[derive(PartialEq, Clone, Copy)]
enum Grab {
    Free,
    Confined,
    Captured,
}

struct App {
    cfg: AppConfig,
    session: Session,
    engine: Engine,
    gfx: Option<Gfx>,
    clipboard: Option<arboard::Clipboard>,
    edit: Option<Edit>,
    overlay: bool,
    notice: Option<(String, Instant)>,
    cursor_px: (f64, f64),
    frame_dims: (usize, usize),
    grab: Grab,
    focused: bool,
    alt_down: bool,
    ime_preedit: bool,
    exit_reason: Option<String>,
    fatal: Option<String>,
}

pub fn run(el: EventLoop<UserEvent>, session: Session, cfg: AppConfig) -> Result<()> {
    let mut engine = Engine::new(cfg.keymap.clone());
    let has_binds = !cfg.keymap.binds.is_empty();
    engine.set_screen(
        session.size.0.min(65535) as u16,
        session.size.1.min(65535) as u16,
    );
    if has_binds {
        engine.set_mode(Mode::Game);
    }
    let mut app = App {
        clipboard: arboard::Clipboard::new().ok(),
        cfg,
        session,
        engine,
        gfx: None,
        edit: None,
        overlay: has_binds,
        notice: None,
        cursor_px: (0.0, 0.0),
        frame_dims: (0, 0),
        grab: Grab::Free,
        focused: true,
        alt_down: false,
        ime_preedit: false,
        exit_reason: None,
        fatal: None,
    };
    app.notify("F1 GAME/TOUCH   F3 EDIT BUTTONS   F4 OVERLAY");
    el.run_app(&mut app)
        .map_err(|e| anyhow!("window error: {e}"))?;
    match app.fatal {
        Some(m) => Err(anyhow!(m)),
        None => Ok(()),
    }
}

fn btn_name(b: MouseButton) -> Option<&'static str> {
    match b {
        MouseButton::Left => Some("MouseLeft"),
        MouseButton::Right => Some("MouseRight"),
        MouseButton::Middle => Some("MouseMiddle"),
        MouseButton::Back => Some("MouseBack"),
        MouseButton::Forward => Some("MouseForward"),
        MouseButton::Other(_) => None,
    }
}

impl App {
    fn notify(&mut self, s: &str) {
        self.notice = Some((s.to_string(), Instant::now() + Duration::from_millis(2200)));
        self.redraw();
    }

    fn redraw(&self) {
        if let Some(g) = &self.gfx {
            g.window.request_redraw();
        }
    }

    fn view(&self) -> View {
        match &self.gfx {
            Some(g) => {
                let s = g.window.inner_size();
                View::fit(s.width, s.height, self.frame_dims.0, self.frame_dims.1)
            }
            None => View {
                x: 0.0,
                y: 0.0,
                w: 1.0,
                h: 1.0,
            },
        }
    }

    fn title(&self) -> String {
        let mode = if self.edit.is_some() {
            "EDIT"
        } else {
            self.engine.mode().label()
        };
        format!("FingerPlay - {} [{}]", self.session.device_name, mode)
    }

    fn update_title(&self) {
        if let Some(g) = &self.gfx {
            g.window.set_title(&self.title());
        }
    }

    // ----------------------------------------------------------- cursor grab

    fn apply_grab(&mut self) {
        let Some(g) = &self.gfx else { return };
        let want = if !self.focused || self.edit.is_some() {
            Grab::Free
        } else if self.engine.capture() {
            Grab::Captured
        } else if self.engine.mode() == Mode::Game && self.engine.keymap().game.confine_cursor {
            Grab::Confined
        } else {
            Grab::Free
        };
        if want == self.grab {
            return;
        }
        match want {
            Grab::Free => {
                let _ = g.window.set_cursor_grab(CursorGrabMode::None);
                g.window.set_cursor_visible(true);
            }
            Grab::Confined => {
                let _ = g.window.set_cursor_grab(CursorGrabMode::Confined);
                g.window.set_cursor_visible(true);
            }
            Grab::Captured => {
                // Locked is not available on Windows; Confined still gives raw mouse deltas there.
                if g.window.set_cursor_grab(CursorGrabMode::Locked).is_err() {
                    let _ = g.window.set_cursor_grab(CursorGrabMode::Confined);
                }
                g.window.set_cursor_visible(false);
            }
        }
        self.grab = want;
    }

    // ------------------------------------------------------- engine plumbing

    fn pump(&mut self, el: &ActiveEventLoop) {
        for o in self.engine.take_out() {
            match o {
                Out::Control(m) => self.session.send(m),
                Out::Mode(m) => {
                    if let Some(g) = &self.gfx {
                        g.window.set_ime_allowed(m != Mode::Game);
                    }
                    self.ime_preedit = false;
                    self.update_title();
                    self.apply_grab();
                    self.redraw();
                }
                Out::Notice(s) => self.notify(&s),
                Out::Paste => {
                    if let Some(t) = self.clipboard.as_mut().and_then(|c| c.get_text().ok()) {
                        if !t.is_empty() {
                            self.session.send(ControlMsg::SetClipboard {
                                seq: 0,
                                paste: true,
                                text: t,
                            });
                        }
                    }
                }
                Out::Cmd(Cmd::ToggleOverlay) => {
                    self.overlay = !self.overlay;
                    self.redraw();
                }
                Out::Cmd(Cmd::ToggleEdit) => self.toggle_edit(),
                Out::Cmd(Cmd::Reload) => self.reload(),
                Out::Cmd(Cmd::Quit) => el.exit(),
            }
        }
    }

    fn schedule(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now();
        let mut next = self.engine.tick(now);
        self.pump(el);
        if let Some((_, until)) = &self.notice {
            if *until <= now {
                self.notice = None;
                self.redraw();
            } else {
                next = Some(next.map_or(*until, |n| n.min(*until)));
            }
        }
        el.set_control_flow(match next {
            Some(t) => ControlFlow::WaitUntil(t),
            None => ControlFlow::Wait,
        });
    }

    // ---------------------------------------------------------- key map file

    fn save_keymap(&mut self, km: &Keymap) -> bool {
        match km
            .to_toml()
            .and_then(|t| std::fs::write(&self.cfg.save_path, t).map_err(Into::into))
        {
            Ok(()) => {
                let name = self
                    .cfg
                    .save_path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.notify(&format!("SAVED {name}"));
                true
            }
            Err(e) => {
                eprintln!("could not save {}: {e:#}", self.cfg.save_path.display());
                self.notify("SAVE FAILED - SEE CONSOLE");
                false
            }
        }
    }

    fn reload(&mut self) {
        if self.edit.is_some() {
            return;
        }
        match std::fs::read_to_string(&self.cfg.save_path) {
            Ok(text) => match Keymap::parse(&text) {
                Ok((km, warnings)) => {
                    for w in &warnings {
                        eprintln!("key map: {w}");
                    }
                    self.engine.replace_keymap(km);
                    self.notify(if warnings.is_empty() {
                        "KEY MAP RELOADED"
                    } else {
                        "RELOADED - WARNINGS IN CONSOLE"
                    });
                }
                Err(e) => {
                    eprintln!("could not reload {}: {e:#}", self.cfg.save_path.display());
                    self.notify("RELOAD FAILED - SEE CONSOLE");
                }
            },
            Err(_) => {
                self.engine.replace_keymap(self.cfg.keymap.clone());
                self.notify("NO SAVED FILE YET - KEY MAP RESET");
            }
        }
        self.redraw();
    }

    // ----------------------------------------------------------------- editor

    fn toggle_edit(&mut self) {
        if let Some(e) = self.edit.take() {
            if e.dirty {
                self.save_keymap(&e.km);
                self.engine.replace_keymap(e.km);
            } else {
                self.notify("EDIT CLOSED");
            }
            self.overlay = !self.engine.keymap().binds.is_empty();
        } else {
            self.engine.release_all();
            self.edit = Some(Edit {
                km: self.engine.keymap().clone(),
                drag: None,
                hover: None,
                selected: None,
                dirty: false,
            });
            self.notify(
                "EDIT: DRAG MARKERS, WHEEL = SIZE, KEY = REBIND/ADD, DEL = REMOVE, F3 = SAVE",
            );
        }
        self.update_title();
        self.apply_grab();
        self.redraw();
    }

    fn edit_cursor(&mut self) {
        let v = self.view();
        let (px, py) = self.cursor_px;
        let Some(e) = &mut self.edit else { return };
        if let Some((b, k)) = e.drag {
            let (fx, fy) = v.from_px(px, py);
            e.km.set_handle(b, k, [fx, fy]);
            e.dirty = true;
        } else {
            e.hover = ui::hit_handle(&e.km, &v, px, py).map(|h| h.0);
        }
        self.redraw();
    }

    fn edit_key(&mut self, name: &str, ctrl: bool) {
        let v = self.view();
        let (px, py) = self.cursor_px;
        let quit_edit_key = self.engine.keymap().hotkeys.edit.clone();
        if name == quit_edit_key || name == "Esc" {
            return self.toggle_edit();
        }
        let Some(e) = &mut self.edit else { return };
        // Keys act on the marker under the pointer; with the pointer over empty
        // space they add a new button there.
        let target = e.hover;
        match name {
            "S" if ctrl => {
                let km = e.km.clone();
                e.dirty = false;
                self.save_keymap(&km);
            }
            "Delete" | "Backspace" => {
                if let Some(b) = target {
                    e.km.remove_bind(b);
                    e.selected = None;
                    e.hover = None;
                    e.dirty = true;
                }
            }
            "Equal" | "NumpadAdd" => {
                if let Some(b) = target {
                    e.dirty |= e.km.adjust_radius(b, 0.01);
                }
            }
            "Minus" | "NumpadSubtract" => {
                if let Some(b) = target {
                    e.dirty |= e.km.adjust_radius(b, -0.01);
                }
            }
            n if !is_modifier(n) || n == "Shift" => {
                let usable = n.chars().count() == 1 || matches!(n, "Space" | "Tab" | "Shift");
                let is_hotkey = e.km.hotkeys.pairs().iter().any(|(_, k)| *k == n);
                if !usable || is_hotkey || android_keycode(n).is_none() && n != "Shift" {
                    return;
                }
                if let Some(b) = target {
                    if e.km.rebind(b, n) {
                        e.dirty = true;
                    }
                } else {
                    let (fx, fy) = v.from_px(px, py);
                    let i = e.km.add_button(n, [fx, fy]);
                    e.selected = Some(i);
                    e.dirty = true;
                }
            }
            _ => {}
        }
        self.redraw();
    }

    // ----------------------------------------------------------------- render

    fn render(&mut self) {
        let Some(g) = &mut self.gfx else { return };
        let size = g.window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return;
        };
        if g.surface.resize(w, h).is_err() {
            return;
        }
        let Ok(mut buf) = g.surface.buffer_mut() else {
            return;
        };
        let (bw, bh) = (size.width as usize, size.height as usize);
        let mut cv = Canvas::new(&mut buf, bw, bh);
        cv.clear(0x000000);

        self.session.frame.pending.store(false, Ordering::Release);
        let view = {
            let f = self.session.frame.frame.lock().unwrap();
            self.frame_dims = (f.w, f.h);
            let view = View::fit(size.width, size.height, f.w, f.h);
            cv.blit_scaled(&f.px, f.w, f.h, &view);
            view
        };
        if self.frame_dims.0 == 0 {
            cv.text_centered(
                f64::from(size.width) / 2.0,
                f64::from(size.height) / 2.0,
                "WAITING FOR THE PICTURE...",
                2,
                ui::WHITE,
                255,
            );
        }

        let editing = self.edit.is_some();
        if self.overlay || editing {
            let km = self
                .edit
                .as_ref()
                .map_or_else(|| self.engine.keymap(), |e| &e.km);
            let st = OverlayState {
                active: (0..km.binds.len())
                    .map(|i| self.engine.is_active(i))
                    .collect(),
                editing,
                hover: self.edit.as_ref().and_then(|e| e.hover),
                selected: self.edit.as_ref().and_then(|e| e.selected),
            };
            ui::draw_overlay(&mut cv, &view, km, &st);
        }

        let tag = if editing {
            "EDIT"
        } else {
            self.engine.mode().label()
        };
        cv.badge(8, 8, tag, 2, if editing { ui::RED } else { ui::GREEN });
        if let Some((s, _)) = &self.notice {
            let x = ((size.width as i32) - Canvas::text_width(s, 2)) / 2;
            cv.badge(x.max(4), size.height as i32 - 40, s, 2, ui::WHITE);
        }
        let _ = buf.present();
    }

    fn on_frame_dims(&mut self) {
        let (w, h) = {
            let f = self.session.frame.frame.lock().unwrap();
            (f.w, f.h)
        };
        if (w, h) == self.frame_dims || w == 0 || h == 0 {
            return;
        }
        let was_landscape = self.frame_dims.0 >= self.frame_dims.1;
        let first = self.frame_dims.0 == 0;
        self.frame_dims = (w, h);
        self.engine
            .set_screen(w.min(65535) as u16, h.min(65535) as u16);
        if let Some(g) = &self.gfx {
            if !first && (w >= h) != was_landscape && g.window.fullscreen().is_none() {
                // The phone rotated: turn the window too.
                let s = g.window.inner_size();
                let _ = g
                    .window
                    .request_inner_size(PhysicalSize::new(s.height, s.width));
            }
        }
    }

    fn cursor_fraction(&self) -> (f64, f64) {
        self.view().from_px(self.cursor_px.0, self.cursor_px.1)
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gfx.is_some() {
            return;
        }
        let (fw, fh) = (
            f64::from(self.session.size.0.max(1)),
            f64::from(self.session.size.1.max(1)),
        );
        let (lw, lh) = {
            let h = self.cfg.window_height.max(240.0);
            if fw >= fh {
                (h * fw / fh, h)
            } else {
                // portrait phones: keep the window about as tall as a landscape one
                (h * 0.85 * fw / fh, h * 0.85)
            }
        };
        let mut attrs = Window::default_attributes()
            .with_title(self.title())
            .with_inner_size(LogicalSize::new(lw, lh))
            .with_min_inner_size(LogicalSize::new(240.0, 140.0));
        if self.cfg.always_on_top {
            attrs = attrs.with_window_level(winit::window::WindowLevel::AlwaysOnTop);
        }
        if self.cfg.fullscreen {
            attrs = attrs.with_fullscreen(Some(Fullscreen::Borderless(None)));
        }
        let window = match el.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                self.fatal = Some(format!("cannot create the window: {e}"));
                el.exit();
                return;
            }
        };
        let surface = softbuffer::Context::new(window.clone())
            .and_then(|ctx| softbuffer::Surface::new(&ctx, window.clone()))
            .map_err(|e| anyhow!("cannot draw into the window: {e}"));
        match surface {
            Ok(surface) => {
                window.set_ime_allowed(self.engine.mode() != Mode::Game);
                self.gfx = Some(Gfx { window, surface });
                self.apply_grab();
                self.redraw();
            }
            Err(e) => {
                self.fatal = Some(format!("{e:#}"));
                el.exit();
            }
        }
    }

    fn user_event(&mut self, el: &ActiveEventLoop, ev: UserEvent) {
        match ev {
            UserEvent::Session(Event::Frame) => {
                self.on_frame_dims();
                self.redraw();
            }
            UserEvent::Session(Event::Clipboard(t)) => {
                if let Some(c) = self.clipboard.as_mut() {
                    if c.set_text(t).is_ok() {
                        self.notify("COPIED FROM PHONE");
                    }
                }
            }
            UserEvent::Session(Event::Disconnected(why)) => {
                eprintln!("{why}");
                self.exit_reason = Some(why.clone());
                self.fatal = Some(why);
                el.exit();
            }
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
        let now = Instant::now();
        match ev {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::RedrawRequested => self.render(),
            WindowEvent::Resized(_) => self.redraw(),
            WindowEvent::Focused(f) => {
                self.focused = f;
                if !f {
                    self.engine.release_all();
                    self.alt_down = false;
                }
                self.apply_grab();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_px = (position.x, position.y);
                if self.edit.is_some() {
                    self.edit_cursor();
                } else {
                    let (fx, fy) = self.cursor_fraction();
                    self.engine.on_cursor(fx, fy, now);
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let pressed = state == ElementState::Pressed;
                if self.edit.is_some() {
                    if button == MouseButton::Left {
                        let v = self.view();
                        let (px, py) = self.cursor_px;
                        if let Some(e) = &mut self.edit {
                            if pressed {
                                let hit = ui::hit_handle(&e.km, &v, px, py);
                                e.drag = hit;
                                e.selected = hit.map(|h| h.0);
                            } else {
                                e.drag = None;
                                e.selected = None;
                            }
                        }
                        if !pressed {
                            self.edit_cursor(); // refresh what is under the pointer
                        }
                        self.redraw();
                    }
                } else if let Some(name) = btn_name(button) {
                    self.engine.on_key(name, pressed, false, None, now);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (dx, dy) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (f64::from(x), f64::from(y)),
                    MouseScrollDelta::PixelDelta(p) => (p.x / 40.0, p.y / 40.0),
                };
                if let Some(e) = &mut self.edit {
                    if let Some(b) = e.selected.or(e.hover) {
                        e.dirty |= e.km.adjust_radius(b, dy.clamp(-3.0, 3.0) * 0.01);
                    }
                    self.redraw();
                } else {
                    self.engine.on_wheel(dx, dy, now);
                }
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => {
                if is_synthetic {
                    return;
                }
                let pressed = event.state == ElementState::Pressed;
                let name = match event.physical_key {
                    PhysicalKey::Code(c) => canon(&format!("{c:?}")),
                    PhysicalKey::Unidentified(_) => {
                        // Software keyboards (Unikey, EVkey...) inject characters without a key code.
                        if pressed && self.edit.is_none() {
                            if let Some(t) = event.text.as_deref() {
                                self.engine.on_text(t);
                            }
                        }
                        self.schedule(el);
                        return;
                    }
                };
                if name == "Alt" {
                    self.alt_down = pressed;
                }
                let ctrl_down = self.engine.is_pressed("Ctrl");
                if pressed && !event.repeat && self.alt_down && name == "Enter" {
                    if let Some(g) = &self.gfx {
                        let fs = g.window.fullscreen().is_some();
                        g.window.set_fullscreen(if fs {
                            None
                        } else {
                            Some(Fullscreen::Borderless(None))
                        });
                    }
                } else if self.edit.is_some() {
                    if name == "Ctrl" {
                        self.engine.on_key("Ctrl", pressed, false, None, now);
                    }
                    if pressed && !event.repeat {
                        self.edit_key(&name, ctrl_down);
                    }
                } else {
                    let text = if self.ime_preedit {
                        None
                    } else {
                        event.text.as_deref()
                    };
                    self.engine.on_key(&name, pressed, event.repeat, text, now);
                }
            }
            WindowEvent::Ime(Ime::Commit(s)) => {
                self.ime_preedit = false;
                if self.edit.is_none() {
                    self.engine.on_text(&s);
                }
            }
            WindowEvent::Ime(Ime::Preedit(s, _)) => self.ime_preedit = !s.is_empty(),
            WindowEvent::Ime(_) => {}
            _ => {}
        }
        self.schedule(el);
    }

    fn device_event(&mut self, el: &ActiveEventLoop, _id: DeviceId, ev: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = ev {
            if self.focused && self.edit.is_none() {
                self.engine.on_raw_motion(delta.0, delta.1, Instant::now());
                self.schedule(el);
            }
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.schedule(el);
    }
}
