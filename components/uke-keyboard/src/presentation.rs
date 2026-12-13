#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FocusedField {
    None,
    Text,
    Sensitive,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActivationPolicy {
    TouchOnly,
    MouseOrTouch,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DisplayMode {
    Normal,
    MirroredTouchpad,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Trigger {
    Touch,
    Mouse,
    Manual,
    PhysicalTyping,
    ContextUpdate,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Presentation {
    Hidden,
    DockedKeyboard,
    SuggestionBar,
    MirroredTouchpad,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Request {
    pub field: FocusedField,
    pub physical_keyboard: bool,
    pub policy: ActivationPolicy,
    pub display_mode: DisplayMode,
    pub trigger: Trigger,
}

impl Request {
    pub fn presentation(self) -> Presentation {
        if self.field == FocusedField::None {
            return Presentation::Hidden;
        }

        let mirrored_touchpad =
            self.display_mode == DisplayMode::MirroredTouchpad && !self.physical_keyboard;
        let should_open = match self.trigger {
            Trigger::Touch | Trigger::Manual => true,
            Trigger::Mouse => self.policy == ActivationPolicy::MouseOrTouch || mirrored_touchpad,
            Trigger::PhysicalTyping => self.physical_keyboard,
            Trigger::ContextUpdate => false,
        };

        if !should_open {
            return Presentation::Hidden;
        }
        if self.physical_keyboard {
            return if self.field == FocusedField::Text {
                Presentation::SuggestionBar
            } else {
                Presentation::Hidden
            };
        }

        if mirrored_touchpad {
            Presentation::MirroredTouchpad
        } else {
            Presentation::DockedKeyboard
        }
    }
}

// A display manager has its own process lifetime. It normally has no
// ScreenSaver service, and a desktop unlock must never expose its tools here.
// These hints can only restrict access, never authorize a desktop action.
fn is_greeter(class: Option<&str>, account: Option<&str>) -> bool {
    class == Some("greeter") || matches!(account, Some("plasmalogin" | "sddm"))
}

pub(crate) static GREETER: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
    let class = std::env::var("XDG_SESSION_CLASS").ok();
    let account = std::env::var("USER")
        .or_else(|_| std::env::var("LOGNAME"))
        .ok();
    is_greeter(class.as_deref(), account.as_deref())
});

impl FocusedField {
    pub(crate) fn from_content(greeter: bool, hint: u32, purpose: u32) -> Self {
        match (greeter, hint & 0xc0, purpose) {
            (false, 0, 0..=7 | 9..=12) => Self::Text,
            (false, 0, 13..) => Self::Unknown,
            _ => Self::Sensitive,
        }
    }
}

#[cfg(test)]
mod greeter_tests {
    use super::*;

    #[test]
    fn display_manager_stays_protected_without_a_locker() {
        assert!(is_greeter(Some("greeter"), None));
        assert!(is_greeter(None, Some("plasmalogin")));
        assert!(is_greeter(Some("user"), Some("sddm")));
        assert!(is_greeter(Some("greeter"), Some("custom")));
    }

    #[test]
    fn chromium_wayland_privacy_hints_keep_the_capitalization_bit() {
        assert_eq!(FocusedField::from_content(false, 4, 0), FocusedField::Text);
        assert_eq!(FocusedField::from_content(false, 132, 0), FocusedField::Sensitive);
        assert_eq!(FocusedField::from_content(false, 192, 8), FocusedField::Sensitive);
    }

    #[test]
    fn login_fields_remain_private_even_with_normal_text_hints() {
        for purpose in [0, 1, 7, 8, 13, u32::MAX] {
            assert_eq!(FocusedField::from_content(true, 0, purpose), FocusedField::Sensitive);
        }
        assert_eq!(FocusedField::from_content(false, 0, 0), FocusedField::Text);
        for (hint, purpose) in [(0x40, 0), (0x80, 0), (0, 8)] {
            assert_eq!(FocusedField::from_content(false, hint, purpose), FocusedField::Sensitive);
        }
        assert_eq!(FocusedField::from_content(false, 0, 13), FocusedField::Unknown);
    }

    #[test]
    fn desktop_and_unknown_sessions_keep_the_existing_lock_probe() {
        assert!(!is_greeter(Some("user"), Some("desktop")));
        assert!(!is_greeter(None, None));
        assert!(!is_greeter(Some("user"), Some("sddm-test")));
    }
}
