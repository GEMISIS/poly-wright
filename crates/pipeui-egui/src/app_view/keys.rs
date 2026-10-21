//! Keys for the app: each `egui::Key` as its W3C UI Events `code`, the
//! modifiers held, and the shortcuts PolyWright keeps for itself.

use egui::{Key, KeyboardShortcut, Modifiers};
use pipeui_core::wellknown::KeyMod;

/// `key`'s W3C UI Events `code`: the physical key, as on a US keyboard.
/// Keys egui only knows by what they type (`:`, `|`, `?`, `!`, `{`, `}`,
/// `+`) name the key that types them there.
pub(crate) fn code(key: Key) -> &'static str {
    match key {
        Key::ArrowDown => "ArrowDown",
        Key::ArrowLeft => "ArrowLeft",
        Key::ArrowRight => "ArrowRight",
        Key::ArrowUp => "ArrowUp",
        Key::Escape => "Escape",
        Key::Tab => "Tab",
        Key::Backspace => "Backspace",
        Key::Enter => "Enter",
        Key::Space => "Space",
        Key::Insert => "Insert",
        Key::Delete => "Delete",
        Key::Home => "Home",
        Key::End => "End",
        Key::PageUp => "PageUp",
        Key::PageDown => "PageDown",
        Key::Copy => "Copy",
        Key::Cut => "Cut",
        Key::Paste => "Paste",
        Key::Colon | Key::Semicolon => "Semicolon",
        Key::Comma => "Comma",
        Key::Backslash | Key::Pipe => "Backslash",
        Key::Slash | Key::Questionmark => "Slash",
        Key::Exclamationmark | Key::Num1 => "Digit1",
        Key::OpenBracket | Key::OpenCurlyBracket => "BracketLeft",
        Key::CloseBracket | Key::CloseCurlyBracket => "BracketRight",
        Key::Backtick => "Backquote",
        Key::Minus => "Minus",
        Key::Period => "Period",
        Key::Plus | Key::Equals => "Equal",
        Key::Quote => "Quote",
        Key::Num0 => "Digit0",
        Key::Num2 => "Digit2",
        Key::Num3 => "Digit3",
        Key::Num4 => "Digit4",
        Key::Num5 => "Digit5",
        Key::Num6 => "Digit6",
        Key::Num7 => "Digit7",
        Key::Num8 => "Digit8",
        Key::Num9 => "Digit9",
        Key::A => "KeyA",
        Key::B => "KeyB",
        Key::C => "KeyC",
        Key::D => "KeyD",
        Key::E => "KeyE",
        Key::F => "KeyF",
        Key::G => "KeyG",
        Key::H => "KeyH",
        Key::I => "KeyI",
        Key::J => "KeyJ",
        Key::K => "KeyK",
        Key::L => "KeyL",
        Key::M => "KeyM",
        Key::N => "KeyN",
        Key::O => "KeyO",
        Key::P => "KeyP",
        Key::Q => "KeyQ",
        Key::R => "KeyR",
        Key::S => "KeyS",
        Key::T => "KeyT",
        Key::U => "KeyU",
        Key::V => "KeyV",
        Key::W => "KeyW",
        Key::X => "KeyX",
        Key::Y => "KeyY",
        Key::Z => "KeyZ",
        Key::F1 => "F1",
        Key::F2 => "F2",
        Key::F3 => "F3",
        Key::F4 => "F4",
        Key::F5 => "F5",
        Key::F6 => "F6",
        Key::F7 => "F7",
        Key::F8 => "F8",
        Key::F9 => "F9",
        Key::F10 => "F10",
        Key::F11 => "F11",
        Key::F12 => "F12",
        Key::F13 => "F13",
        Key::F14 => "F14",
        Key::F15 => "F15",
        Key::F16 => "F16",
        Key::F17 => "F17",
        Key::F18 => "F18",
        Key::F19 => "F19",
        Key::F20 => "F20",
        Key::F21 => "F21",
        Key::F22 => "F22",
        Key::F23 => "F23",
        Key::F24 => "F24",
        Key::F25 => "F25",
        Key::F26 => "F26",
        Key::F27 => "F27",
        Key::F28 => "F28",
        Key::F29 => "F29",
        Key::F30 => "F30",
        Key::F31 => "F31",
        Key::F32 => "F32",
        Key::F33 => "F33",
        Key::F34 => "F34",
        Key::F35 => "F35",
        Key::BrowserBack => "BrowserBack",
        Key::BrowserForward => "BrowserForward",
        Key::BrowserRefresh => "BrowserRefresh",
        Key::BrowserSearch => "BrowserSearch",
        Key::BrowserHome => "BrowserHome",
        Key::BrowserFavorites => "BrowserFavorites",
        Key::BrowserStop => "BrowserStop",
        Key::MediaPlayPause => "MediaPlayPause",
        Key::MediaTrackNext => "MediaTrackNext",
        Key::MediaTrackPrevious => "MediaTrackPrevious",
        Key::MediaStop => "MediaStop",
        Key::AudioVolumeMute => "AudioVolumeMute",
        Key::AudioVolumeDown => "AudioVolumeDown",
        Key::AudioVolumeUp => "AudioVolumeUp",
        Key::LaunchMail => "LaunchMail",
        Key::LaunchApp1 => "LaunchApp1",
        Key::LaunchApp2 => "LaunchApp2",
        Key::ShiftLeft => "ShiftLeft",
        Key::ShiftRight => "ShiftRight",
        Key::ControlLeft => "ControlLeft",
        Key::ControlRight => "ControlRight",
        Key::AltLeft => "AltLeft",
        Key::AltRight => "AltRight",
        Key::SuperLeft => "MetaLeft",
        Key::SuperRight => "MetaRight",
        Key::IntlBackslash => "IntlBackslash",
        Key::CapsLock => "CapsLock",
        Key::NumLock => "NumLock",
        Key::ScrollLock => "ScrollLock",
        Key::PrintScreen => "PrintScreen",
        Key::Pause => "Pause",
        Key::Menu => "ContextMenu",
        Key::Fn => "Fn",
        Key::Eject => "Eject",
        Key::Help => "Help",
        Key::Power => "Power",
        Key::Sleep => "Sleep",
        Key::Clear => "NumpadClear",
    }
}

/// The modifiers in `held`, in the protocol's order.
pub(crate) fn mods(held: Modifiers) -> Vec<KeyMod> {
    let all = [
        (held.shift, KeyMod::Shift),
        (held.ctrl, KeyMod::Ctrl),
        (held.alt, KeyMod::Alt),
        (held.mac_cmd, KeyMod::Meta),
    ];
    all.into_iter()
        .filter_map(|(on, name)| on.then_some(name))
        .collect()
}

/// Whether `key` (or its physical key) with `held` is one of `reserved`'s
/// shortcuts, which stay PolyWright's while a view has focus.
pub(crate) fn is_reserved(
    reserved: &[KeyboardShortcut],
    key: Key,
    physical: Option<Key>,
    held: Modifiers,
) -> bool {
    reserved.iter().any(|shortcut| {
        (shortcut.logical_key == key || physical == Some(shortcut.logical_key))
            && held.matches_logically(shortcut.modifiers)
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::frame::RESERVED;

    /// The keys egui only names by what they type, and the key they share
    /// a code with.
    const SHARED: [(Key, Key); 8] = [
        (Key::Colon, Key::Semicolon),
        (Key::Pipe, Key::Backslash),
        (Key::Questionmark, Key::Slash),
        (Key::Exclamationmark, Key::Num1),
        (Key::OpenCurlyBracket, Key::OpenBracket),
        (Key::CloseCurlyBracket, Key::CloseBracket),
        (Key::Plus, Key::Equals),
        (Key::Equals, Key::Plus),
    ];

    #[test]
    fn every_egui_key_has_a_w3c_code() {
        let mut by_code: BTreeMap<&str, Vec<Key>> = BTreeMap::new();
        for key in Key::ALL {
            let code = code(*key);
            assert!(!code.is_empty() && code.chars().all(|c| c.is_ascii_alphanumeric()));
            assert!(code.starts_with(|c: char| c.is_ascii_uppercase()), "{code}");
            by_code.entry(code).or_default().push(*key);
        }
        for (code, keys) in by_code {
            if let [first, second] = keys.as_slice() {
                let shared =
                    SHARED.contains(&(*first, *second)) || SHARED.contains(&(*second, *first));
                assert!(shared, "{code}: {keys:?}");
            } else {
                assert_eq!(keys.len(), 1, "{code}: {keys:?}");
            }
        }
        let table = [
            (Key::W, "KeyW"),
            (Key::ArrowLeft, "ArrowLeft"),
            (Key::Space, "Space"),
            (Key::Escape, "Escape"),
            (Key::Num0, "Digit0"),
            (Key::Backtick, "Backquote"),
            (Key::OpenBracket, "BracketLeft"),
            (Key::Quote, "Quote"),
            (Key::SuperLeft, "MetaLeft"),
            (Key::Menu, "ContextMenu"),
            (Key::F12, "F12"),
        ];
        for (key, want) in table {
            assert_eq!(code(key), want);
        }
    }

    #[test]
    fn modifiers_and_reserved_shortcuts() {
        assert_eq!(mods(Modifiers::NONE), vec![]);
        let all = Modifiers {
            alt: true,
            ctrl: true,
            shift: true,
            mac_cmd: true,
            command: true,
        };
        assert_eq!(
            mods(all),
            vec![KeyMod::Shift, KeyMod::Ctrl, KeyMod::Alt, KeyMod::Meta]
        );
        let command = Modifiers::COMMAND;
        assert!(is_reserved(&RESERVED, Key::W, None, command));
        assert!(is_reserved(&RESERVED, Key::Q, Some(Key::Q), command));
        assert!(is_reserved(&RESERVED, Key::Comma, None, command));
        assert!(is_reserved(&RESERVED, Key::Z, Some(Key::W), command));
        assert!(is_reserved(&RESERVED, Key::Tab, None, Modifiers::NONE));
        assert!(is_reserved(&RESERVED, Key::Tab, None, Modifiers::SHIFT));
        assert!(!is_reserved(&RESERVED, Key::W, None, Modifiers::NONE));
        assert!(!is_reserved(&RESERVED, Key::Tab, None, Modifiers::CTRL));
        assert!(!is_reserved(&[], Key::W, None, command));
    }
}
