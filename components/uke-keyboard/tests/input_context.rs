use uke_keyboard::input::InputContext;

#[test]
fn sends_a_commit_only_after_the_current_context_announces_a_serial() {
    let mut input = InputContext::default();
    let focus = input.activate();
    assert_eq!(input.commit_serial(focus), None);

    input.set_serial(focus, 0);
    assert_eq!(input.commit_serial(focus), Some(0));
    input.set_serial(focus, 17);
    assert_eq!(input.commit_serial(focus), Some(17));
}

#[test]
fn obsolete_wayland_context_cannot_receive_or_retarget_a_pending_key() {
    let mut input = InputContext::default();
    let first = input.activate();
    input.set_serial(first, 23);
    input.deactivate(first);
    assert_eq!(input.commit_serial(first), None);

    let second = input.activate();
    input.set_serial(first, 23);
    assert_eq!(input.commit_serial(second), None);

    input.set_serial(second, 23);
    input.deactivate(first);
    assert_eq!(input.commit_serial(first), None);
    assert_eq!(input.commit_serial(second), Some(23));
}

#[test]
fn replacement_focus_invalidates_the_previous_context_immediately() {
    let mut input = InputContext::default();
    let first = input.activate();
    input.set_serial(first, 41);
    let second = input.activate();
    input.set_serial(second, 42);
    assert_eq!(input.commit_serial(first), None);
    assert_eq!(input.commit_serial(second), Some(42));
}
