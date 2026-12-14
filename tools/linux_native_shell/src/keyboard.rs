//! Native navigation keysyms are distinct from text and IME events.
use crate::Result;
use pixelui::{input::Key, scene::FocusDirection};
use std::{
    ffi::{c_char, c_int, c_uint, c_void},
    fs::File,
    os::{fd::OwnedFd, unix::fs::FileExt},
    ptr::NonNull,
};

pub fn navigation(symbol: u32, shift: bool) -> Option<Key> {
    Some(match symbol {
        0xff09 | 0xfe20 => Key::Tab(if shift || symbol == 0xfe20 {
            FocusDirection::Backward
        } else {
            FocusDirection::Forward
        }),
        0xff0d | 0xff8d => Key::Enter,
        0xff1b => Key::Escape,
        0xffbe => Key::Help,
        0xff67 => Key::Context,
        0xffc7 if shift => Key::Context,
        0xff08 => Key::Backspace,
        0xffff | 0xff9f => Key::Delete,
        0xff51 | 0xff96 => Key::Left,
        0xff52 | 0xff97 => Key::Up,
        0xff53 | 0xff98 => Key::Right,
        0xff54 | 0xff99 => Key::Down,
        0x2b | 0x3d | 0xffab => Key::ZoomIn,
        0x2d | 0xffad => Key::ZoomOut,
        0x20 => Key::Space,
        _ => return None,
    })
}

#[cfg(feature = "widget-probe")]
pub(super) fn line_edge(symbol: u32) -> Option<bool> {
    match symbol {
        0xff50 | 0xff95 => Some(false), // Home, KP_Home
        0xff57 | 0xff9c => Some(true),  // End, KP_End
        _ => None,
    }
}

#[cfg(feature = "widget-probe")]
pub(super) fn printable(symbol: u32) -> Option<char> {
    // SAFETY: xkb_keysym_to_utf32 accepts any keysym and returns a Unicode scalar or zero.
    char::from_u32(unsafe { xkb_keysym_to_utf32(symbol) }).filter(|ch| !ch.is_control())
}

pub(super) enum KeyBinding {
    Input(Key, Option<bool>),
    #[cfg(feature = "widget-probe")]
    LineEdge {
        end: bool,
        extend: bool,
    },
}

#[link(name = "libxkbcommon.so.0", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    fn xkb_context_new(flags: c_uint) -> *mut c_void;
    fn xkb_context_unref(context: *mut c_void);
    fn xkb_keymap_new_from_buffer(
        context: *mut c_void,
        bytes: *const c_char,
        len: usize,
        format: c_uint,
        flags: c_uint,
    ) -> *mut c_void;
    fn xkb_keymap_unref(keymap: *mut c_void);
    fn xkb_state_new(keymap: *mut c_void) -> *mut c_void;
    fn xkb_state_unref(state: *mut c_void);
    fn xkb_state_update_mask(
        state: *mut c_void,
        depressed: u32,
        latched: u32,
        locked: u32,
        depressed_layout: u32,
        latched_layout: u32,
        locked_layout: u32,
    ) -> c_uint;
    fn xkb_state_key_get_one_sym(state: *mut c_void, code: u32) -> u32;
    #[cfg(feature = "widget-probe")]
    fn xkb_keysym_to_utf32(symbol: u32) -> u32;
    fn xkb_state_mod_name_is_active(
        state: *mut c_void,
        name: *const c_char,
        components: c_uint,
    ) -> c_int;
}

pub struct Keymap(NonNull<c_void>);
impl Keymap {
    pub fn from_wayland(fd: OwnedFd, size: u32) -> Result<Self> {
        if !(2..=4 * 1024 * 1024).contains(&size) {
            return Err("Wayland keymap exceeds probe bounds or is empty".into());
        }
        let mut data = vec![0; size as usize];
        // A compositor can resend the same open file description, including to
        // another keyboard object. Never consume the shared seek position.
        File::from(fd).read_exact_at(&mut data, 0)?;
        if data.pop() != Some(0) || data.contains(&0) {
            return Err("Wayland keymap is not one NUL-terminated string".into());
        }
        // SAFETY: the fixed enum values are text-v1 and no flags; data stays live
        // for parsing. xkb_state_new retains the keymap, which retains its context.
        unsafe {
            let context =
                NonNull::new(xkb_context_new(0)).ok_or("XKB context allocation failed")?;
            let parsed = xkb_keymap_new_from_buffer(
                context.as_ptr(),
                data.as_ptr().cast(),
                data.len(),
                1,
                0,
            );
            xkb_context_unref(context.as_ptr());
            let parsed = NonNull::new(parsed).ok_or("could not parse the Wayland XKB keymap")?;
            let state = xkb_state_new(parsed.as_ptr());
            xkb_keymap_unref(parsed.as_ptr());
            Ok(Self(
                NonNull::new(state).ok_or("XKB state allocation failed")?,
            ))
        }
    }

    pub fn modifiers(&mut self, depressed: u32, latched: u32, locked: u32, group: u32) {
        // SAFETY: exclusive access to a valid XKB state and the compositor's raw masks.
        unsafe {
            xkb_state_update_mask(self.0.as_ptr(), depressed, latched, locked, 0, 0, group);
        }
    }

    pub(super) fn decode(&self, evdev: u32) -> Option<DecodedKey> {
        let code = evdev.checked_add(8)?; // wl_keyboard's xkb_v1 code offset.
        let mut modifiers = 0;
        let state = self.0.as_ptr();
        // SAFETY: live XKB state and static NUL-terminated modifier names.
        // Modifier component 8 is the effective state, not the raw mask.
        unsafe {
            for (flag, name) in [
                (SHIFT, c"Shift"),
                (CTRL, c"Control"),
                (MOD1, c"Mod1"),
                (MOD4, c"Mod4"),
            ] {
                if xkb_state_mod_name_is_active(state, name.as_ptr(), 8) > 0 {
                    modifiers |= flag;
                }
            }
            Some(DecodedKey {
                symbol: xkb_state_key_get_one_sym(state, code),
                modifiers,
            })
        }
    }
}

const SHIFT: u8 = 1;
const CTRL: u8 = 2;
const MOD1: u8 = 4;
const MOD4: u8 = 8;

pub(super) struct DecodedKey {
    symbol: u32,
    modifiers: u8,
}

impl DecodedKey {
    fn plain(&self) -> bool {
        self.modifiers & (CTRL | MOD1 | MOD4) == 0
    }

    #[cfg(feature = "gallery-probe")]
    pub(super) fn printable(&self) -> Option<char> {
        if !self.plain() {
            return None;
        }
        printable(self.symbol)
    }

    pub(super) fn binding(&self) -> Option<KeyBinding> {
        let shift = self.modifiers & SHIFT != 0;
        #[cfg(feature = "text-v3-probe")]
        if self.modifiers & (CTRL | MOD1 | MOD4) == CTRL
            && let Ok(ascii) = u8::try_from(self.symbol)
            && ascii.is_ascii_alphabetic()
        {
            return pixelui::input::Shortcut::new(char::from(ascii), shift)
                .map(|chord| KeyBinding::Input(Key::Command(chord), None));
        }
        let plain = self.plain();
        #[cfg(feature = "widget-probe")]
        if plain && let Some(end) = line_edge(self.symbol) {
            return Some(KeyBinding::LineEdge { end, extend: shift });
        }
        navigation(self.symbol, shift).map(|key| KeyBinding::Input(key, plain.then_some(shift)))
    }
}

impl Drop for Keymap {
    fn drop(&mut self) {
        // SAFETY: owns one XKB state reference.
        unsafe {
            xkb_state_unref(self.0.as_ptr());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Seek, SeekFrom, Write};

    #[cfg(feature = "gallery-probe")]
    #[test]
    fn one_decoded_event_separates_text_shortcuts_and_shift_selection() {
        let typed = DecodedKey {
            symbol: u32::from('A'),
            modifiers: SHIFT,
        };
        assert_eq!(typed.printable(), Some('A'));
        assert!(typed.binding().is_none());
        let chord = DecodedKey {
            symbol: u32::from('a'),
            modifiers: CTRL,
        };
        assert_eq!(chord.printable(), None);
        assert!(matches!(
            chord.binding(),
            Some(KeyBinding::Input(Key::Command(_), None))
        ));
        let home = DecodedKey {
            symbol: 0xff50,
            modifiers: SHIFT,
        };
        assert_eq!(home.printable(), None);
        assert!(matches!(
            home.binding(),
            Some(KeyBinding::LineEdge {
                end: false,
                extend: true
            })
        ));
        let modified_home = DecodedKey {
            symbol: 0xff50,
            modifiers: MOD1,
        };
        assert!(modified_home.binding().is_none());
    }

    #[test]
    fn reused_keymap_description_is_read_from_zero_without_mutating_its_offset() {
        let config = b"xkb_keymap {\n xkb_keycodes { minimum = 8; maximum = 255; <RTRN> = 36; };\n xkb_types { include \"complete\" };\n xkb_compatibility { include \"complete\" };\n xkb_symbols { key <RTRN> { [ Return ] }; };\n};\n\0";
        let path = std::env::temp_dir().join(format!("pixelui-keymap-test-{}", std::process::id()));
        let mut file = std::fs::OpenOptions::new()
            .create_new(true)
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        std::fs::remove_file(path).unwrap();
        file.write_all(config).unwrap();
        file.seek(SeekFrom::Start(3)).unwrap();
        for _ in 0..2 {
            let map = Keymap::from_wayland(file.try_clone().unwrap().into(), config.len() as u32)
                .unwrap();
            assert!(matches!(
                map.decode(28).and_then(|event| event.binding()),
                Some(KeyBinding::Input(Key::Enter, Some(false)))
            ));
            assert_eq!(file.stream_position().unwrap(), 3);
        }
    }
}
