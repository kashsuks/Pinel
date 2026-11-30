//! Key chords for `pinel.keymap` and the user keymap the keyboard
//! subscription checks before the built-in shortcuts.

use std::sync::RwLock;

use iced::keyboard::{key::Named, Key, Modifiers};
use once_cell::sync::Lazy;

/// A key plus the modifiers held with it, e.g. `cmd+shift+t`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeyChord {
    /// Lowercase character (`"t"`, `"/"`) or named key (`"f5"`, `"enter"`).
    pub key: String,
    /// Cmd / Super / Windows key.
    pub logo: bool,
    /// Control.
    pub ctrl: bool,
    /// Alt / Option.
    pub alt: bool,
    /// Shift.
    pub shift: bool,
}

/// Named keys a chord can use, besides single characters.
const NAMED_KEYS: &[(&str, Named)] = &[
    ("enter", Named::Enter),
    ("escape", Named::Escape),
    ("tab", Named::Tab),
    ("space", Named::Space),
    ("backspace", Named::Backspace),
    ("delete", Named::Delete),
    ("up", Named::ArrowUp),
    ("down", Named::ArrowDown),
    ("left", Named::ArrowLeft),
    ("right", Named::ArrowRight),
    ("home", Named::Home),
    ("end", Named::End),
    ("pageup", Named::PageUp),
    ("pagedown", Named::PageDown),
    ("f1", Named::F1),
    ("f2", Named::F2),
    ("f3", Named::F3),
    ("f4", Named::F4),
    ("f5", Named::F5),
    ("f6", Named::F6),
    ("f7", Named::F7),
    ("f8", Named::F8),
    ("f9", Named::F9),
    ("f10", Named::F10),
    ("f11", Named::F11),
    ("f12", Named::F12),
];

impl KeyChord {
    /// Parses `"cmd+shift+t"`, `"ctrl+alt+l"`, `"f5"` and so on. Modifiers:
    /// `cmd`/`super`, `ctrl`, `alt`/`option`, `shift`, and `mod`, which means
    /// Cmd on macOS and Ctrl elsewhere.
    ///
    /// A chord needs cmd, ctrl or alt, or must be an F key, so a binding can't
    /// swallow normal typing.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut chord = KeyChord {
            key: String::new(),
            logo: false,
            ctrl: false,
            alt: false,
            shift: false,
        };
        let parts: Vec<String> = text.split('+').map(|p| p.trim().to_lowercase()).collect();
        let Some((key, modifiers)) = parts.split_last() else {
            return Err(format!("empty key chord \"{text}\""));
        };
        for modifier in modifiers {
            match modifier.as_str() {
                "cmd" | "command" | "super" | "logo" => chord.logo = true,
                "ctrl" | "control" => chord.ctrl = true,
                "alt" | "option" | "opt" => chord.alt = true,
                "shift" => chord.shift = true,
                "mod" | "primary" => {
                    if cfg!(target_os = "macos") {
                        chord.logo = true;
                    } else {
                        chord.ctrl = true;
                    }
                },
                other => return Err(format!("unknown modifier \"{other}\" in \"{text}\"")),
            }
        }

        let is_named = NAMED_KEYS.iter().any(|(name, _)| name == key);
        if key.is_empty() || (!is_named && key.chars().count() != 1) {
            return Err(format!("unknown key \"{key}\" in \"{text}\""));
        }
        chord.key = key.clone();

        let is_function_key = key.starts_with('f') && key.len() > 1 && is_named;
        if !(chord.logo || chord.ctrl || chord.alt || is_function_key) {
            return Err(format!(
                "\"{text}\" needs cmd, ctrl or alt (or an F key) so it doesn't block typing"
            ));
        }
        Ok(chord)
    }

    /// The chord for a key press, if the key is one chords can name.
    pub fn from_event(key: &Key, modifiers: Modifiers) -> Option<Self> {
        let key = match key {
            Key::Character(c) => c.as_str().to_lowercase(),
            Key::Named(named) => NAMED_KEYS
                .iter()
                .find(|(_, n)| n == named)
                .map(|(name, _)| (*name).to_string())?,
            Key::Unidentified => return None,
        };
        Some(KeyChord {
            key,
            logo: modifiers.logo(),
            ctrl: modifiers.control(),
            alt: modifiers.alt(),
            shift: modifiers.shift(),
        })
    }
}

/// What the user keymap says about a key press.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeymapLookup {
    /// Bound by `init.lua`; run binding `index`.
    Bound(usize),
    /// Built-in shortcut removed with `pinel.keymap.del`; do nothing.
    Disabled,
    /// Not mentioned; use the built-in shortcut, if any.
    Unbound,
}

/// The keymap `init.lua` set up, as the keyboard subscription sees it.
#[derive(Debug, Clone, Default)]
pub struct UserKeymap {
    /// Chord and binding index in the script runtime.
    pub bindings: Vec<(KeyChord, usize)>,
    /// Chords whose built-in shortcut was removed.
    pub disabled: Vec<KeyChord>,
}

impl UserKeymap {
    /// Looks up a key press.
    pub fn lookup(&self, key: &Key, modifiers: Modifiers) -> KeymapLookup {
        let Some(chord) = KeyChord::from_event(key, modifiers) else {
            return KeymapLookup::Unbound;
        };
        // Later bindings for the same chord win, like setting it twice.
        if let Some((_, index)) = self.bindings.iter().rev().find(|(c, _)| *c == chord) {
            return KeymapLookup::Bound(*index);
        }
        if self.disabled.contains(&chord) {
            return KeymapLookup::Disabled;
        }
        KeymapLookup::Unbound
    }
}

static USER_KEYMAP: Lazy<RwLock<UserKeymap>> = Lazy::new(|| RwLock::new(UserKeymap::default()));

/// Replaces the user keymap, e.g. after `init.lua` ran or was reloaded.
pub fn publish(keymap: UserKeymap) {
    *USER_KEYMAP.write().unwrap_or_else(|e| e.into_inner()) = keymap;
}

/// Looks a key press up in the published user keymap.
pub fn lookup(key: &Key, modifiers: Modifiers) -> KeymapLookup {
    USER_KEYMAP.read().unwrap_or_else(|e| e.into_inner()).lookup(key, modifiers)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(text: &str) -> Result<KeyChord, String> {
        KeyChord::parse(text)
    }

    #[test]
    fn test_parse_modifiers_and_key() -> Result<(), String> {
        let c = chord("Cmd+Shift+T")?;
        assert_eq!(c.key, "t");
        assert!(c.logo && c.shift && !c.ctrl && !c.alt);
        let c = chord("ctrl + alt + l")?;
        assert!(c.ctrl && c.alt && !c.logo);
        assert_eq!(chord("option+/")?.key, "/");
        Ok(())
    }

    #[test]
    fn test_parse_named_and_function_keys() -> Result<(), String> {
        assert_eq!(chord("f5")?.key, "f5");
        assert_eq!(chord("ctrl+enter")?.key, "enter");
        assert_eq!(chord("alt+pagedown")?.key, "pagedown");
        Ok(())
    }

    #[test]
    fn test_parse_mod_is_platform_primary() -> Result<(), String> {
        let c = chord("mod+k")?;
        if cfg!(target_os = "macos") {
            assert!(c.logo && !c.ctrl);
        } else {
            assert!(c.ctrl && !c.logo);
        }
        Ok(())
    }

    #[test]
    fn test_parse_rejects_bindings_that_block_typing() {
        assert!(KeyChord::parse("j").is_err());
        assert!(KeyChord::parse("shift+j").is_err());
        assert!(KeyChord::parse("enter").is_err());
    }

    #[test]
    fn test_parse_rejects_unknown_parts() {
        assert!(KeyChord::parse("hyper+k").is_err());
        assert!(KeyChord::parse("ctrl+banana").is_err());
        assert!(KeyChord::parse("ctrl+").is_err());
        assert!(KeyChord::parse("").is_err());
    }

    #[test]
    fn test_from_event_lowercases_shifted_characters() -> Result<(), String> {
        let c = KeyChord::from_event(
            &Key::Character("T".into()),
            Modifiers::LOGO | Modifiers::SHIFT,
        );
        assert_eq!(c, Some(chord("cmd+shift+t")?));
        Ok(())
    }

    #[test]
    fn test_lookup_bound_disabled_unbound() -> Result<(), String> {
        let keymap = UserKeymap {
            bindings: vec![(chord("ctrl+k")?, 0), (chord("ctrl+k")?, 3)],
            disabled: vec![chord("cmd+w")?, chord("ctrl+k")?],
        };
        let k = Key::Character("k".into());
        assert_eq!(keymap.lookup(&k, Modifiers::CTRL), KeymapLookup::Bound(3));
        assert_eq!(
            keymap.lookup(&Key::Character("w".into()), Modifiers::LOGO),
            KeymapLookup::Disabled
        );
        assert_eq!(keymap.lookup(&k, Modifiers::ALT), KeymapLookup::Unbound);
        assert_eq!(
            keymap.lookup(&Key::Named(Named::F5), Modifiers::empty()),
            KeymapLookup::Unbound
        );
        Ok(())
    }
}
