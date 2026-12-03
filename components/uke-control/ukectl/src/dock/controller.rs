// SPDX-License-Identifier: MIT

use super::layout::{self, Layout};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Notice {
    CloseCover,
    Ready,
    Fallback,
    Rejected,
}

pub(super) trait Environment {
    fn active_desktop(&self) -> bool;
    fn two_connected_dp_outputs(&self) -> bool;
    fn lid(&self) -> Option<bool>;
    fn read(&self) -> Option<Layout>;
    fn apply(&self, current: &Layout, desired: &Layout) -> bool;
    fn notify(&self, previous: u32, notice: Notice) -> Option<u32>;
    fn close_notice(&self, previous: u32);
}

#[derive(Default)]
pub(super) struct Controller {
    dock: Option<[Vec<u8>; 2]>,
    open_layout: Option<Layout>,
    applied: Option<Layout>,
    notice_id: u32,
    prompted: bool,
    attempted: bool,
    skip: bool,
    pub(super) sleeping: bool,
}

impl Controller {
    pub(super) fn evaluate(&mut self, environment: &impl Environment) {
        if self.sleeping || !environment.active_desktop()
            || (self.dock.is_none() && !environment.two_connected_dp_outputs())
        {
            return;
        }
        let Some(closed) = environment.lid() else { return; };
        let Some(current) = environment.read() else { return; };
        let Some(dock) = layout::plan(&current) else {
            if self.dock.is_some() {
                self.reset(environment);
            }
            return;
        };
        if self.dock.as_ref() != Some(&dock.identity) {
            self.reset(environment);
            self.dock = Some(dock.identity);
        }
        if closed {
            self.closed(environment, &current, dock.target);
        } else {
            self.opened(environment, &current);
        }
    }

    pub(super) fn action(&mut self, id: u32, name: &str, environment: &impl Environment) {
        if id != 0 && id == self.notice_id && self.prompted && name == "skip" {
            self.skip = true;
            self.close_notice(environment);
        }
    }

    pub(super) fn notification_owner_changed(&mut self) {
        if self.notice_id != 0 && !self.attempted {
            self.prompted = false;
        }
        self.notice_id = 0;
    }

    fn close_notice(&mut self, environment: &impl Environment) {
        let id = std::mem::take(&mut self.notice_id);
        if id != 0 {
            environment.close_notice(id);
        }
    }

    fn notify(&mut self, environment: &impl Environment, notice: Notice) -> bool {
        if let Some(id) = environment.notify(self.notice_id, notice).filter(|id| *id != 0) {
            self.notice_id = id;
            return true;
        }
        false
    }

    fn reset(&mut self, environment: &impl Environment) {
        self.close_notice(environment);
        self.dock = None;
        self.open_layout = None;
        self.applied = None;
        self.prompted = false;
        self.attempted = false;
        self.skip = false;
    }

    fn opened(&mut self, environment: &impl Environment, current: &Layout) {
        if self.attempted {
            self.close_notice(environment);
            if let (Some(open), Some(applied)) = (self.open_layout.take(), self.applied.take()) {
                if layout::same_configuration(&applied, current) {
                    environment.apply(current, &open);
                }
            }
            self.attempted = false;
        }
        if current.outputs.iter().any(|output| output.builtin && output.enabled) {
            self.open_layout = Some(current.clone());
            if !self.prompted && !self.skip {
                self.prompted = self.notify(environment, Notice::CloseCover);
            }
        }
    }

    fn closed(&mut self, environment: &impl Environment, current: &Layout, target: Layout) {
        if self.attempted || self.skip {
            return;
        }
        self.attempted = true;
        self.close_notice(environment);
        if layout::same_configuration(current, &target) {
            return;
        }
        let fallback = layout::fallbacks(&target, current);
        for (index, candidate) in std::iter::once(target).chain(fallback).enumerate() {
            if environment.lid() != Some(true) || !environment.active_desktop() {
                return;
            }
            let Some(before) = environment.read().filter(|before| layout::same_outputs(current, before)) else {
                return;
            };
            let committed = environment.apply(&before, &candidate);
            let Some(after) = environment.read().filter(|after| layout::same_outputs(&before, after)) else {
                return;
            };
            if layout::same_configuration(&candidate, &after) {
                self.applied = Some(after);
                if committed {
                    self.notify(environment, if index == 0 { Notice::Ready } else { Notice::Fallback });
                }
                return;
            }
            if committed {
                environment.apply(&after, &before);
                break;
            }
            if !layout::same_configuration(&before, &after) {
                return;
            }
        }
        self.notify(environment, Notice::Rejected);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dock::layout::tests::output;
    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;

    enum Write {
        Accept,
        Reject,
        Drift,
        Replace,
    }

    struct Desktop {
        active: Cell<bool>,
        lid: Cell<Option<bool>>,
        layout: RefCell<Layout>,
        results: RefCell<VecDeque<Write>>,
        written: RefCell<Vec<Layout>>,
        notices: RefCell<Vec<Notice>>,
    }

    impl Desktop {
        fn new() -> Self {
            Self {
                active: Cell::new(true),
                lid: Cell::new(Some(false)),
                layout: RefCell::new(Layout { outputs: vec![
                    output("DSI-1", true, true, 1),
                    output("DP-1", false, false, 0),
                    output("DP-2", false, false, 0),
                ], ..Layout::default() }),
                results: RefCell::new(VecDeque::new()),
                written: RefCell::new(Vec::new()),
                notices: RefCell::new(Vec::new()),
            }
        }
    }

    impl Environment for Desktop {
        fn active_desktop(&self) -> bool { self.active.get() }
        fn two_connected_dp_outputs(&self) -> bool { true }
        fn lid(&self) -> Option<bool> { self.lid.get() }
        fn read(&self) -> Option<Layout> { Some(self.layout.borrow().clone()) }
        fn notify(&self, _: u32, notice: Notice) -> Option<u32> {
            self.notices.borrow_mut().push(notice);
            Some(self.notices.borrow().len() as u32)
        }
        fn close_notice(&self, _: u32) {}
        fn apply(&self, current: &Layout, desired: &Layout) -> bool {
            assert!(layout::same_configuration(current, &self.layout.borrow()));
            self.written.borrow_mut().push(desired.clone());
            let mut applied = desired.clone();
            match self.results.borrow_mut().pop_front().unwrap_or(Write::Accept) {
                Write::Reject => return false,
                Write::Drift => applied.outputs[0].x += 13,
                Write::Replace => applied.outputs[0].identity = b"unplugged and replaced".to_vec(),
                Write::Accept => {}
            }
            *self.layout.borrow_mut() = applied;
            true
        }
    }

    #[test]
    fn closes_with_an_ordered_fallback_and_restores_the_original_open_layout() {
        let desktop = Desktop::new();
        let original = desktop.read().unwrap();
        let mut controller = Controller::default();
        controller.evaluate(&desktop);
        assert_eq!(*desktop.notices.borrow(), [Notice::CloseCover]);
        desktop.lid.set(Some(true));
        desktop.results.borrow_mut().extend([Write::Reject, Write::Accept]);
        controller.evaluate(&desktop);
        controller.evaluate(&desktop);
        assert_eq!(desktop.written.borrow().len(), 2);
        assert_eq!(desktop.written.borrow()[0].outputs[1].mode, "uhd60");
        assert_eq!(desktop.written.borrow()[1].outputs[1].mode, "fhd");
        assert_eq!(*desktop.notices.borrow(), [Notice::CloseCover, Notice::Fallback]);
        desktop.lid.set(Some(false));
        controller.evaluate(&desktop);
        assert_eq!(desktop.written.borrow().len(), 3);
        assert!(layout::same_configuration(&original, &desktop.read().unwrap()));
    }

    #[test]
    fn rolls_back_a_partial_commit_but_refuses_to_write_after_topology_changes() {
        for outcome in [Write::Drift, Write::Replace] {
            let replacement = matches!(outcome, Write::Replace);
            let desktop = Desktop::new();
            let original = desktop.read().unwrap();
            let mut controller = Controller::default();
            controller.evaluate(&desktop);
            desktop.lid.set(Some(true));
            desktop.results.borrow_mut().push_back(outcome);
            controller.evaluate(&desktop);
            assert_eq!(desktop.written.borrow().len(), if replacement { 1 } else { 2 });
            assert_eq!(layout::same_configuration(&original, &desktop.read().unwrap()), !replacement);
            assert_eq!(desktop.notices.borrow().contains(&Notice::Rejected), !replacement);
        }
    }

    #[test]
    fn a_user_change_or_skip_prevents_automatic_writes() {
        let desktop = Desktop::new();
        let mut controller = Controller::default();
        controller.evaluate(&desktop);
        controller.action(44, "skip", &desktop);
        desktop.lid.set(Some(true));
        controller.evaluate(&desktop);
        assert_eq!(desktop.written.borrow().len(), 1);
        desktop.layout.borrow_mut().outputs[0].x += 1;
        desktop.lid.set(Some(false));
        controller.evaluate(&desktop);
        assert_eq!(desktop.written.borrow().len(), 1);

        let desktop = Desktop::new();
        let mut controller = Controller::default();
        controller.evaluate(&desktop);
        controller.action(1, "skip", &desktop);
        desktop.lid.set(Some(true));
        controller.evaluate(&desktop);
        assert!(desktop.written.borrow().is_empty());
    }

    #[test]
    fn never_writes_while_sleeping_or_without_an_active_local_desktop_or_cover() {
        let desktop = Desktop::new();
        let mut controller = Controller { sleeping: true, ..Controller::default() };
        desktop.lid.set(Some(true));
        controller.evaluate(&desktop);
        controller.sleeping = false;
        desktop.active.set(false);
        controller.evaluate(&desktop);
        desktop.active.set(true);
        desktop.lid.set(None);
        controller.evaluate(&desktop);
        assert!(desktop.written.borrow().is_empty());
    }
}
