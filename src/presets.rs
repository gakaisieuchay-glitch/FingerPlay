//! Built-in key maps.

use crate::config::Keymap;
use anyhow::{anyhow, Result};

pub const PRESETS: &[(&str, &str, &str)] = &[
    (
        "touch",
        "Mouse = finger, keyboard types. YouTube, browsers, chat apps",
        include_str!("../presets/touch.toml"),
    ),
    (
        "moba",
        "Lien Quan Mobile / Arena of Valor / Mobile Legends",
        include_str!("../presets/moba.toml"),
    ),
    (
        "minecraft",
        "Minecraft Bedrock (Android)",
        include_str!("../presets/minecraft.toml"),
    ),
    (
        "fps",
        "Free Fire / PUBG Mobile / CoD Mobile style shooters",
        include_str!("../presets/fps.toml"),
    ),
];

pub fn names() -> Vec<&'static str> {
    PRESETS.iter().map(|p| p.0).collect()
}

/// Official name of a preset, accepting a few friendly aliases.
pub fn canonical(name: &str) -> Result<&'static str> {
    let n = name.to_ascii_lowercase();
    let n = match n.as_str() {
        "lienquan" | "lien-quan" | "aov" | "mlbb" | "mobile-legends" => "moba",
        "mc" | "mcpe" => "minecraft",
        "shooter" | "pubg" | "freefire" | "free-fire" | "codm" => "fps",
        "default" | "none" | "browse" | "youtube" => "touch",
        other => other,
    };
    PRESETS
        .iter()
        .find(|p| p.0 == n)
        .map(|p| p.0)
        .ok_or_else(|| anyhow!("unknown preset `{name}`. Available: {}", names().join(", ")))
}

pub fn text(name: &str) -> Result<&'static str> {
    let c = canonical(name)?;
    Ok(PRESETS
        .iter()
        .find(|p| p.0 == c)
        .map(|p| p.2)
        .expect("canonical name exists"))
}

pub fn load(name: &str) -> Result<Keymap> {
    let (km, warnings) = Keymap::parse(text(name)?)?;
    debug_assert!(warnings.is_empty(), "{name}: {warnings:?}");
    Ok(km)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Bind;
    use std::collections::HashSet;

    #[test]
    fn every_preset_parses_without_warnings_and_round_trips() {
        for (name, _, text) in PRESETS {
            let (km, w) = Keymap::parse(text).unwrap_or_else(|e| panic!("{name}: {e:#}"));
            assert!(w.is_empty(), "{name}: {w:?}");
            assert_eq!(km.name, *name);
            let again = km.to_toml().unwrap();
            let (km2, w2) = Keymap::parse(&again).unwrap();
            assert!(w2.is_empty(), "{name} after save: {w2:?}");
            assert_eq!(km2.binds.len(), km.binds.len(), "{name}");
        }
    }

    #[test]
    fn presets_have_no_clashing_keys() {
        for (name, _, text) in PRESETS {
            let (km, _) = Keymap::parse(text).unwrap();
            let hot: HashSet<&str> = km
                .hotkeys
                .pairs()
                .into_iter()
                .map(|(_, k)| k)
                .filter(|k| *k != "none")
                .collect();
            let mut seen: HashSet<String> = HashSet::new();
            for b in &km.binds {
                let keys: Vec<&String> = match b {
                    Bind::Button { key, .. }
                    | Bind::Aim { key, .. }
                    | Bind::Swipe { key, .. }
                    | Bind::Chat { key, .. }
                    | Bind::AndroidKey { key, .. } => vec![key],
                    Bind::Joystick {
                        up,
                        down,
                        left,
                        right,
                        ..
                    } => vec![up, down, left, right],
                    Bind::Look { hold_key, .. } => hold_key.iter().collect(),
                };
                for k in keys {
                    assert!(!hot.contains(k.as_str()), "{name}: `{k}` is also a hotkey");
                    // MouseLeft is intentionally shared by the look binding's hold_key and a button
                    if !matches!(b, Bind::Look { .. }) {
                        assert!(seen.insert(k.clone()), "{name}: key `{k}` is bound twice");
                    }
                }
            }
        }
    }

    #[test]
    fn names_and_aliases() {
        assert_eq!(names(), vec!["touch", "moba", "minecraft", "fps"]);
        assert!(text("LienQuan").is_ok());
        assert!(text("pubg").is_ok());
        assert!(text("nope").unwrap_err().to_string().contains("Available"));
        assert!(load("moba").unwrap().binds.len() > 8);
    }
}
