//! Canonical key names (shared by the config file and the window layer) and
//! the mapping to Android key codes.
//!
//! The window layer feeds `format!("{:?}", KeyCode)` through [`canon`], and the
//! config loader feeds the user's text through the same function, so both sides
//! always agree. Matching is case-insensitive.

pub fn canon(raw: &str) -> String {
    // A lone space is the Space key; trimming first would turn it into "".
    if !raw.is_empty() && raw.chars().all(|c| c == ' ') {
        return "Space".to_string();
    }
    let s = raw.trim();
    let l = s.to_ascii_lowercase();

    if l.chars().count() == 1 {
        let c = l.chars().next().unwrap();
        if c.is_ascii_alphabetic() {
            return c.to_ascii_uppercase().to_string();
        }
        if c.is_ascii_digit() {
            return l;
        }
        let name = match c {
            '`' | '~' => "Backquote",
            '-' | '_' => "Minus",
            '=' | '+' => "Equal",
            '[' | '{' => "BracketLeft",
            ']' | '}' => "BracketRight",
            '\\' | '|' => "Backslash",
            ';' | ':' => "Semicolon",
            '\'' | '"' => "Quote",
            ',' | '<' => "Comma",
            '.' | '>' => "Period",
            '/' | '?' => "Slash",
            ' ' => "Space",
            _ => return s.to_string(),
        };
        return name.to_string();
    }

    if let Some(rest) = l.strip_prefix("key") {
        if rest.len() == 1 && rest.as_bytes()[0].is_ascii_alphabetic() {
            return rest.to_ascii_uppercase();
        }
    }
    if let Some(rest) = l.strip_prefix("digit") {
        if rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit() {
            return rest.to_string();
        }
    }
    if let Some(n) = l.strip_prefix('f').and_then(|r| r.parse::<u32>().ok()) {
        if (1..=24).contains(&n) {
            return format!("F{n}");
        }
    }

    let name = match l.as_str() {
        "esc" | "escape" => "Esc",
        "return" | "enter" | "numpadenter" => "Enter",
        "space" | "spacebar" => "Space",
        "tab" => "Tab",
        "backspace" => "Backspace",
        "delete" | "del" => "Delete",
        "insert" | "ins" => "Insert",
        "home" => "Home",
        "end" => "End",
        "pageup" | "pgup" => "PageUp",
        "pagedown" | "pgdn" => "PageDown",
        "up" | "arrowup" => "Up",
        "down" | "arrowdown" => "Down",
        "left" | "arrowleft" => "Left",
        "right" | "arrowright" => "Right",
        "shift" | "shiftleft" | "shiftright" | "lshift" | "rshift" => "Shift",
        "ctrl" | "control" | "controlleft" | "controlright" | "lctrl" | "rctrl" => "Ctrl",
        "alt" | "altleft" | "altright" | "lalt" | "ralt" | "altgraph" => "Alt",
        "super" | "meta" | "win" | "superleft" | "superright" => "Super",
        "capslock" | "caps" => "CapsLock",
        "backquote" | "grave" | "tilde" => "Backquote",
        "minus" => "Minus",
        "equal" | "equals" => "Equal",
        "bracketleft" => "BracketLeft",
        "bracketright" => "BracketRight",
        "backslash" => "Backslash",
        "semicolon" => "Semicolon",
        "quote" | "apostrophe" => "Quote",
        "comma" => "Comma",
        "period" | "dot" => "Period",
        "slash" => "Slash",
        "mouseleft" | "mouse1" | "lmb" | "leftclick" => "MouseLeft",
        "mouseright" | "mouse2" | "rmb" | "rightclick" => "MouseRight",
        "mousemiddle" | "mouse3" | "mmb" | "middleclick" => "MouseMiddle",
        "mouseback" | "mouse4" => "MouseBack",
        "mouseforward" | "mouse5" => "MouseForward",
        "wheelup" | "scrollup" => "WheelUp",
        "wheeldown" | "scrolldown" => "WheelDown",
        "volumeup" => "VolumeUp",
        "volumedown" => "VolumeDown",
        "volumemute" => "VolumeMute",
        "mediaplaypause" => "MediaPlayPause",
        "mediastop" => "MediaStop",
        "medianexttrack" | "mediatracknext" => "MediaTrackNext",
        "mediaprevioustrack" | "mediatrackprevious" => "MediaTrackPrevious",
        "numpad0" | "numpad1" | "numpad2" | "numpad3" | "numpad4" | "numpad5" | "numpad6"
        | "numpad7" | "numpad8" | "numpad9" => {
            return format!("Numpad{}", &l[6..]);
        }
        "numpadadd" => "NumpadAdd",
        "numpadsubtract" => "NumpadSubtract",
        "numpadmultiply" => "NumpadMultiply",
        "numpaddivide" => "NumpadDivide",
        "numpaddecimal" => "NumpadDecimal",
        "none" | "" => "none",
        _ => {
            // Unknown name: keep it recognisable but deterministic.
            let mut cs = l.chars();
            let first = cs.next().map(|c| c.to_ascii_uppercase()).unwrap_or(' ');
            return format!("{first}{}", cs.as_str());
        }
    };
    name.to_string()
}

pub fn is_modifier(name: &str) -> bool {
    matches!(name, "Shift" | "Ctrl" | "Alt" | "Super" | "CapsLock")
}

/// Android key code for a canonical key name.
pub fn android_keycode(name: &str) -> Option<u32> {
    let b = name.as_bytes();
    if b.len() == 1 {
        match b[0] {
            c @ b'A'..=b'Z' => return Some(29 + (c - b'A') as u32),
            c @ b'0'..=b'9' => return Some(7 + (c - b'0') as u32),
            _ => {}
        }
    }
    if let Some(n) = name.strip_prefix('F').and_then(|r| r.parse::<u32>().ok()) {
        if (1..=12).contains(&n) {
            return Some(131 + n - 1);
        }
    }
    if let Some(d) = name
        .strip_prefix("Numpad")
        .and_then(|r| r.parse::<u32>().ok())
    {
        if d <= 9 {
            return Some(144 + d);
        }
    }
    Some(match name {
        "Enter" => 66,
        "Space" => 62,
        "Tab" => 61,
        "Backspace" => 67,
        "Delete" => 112,
        "Esc" => 4,
        "Up" => 19,
        "Down" => 20,
        "Left" => 21,
        "Right" => 22,
        "Home" => 122,
        "End" => 123,
        "PageUp" => 92,
        "PageDown" => 93,
        "Insert" => 124,
        "Comma" => 55,
        "Period" => 56,
        "Minus" => 69,
        "Equal" => 70,
        "BracketLeft" => 71,
        "BracketRight" => 72,
        "Backslash" => 73,
        "Semicolon" => 74,
        "Quote" => 75,
        "Slash" => 76,
        "Backquote" => 68,
        "VolumeUp" => 24,
        "VolumeDown" => 25,
        "VolumeMute" => 164,
        "MediaPlayPause" => 85,
        "MediaStop" => 86,
        "MediaTrackNext" => 87,
        "MediaTrackPrevious" => 88,
        _ => return None,
    })
}

/// Keys that are always sent as Android key events (never as typed text).
pub fn is_special_key(name: &str) -> bool {
    matches!(
        name,
        "Enter"
            | "Backspace"
            | "Delete"
            | "Tab"
            | "Esc"
            | "Up"
            | "Down"
            | "Left"
            | "Right"
            | "Home"
            | "End"
            | "PageUp"
            | "PageDown"
            | "Insert"
            | "VolumeUp"
            | "VolumeDown"
            | "VolumeMute"
            | "MediaPlayPause"
            | "MediaStop"
            | "MediaTrackNext"
            | "MediaTrackPrevious"
    )
}

/// Symbolic or numeric Android key code, as written in `android_key` bindings.
pub fn android_code_by_name(s: &str) -> Option<u32> {
    let u = s.trim().to_ascii_uppercase().replace(' ', "_");
    let u = u.strip_prefix("KEYCODE_").unwrap_or(&u).to_string();
    if let Ok(n) = u.parse::<u32>() {
        return Some(n);
    }
    Some(match u.as_str() {
        "HOME" => 3,
        "BACK" => 4,
        "CALL" => 5,
        "ENDCALL" => 6,
        "DPAD_UP" => 19,
        "DPAD_DOWN" => 20,
        "DPAD_LEFT" => 21,
        "DPAD_RIGHT" => 22,
        "DPAD_CENTER" => 23,
        "VOLUME_UP" => 24,
        "VOLUME_DOWN" => 25,
        "POWER" => 26,
        "CAMERA" => 27,
        "TAB" => 61,
        "SPACE" => 62,
        "ENTER" => 66,
        "DEL" | "BACKSPACE" => 67,
        "MENU" => 82,
        "SEARCH" => 84,
        "MEDIA_PLAY_PAUSE" => 85,
        "MEDIA_STOP" => 86,
        "MEDIA_NEXT" => 87,
        "MEDIA_PREVIOUS" => 88,
        "ESCAPE" => 111,
        "APP_SWITCH" | "RECENTS" => 187,
        "MUTE" | "VOLUME_MUTE" => 164,
        "WAKEUP" => 224,
        "SLEEP" => 223,
        "BRIGHTNESS_DOWN" => 220,
        "BRIGHTNESS_UP" => 221,
        _ => return None,
    })
}

/// Short text shown on the on-screen markers (the built-in font has A-Z, 0-9).
pub fn short_label(name: &str) -> String {
    match name {
        "MouseLeft" => "LMB".into(),
        "MouseRight" => "RMB".into(),
        "MouseMiddle" => "MMB".into(),
        "MouseBack" => "M4".into(),
        "MouseForward" => "M5".into(),
        "WheelUp" => "WUP".into(),
        "WheelDown" => "WDN".into(),
        "Space" => "SPC".into(),
        "Shift" => "SFT".into(),
        "Ctrl" => "CTL".into(),
        "Alt" => "ALT".into(),
        "Enter" => "ENT".into(),
        "Backspace" => "BSP".into(),
        "Up" => "UP".into(),
        "Down" => "DWN".into(),
        "Left" => "LFT".into(),
        "Right" => "RGT".into(),
        "Backquote" => "TLD".into(),
        "Tab" => "TAB".into(),
        "Esc" => "ESC".into(),
        other => other
            .chars()
            .take(3)
            .collect::<String>()
            .to_ascii_uppercase(),
    }
}

/// Names accepted in config files, for `--list-keys`.
pub const KEY_HELP: &str = "\
Letters       A .. Z                 Digits       0 .. 9
Function      F1 .. F12              Arrows       Up Down Left Right
Editing       Enter Esc Tab Space Backspace Delete Insert Home End PageUp PageDown
Modifiers     Shift Ctrl Alt         (left and right are treated the same)
Punctuation   Minus Equal BracketLeft BracketRight Backslash Semicolon Quote
              Comma Period Slash Backquote
Numpad        Numpad0 .. Numpad9 NumpadAdd NumpadSubtract NumpadMultiply NumpadDivide
Mouse         MouseLeft MouseRight MouseMiddle MouseBack MouseForward
Wheel         WheelUp WheelDown
Media         VolumeUp VolumeDown VolumeMute MediaPlayPause MediaTrackNext MediaTrackPrevious
Android keys  BACK HOME APP_SWITCH POWER MENU VOLUME_UP VOLUME_DOWN ENTER ESCAPE ...
              (for `android_key` bindings; a plain number is also accepted)";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn winit_and_config_names_agree() {
        assert_eq!(canon("KeyW"), "W");
        assert_eq!(canon("w"), "W");
        assert_eq!(canon("Digit1"), "1");
        assert_eq!(canon("1"), "1");
        assert_eq!(canon("ArrowUp"), "Up");
        assert_eq!(canon("up"), "Up");
        assert_eq!(canon("ShiftLeft"), "Shift");
        assert_eq!(canon("ShiftRight"), "Shift");
        assert_eq!(canon("ControlLeft"), "Ctrl");
        assert_eq!(canon("Escape"), "Esc");
        assert_eq!(canon("space"), "Space");
        assert_eq!(canon(" "), "Space");
        assert_eq!(canon("F5"), "F5");
        assert_eq!(canon("f12"), "F12");
        assert_eq!(canon("Numpad7"), "Numpad7");
        assert_eq!(canon("BracketLeft"), canon("bracketleft"));
        assert_eq!(canon("mouse1"), "MouseLeft");
        assert_eq!(canon("MouseMiddle"), "MouseMiddle");
        assert_eq!(canon("none"), "none");
        // unknown names stay deterministic
        assert_eq!(canon("PrintScreen"), canon("printscreen"));
    }

    #[test]
    fn android_codes() {
        assert_eq!(android_keycode("A"), Some(29));
        assert_eq!(android_keycode("Z"), Some(54));
        assert_eq!(android_keycode("0"), Some(7));
        assert_eq!(android_keycode("9"), Some(16));
        assert_eq!(android_keycode("F1"), Some(131));
        assert_eq!(android_keycode("Enter"), Some(66));
        assert_eq!(android_keycode("MouseLeft"), None);
        assert_eq!(android_code_by_name("back"), Some(4));
        assert_eq!(android_code_by_name("KEYCODE_APP_SWITCH"), Some(187));
        assert_eq!(android_code_by_name("187"), Some(187));
        assert_eq!(android_code_by_name("nonsense"), None);
    }

    #[test]
    fn labels_fit_the_font() {
        for k in [
            "W",
            "Space",
            "MouseLeft",
            "Shift",
            "Q",
            "1",
            "F5",
            "Numpad1",
        ] {
            assert!(short_label(k).chars().all(|c| c.is_ascii_alphanumeric()));
        }
    }
}
