use uke_keyboard::presentation::{
    ActivationPolicy, DisplayMode, FocusedField, Presentation, Request, Trigger,
};

fn show() -> Request {
    Request {
        field: FocusedField::Text,
        physical_keyboard: false,
        policy: ActivationPolicy::TouchOnly,
        display_mode: DisplayMode::Normal,
        trigger: Trigger::Touch,
    }
}

#[test]
fn touch_opens_docked_keyboard_without_physical_keyboard() {
    assert_eq!(show().presentation(), Presentation::DockedKeyboard);
}

#[test]
fn text_input_with_physical_keyboard_opens_only_the_tools_bar() {
    for trigger in [Trigger::Touch, Trigger::PhysicalTyping, Trigger::Manual] {
        assert_eq!(
            Request {
                physical_keyboard: true,
                trigger,
                ..show()
            }
            .presentation(),
            Presentation::SuggestionBar,
        );
    }
}

#[test]
fn tools_bar_is_hidden_for_passwords_and_unknown_content() {
    for field in [FocusedField::Sensitive, FocusedField::Unknown] {
        assert_eq!(
            Request {
                field,
                physical_keyboard: true,
                ..show()
            }
            .presentation(),
            Presentation::Hidden,
        );
        assert_eq!(
            Request { field, ..show() }.presentation(),
            Presentation::DockedKeyboard,
        );
    }
}

#[test]
fn mouse_activation_obeys_the_selected_policy() {
    assert_eq!(
        Request {
            trigger: Trigger::Mouse,
            ..show()
        }
        .presentation(),
        Presentation::Hidden,
    );
    assert_eq!(
        Request {
            policy: ActivationPolicy::MouseOrTouch,
            trigger: Trigger::Mouse,
            ..show()
        }
        .presentation(),
        Presentation::DockedKeyboard,
    );
}

#[test]
fn mirrored_touchpad_mode_allows_mouse_when_no_physical_keyboard_is_connected() {
    let mouse = Request {
        display_mode: DisplayMode::MirroredTouchpad,
        trigger: Trigger::Mouse,
        ..show()
    };
    assert_eq!(mouse.presentation(), Presentation::MirroredTouchpad);
    assert_eq!(
        Request {
            physical_keyboard: true,
            ..mouse
        }
        .presentation(),
        Presentation::Hidden,
    );
}

#[test]
fn mirrored_touchpad_mode_uses_the_same_sensitive_field_rules() {
    assert_eq!(
        Request {
            display_mode: DisplayMode::MirroredTouchpad,
            field: FocusedField::Sensitive,
            physical_keyboard: true,
            trigger: Trigger::PhysicalTyping,
            ..show()
        }
        .presentation(),
        Presentation::Hidden,
    );
}

#[test]
fn losing_text_focus_hides_the_surface() {
    for trigger in [
        Trigger::Touch,
        Trigger::Mouse,
        Trigger::PhysicalTyping,
        Trigger::Manual,
    ] {
        assert_eq!(
            Request {
                field: FocusedField::None,
                trigger,
                ..show()
            }
            .presentation(),
            Presentation::Hidden,
        );
    }
}

#[test]
fn context_updates_and_unverified_typing_do_not_open_the_surface() {
    assert_eq!(
        Request {
            trigger: Trigger::ContextUpdate,
            physical_keyboard: true,
            ..show()
        }
        .presentation(),
        Presentation::Hidden,
    );
    assert_eq!(
        Request {
            trigger: Trigger::PhysicalTyping,
            ..show()
        }
        .presentation(),
        Presentation::Hidden,
    );
}
