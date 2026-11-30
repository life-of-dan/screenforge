//! Which key was pressed, as little of it as the editor needs.
//!
//! What is typed is never kept: a plain character is stored as "a character", without which.
//! Labels are kept only for modifiers, shortcuts and keys that write nothing.

use screenforge_hypr::Keyboard as Layout;
use serde::Serialize;
use xkbcommon::xkb::{self, Keysym, keysyms as k};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Character,
    Whitespace,
    Enter,
    Delete,
    Navigation,
    Modifier,
    Shortcut,
    System,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct Modifiers {
    pub meta: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl Modifiers {
    fn any(self) -> bool {
        self.commands() || self.shift
    }

    /// Those that make a key a command.
    fn commands(self) -> bool {
        self.meta || self.ctrl || self.alt
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Press {
    pub category: Category,
    pub label: Option<String>,
    pub modifiers: Modifiers,
}

/// Follows what is held down.
pub struct Keyboard {
    state: xkb::State,
    /// Nothing held: what a key is by itself.
    plain: xkb::State,
}

impl Keyboard {
    pub fn new(layout: &Layout) -> Option<Self> {
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let compile = |layout: &Layout| {
            xkb::Keymap::new_from_names(
                &context,
                layout.rules.as_str(),
                &layout.model,
                &layout.layout,
                &layout.variant,
                Some(layout.options.clone()),
                xkb::KEYMAP_COMPILE_NO_FLAGS,
            )
        };
        let map = compile(layout).or_else(|| compile(&Layout::default()))?;
        Some(Self {
            state: xkb::State::new(&map),
            plain: xkb::State::new(&map),
        })
    }

    /// A key, by its number in evdev, going down or up.
    pub fn press(&mut self, code: u32, down: bool) -> Press {
        // X11 counted keys from 8, and xkb still does.
        let key = xkb::Keycode::new(code + 8);
        let direction = if down {
            xkb::KeyDirection::Down
        } else {
            xkb::KeyDirection::Up
        };
        self.state.update_key(key, direction);
        let held = |name: &str| {
            self.state
                .mod_name_is_active(name, xkb::STATE_MODS_EFFECTIVE)
        };
        let modifiers = Modifiers {
            meta: held(xkb::MOD_NAME_LOGO),
            ctrl: held(xkb::MOD_NAME_CTRL),
            alt: held(xkb::MOD_NAME_ALT),
            shift: held(xkb::MOD_NAME_SHIFT),
        };
        describe(self.plain.key_get_one_sym(key), modifiers)
    }
}

fn describe(symbol: Keysym, modifiers: Modifiers) -> Press {
    let category = categorize(symbol, modifiers);
    let kept = match category {
        Category::Modifier | Category::Shortcut | Category::Navigation | Category::System => true,
        Category::Whitespace | Category::Enter | Category::Delete => modifiers.any(),
        Category::Character => modifiers.commands(),
        Category::Unknown => false,
    };
    Press {
        category,
        label: kept.then(|| label(symbol)).flatten(),
        modifiers,
    }
}

fn categorize(symbol: Keysym, modifiers: Modifiers) -> Category {
    let plain = match symbol.raw() {
        k::KEY_Shift_L
        | k::KEY_Shift_R
        | k::KEY_Control_L
        | k::KEY_Control_R
        | k::KEY_Alt_L
        | k::KEY_Alt_R
        | k::KEY_Meta_L
        | k::KEY_Meta_R
        | k::KEY_Super_L
        | k::KEY_Super_R
        | k::KEY_Hyper_L
        | k::KEY_Hyper_R
        | k::KEY_ISO_Level3_Shift
        | k::KEY_Caps_Lock => return Category::Modifier,
        k::KEY_Escape
        | k::KEY_Num_Lock
        | k::KEY_Scroll_Lock
        | k::KEY_Print
        | k::KEY_F1..=k::KEY_F24 => return Category::System,
        k::KEY_space | k::KEY_Tab | k::KEY_ISO_Left_Tab => Category::Whitespace,
        k::KEY_Return | k::KEY_KP_Enter => Category::Enter,
        k::KEY_BackSpace | k::KEY_Delete | k::KEY_KP_Delete => Category::Delete,
        k::KEY_Left
        | k::KEY_Up
        | k::KEY_Right
        | k::KEY_Down
        | k::KEY_Prior
        | k::KEY_Next
        | k::KEY_Home
        | k::KEY_End
        | k::KEY_Insert
        | k::KEY_KP_Left
        | k::KEY_KP_Up
        | k::KEY_KP_Right
        | k::KEY_KP_Down
        | k::KEY_KP_Prior
        | k::KEY_KP_Next
        | k::KEY_KP_Home
        | k::KEY_KP_End
        | k::KEY_KP_Insert => Category::Navigation,
        _ if writes(symbol) => Category::Character,
        _ => return Category::Unknown,
    };
    if modifiers.commands() {
        Category::Shortcut
    } else {
        plain
    }
}

fn writes(symbol: Keysym) -> bool {
    symbol.key_char().is_some_and(|letter| !letter.is_control())
        || xkb::keysym_get_name(symbol).starts_with("dead_")
}

/// The names the editor knows keys by.
fn label(symbol: Keysym) -> Option<String> {
    let name = match symbol.raw() {
        k::KEY_Shift_L | k::KEY_Shift_R => "Shift",
        k::KEY_Control_L | k::KEY_Control_R => "Ctrl",
        k::KEY_Alt_L | k::KEY_Alt_R | k::KEY_ISO_Level3_Shift | k::KEY_Meta_L | k::KEY_Meta_R => {
            "Alt"
        }
        k::KEY_Super_L | k::KEY_Super_R | k::KEY_Hyper_L | k::KEY_Hyper_R => "Super",
        k::KEY_Caps_Lock => "Caps Lock",
        k::KEY_Escape => "Esc",
        k::KEY_Num_Lock => "Num Lock",
        k::KEY_Scroll_Lock => "Scroll Lock",
        k::KEY_Print => "Print Screen",
        k::KEY_space => "Space",
        k::KEY_Tab | k::KEY_ISO_Left_Tab => "Tab",
        k::KEY_Return | k::KEY_KP_Enter => "Enter",
        k::KEY_BackSpace => "Backspace",
        k::KEY_Delete | k::KEY_KP_Delete => "Delete",
        k::KEY_Left | k::KEY_KP_Left => "Left",
        k::KEY_Up | k::KEY_KP_Up => "Up",
        k::KEY_Right | k::KEY_KP_Right => "Right",
        k::KEY_Down | k::KEY_KP_Down => "Down",
        k::KEY_Prior | k::KEY_KP_Prior => "Page Up",
        k::KEY_Next | k::KEY_KP_Next => "Page Down",
        k::KEY_Home | k::KEY_KP_Home => "Home",
        k::KEY_End | k::KEY_KP_End => "End",
        k::KEY_Insert | k::KEY_KP_Insert => "Insert",
        function @ k::KEY_F1..=k::KEY_F24 => return Some(format!("F{}", function - k::KEY_F1 + 1)),
        _ => {
            let letter = symbol.key_char().filter(|letter| !letter.is_control())?;
            return Some(letter.to_uppercase().to_string());
        }
    };
    Some(name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: u32 = 30;
    const Z: u32 = 44;
    const ENTER: u32 = 28;
    const LEFT_CTRL: u32 = 29;
    const LEFT_SHIFT: u32 = 42;
    const LEFT_META: u32 = 125;
    const F5: u32 = 63;
    const LEFT_ARROW: u32 = 105;
    const VOLUME: u32 = 115;

    fn keyboard(layout: &str, options: &str) -> Keyboard {
        Keyboard::new(&Layout {
            layout: layout.into(),
            options: options.into(),
            ..Layout::default()
        })
        .unwrap()
    }

    #[test]
    fn what_is_typed_is_not_kept() {
        let mut keys = keyboard("us", "");
        for code in [A, Z] {
            let press = keys.press(code, true);
            assert_eq!((press.category, press.label), (Category::Character, None));
            keys.press(code, false);
        }
        keys.press(LEFT_SHIFT, true);
        let press = keys.press(A, true);
        assert_eq!((press.category, press.label), (Category::Character, None));
        assert!(press.modifiers.shift);
    }

    #[test]
    fn shortcuts_and_keys_that_write_nothing_are() {
        let mut keys = keyboard("us", "");
        assert_eq!(keys.press(ENTER, true).label, None);
        assert_eq!(keys.press(F5, true).label.as_deref(), Some("F5"));
        assert_eq!(keys.press(LEFT_ARROW, true).label.as_deref(), Some("Left"));
        assert_eq!(keys.press(VOLUME, true).category, Category::Unknown);
        let ctrl = keys.press(LEFT_CTRL, true);
        assert_eq!(
            (ctrl.category, ctrl.label.as_deref()),
            (Category::Modifier, Some("Ctrl"))
        );
        let press = keys.press(A, true);
        assert_eq!(
            (press.category, press.label.as_deref(), press.modifiers.ctrl),
            (Category::Shortcut, Some("A"), true)
        );
        keys.press(A, false);
        assert!(!keys.press(LEFT_CTRL, false).modifiers.ctrl);
        assert_eq!(keys.press(A, true).category, Category::Character);
    }

    #[test]
    fn keys_are_what_the_layout_makes_them() {
        let mut german = keyboard("de", "");
        german.press(LEFT_CTRL, true);
        // Where a US keyboard has Z.
        assert_eq!(german.press(Z, true).label.as_deref(), Some("Y"));

        let mut swapped = keyboard("us", "ctrl:swap_lwin_lctl");
        let press = swapped.press(LEFT_META, true);
        assert_eq!(press.label.as_deref(), Some("Ctrl"));
        assert!(press.modifiers.ctrl && !press.modifiers.meta);
    }

    #[test]
    fn a_layout_that_does_not_exist_is_the_usual_one() {
        let mut keys = keyboard("no such layout", "");
        assert_eq!(keys.press(F5, true).label.as_deref(), Some("F5"));
    }
}
