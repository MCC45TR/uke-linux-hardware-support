use std::collections::{HashMap, hash_map::Entry};

use wayland_client::Proxy;
use wayland_client::protocol::wl_output::WlOutput;

use super::{DisplayScreen, ScreenRectangle};

pub(crate) mod protocol {
    use wayland_client;
    use wayland_client::protocol::*;

    mod __interfaces {
        use wayland_client::backend as wayland_backend;
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/plasma-window-management.xml");
    }

    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("protocols/plasma-window-management.xml");
}

use protocol::{
    org_kde_plasma_stacking_order::OrgKdePlasmaStackingOrder,
    org_kde_plasma_window::{Event, OrgKdePlasmaWindow, Request},
    org_kde_plasma_window_management::State as WindowFlags,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Transfer {
    Requested(ScreenRectangle),
    External(ScreenRectangle),
    Returning,
}

#[derive(Default)]
struct WindowState {
    geometry: Option<ScreenRectangle>,
    flags: u32,
    initialized: bool,
    mapped: bool,
    transient: bool,
    transfer: Option<Transfer>,
}

impl WindowState {
    fn update(&mut self, event: Event) {
        match event {
            Event::Geometry {
                x,
                y,
                width,
                height,
            } => {
                let geometry = ScreenRectangle {
                    x,
                    y,
                    width,
                    height,
                };
                if let Some(Transfer::External(applied)) = self.transfer
                    && geometry != applied
                {
                    // Preserve subsequent changes made by the user or compositor.
                    self.transfer = None;
                }
                self.geometry = Some(geometry);
            }
            Event::StateChanged { flags } => self.flags = flags,
            Event::InitialState => self.initialized = true,
            Event::Mapped => self.mapped = true,
            Event::ParentWindow { parent } => self.transient = parent.is_some(),
            _ => (),
        }
    }

    fn can_move(&self) -> bool {
        let movable = WindowFlags::Movable as u32
            | WindowFlags::Maximized as u32
            | WindowFlags::Fullscreen as u32;
        let hidden = WindowFlags::Skiptaskbar as u32 | WindowFlags::Skipswitcher as u32;
        self.initialized
            && self.mapped
            && !self.transient
            && self.flags & movable != 0
            && self.flags & WindowFlags::Minimized as u32 == 0
            && self.flags & hidden != hidden
    }

    fn acknowledge(&mut self, tablet: ScreenRectangle, external: ScreenRectangle) {
        let Some(geometry) = self.geometry else {
            return;
        };
        match self.transfer {
            Some(Transfer::Requested(_)) if !tablet.intersects(geometry) => {
                self.transfer = external
                    .intersects(geometry)
                    .then_some(Transfer::External(geometry));
            }
            Some(Transfer::Returning) if tablet.intersects(geometry) => self.transfer = None,
            _ => (),
        }
    }
}

pub(crate) struct WindowPlacement {
    pub(crate) tablet: DisplayScreen,
    pub(crate) external: DisplayScreen,
    pub(crate) snapshot: Option<OrgKdePlasmaStackingOrder>,
    restoring: bool,
    windows: HashMap<String, (OrgKdePlasmaWindow, WindowState)>,
    outputs: HashMap<u32, (WlOutput, String)>,
}

impl WindowPlacement {
    pub(crate) fn new(tablet: DisplayScreen, external: DisplayScreen) -> Self {
        Self {
            tablet,
            external,
            snapshot: None,
            restoring: false,
            windows: HashMap::new(),
            outputs: HashMap::new(),
        }
    }

    pub(crate) fn watch(&mut self, uuid: String, create: impl FnOnce(&str) -> OrgKdePlasmaWindow) {
        if !self.restoring
            && let Entry::Vacant(entry) = self.windows.entry(uuid)
        {
            let window = create(entry.key());
            entry.insert((window, WindowState::default()));
        }
    }

    pub(crate) fn window_event(&mut self, uuid: &str, proxy: &OrgKdePlasmaWindow, event: Event) {
        if let Some((window, state)) = self.windows.get_mut(uuid)
            && window == proxy
        {
            match event {
                Event::Unmapped => {
                    window.destroy();
                    self.windows.remove(uuid);
                }
                _ => state.update(event),
            }
        }
    }

    pub(crate) fn add_output(&mut self, id: u32, bind: impl FnOnce() -> WlOutput) {
        self.outputs
            .entry(id)
            .or_insert_with(|| (bind(), String::new()));
    }

    pub(crate) fn remove_output(&mut self, id: u32) {
        if let Some((output, _)) = self.outputs.remove(&id) {
            output.release();
        }
    }

    pub(crate) fn name_output(&mut self, id: u32, name: String) {
        if let Some((_, output_name)) = self.outputs.get_mut(&id) {
            *output_name = name;
        }
    }

    pub(crate) fn start_restoring(&mut self) {
        self.restoring = true;
    }

    pub(crate) fn pending(&self) -> bool {
        self.windows
            .values()
            .any(|(_, state)| state.transfer.is_some())
    }

    pub(crate) fn reconcile(&mut self, tablet: ScreenRectangle, external: ScreenRectangle) {
        if tablet.intersects(external) {
            return;
        }
        let name = if self.restoring {
            &self.tablet.name
        } else {
            &self.external.name
        };
        let Some((output, _)) = self
            .outputs
            .values()
            .find(|(_, candidate)| candidate == name)
        else {
            return;
        };
        for (window, state) in self.windows.values_mut() {
            state.acknowledge(tablet, external);
            let Some(geometry) = state.geometry else {
                continue;
            };
            let transfer = if self.restoring {
                if state.transfer != Some(Transfer::External(geometry)) {
                    continue;
                }
                Some(Transfer::Returning)
            } else {
                if !state.can_move()
                    || !tablet.intersects(geometry)
                    || state.transfer == Some(Transfer::Requested(geometry))
                {
                    continue;
                }
                Some(Transfer::Requested(geometry))
            };
            if window
                .send_request(Request::SendToOutput {
                    output: output.clone(),
                })
                .is_ok()
            {
                state.transfer = transfer;
            }
        }
    }
}

impl Drop for WindowPlacement {
    fn drop(&mut self) {
        for (window, _) in self.windows.values() {
            window.destroy();
        }
        for (output, _) in self.outputs.values() {
            output.release();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLET: ScreenRectangle = ScreenRectangle {
        x: 0,
        y: 0,
        width: 800,
        height: 600,
    };
    const EXTERNAL: ScreenRectangle = ScreenRectangle { x: 800, ..TABLET };

    #[test]
    fn records_only_the_compositor_acknowledged_placement() {
        let before = ScreenRectangle {
            x: 400,
            y: 100,
            width: 260,
            height: 208,
        };
        let mut window = WindowState {
            geometry: Some(before),
            transfer: Some(Transfer::Requested(before)),
            ..Default::default()
        };
        window.acknowledge(TABLET, EXTERNAL);
        assert_eq!(window.transfer, Some(Transfer::Requested(before)));

        let after = ScreenRectangle { x: 1200, ..before };
        window.update(Event::Geometry {
            x: after.x,
            y: after.y,
            width: after.width,
            height: after.height,
        });
        window.acknowledge(TABLET, EXTERNAL);
        assert_eq!(window.transfer, Some(Transfer::External(after)));

        window.update(Event::Geometry {
            x: 1150,
            y: 130,
            width: after.width,
            height: after.height,
        });
        assert_eq!(window.transfer, None);
    }

    #[test]
    fn waits_for_top_level_mapping_and_allows_fullscreen_windows() {
        let mut window = WindowState {
            flags: WindowFlags::Fullscreen as u32,
            ..Default::default()
        };
        window.update(Event::InitialState);
        assert!(!window.can_move());
        window.update(Event::Mapped);
        assert!(window.can_move());
        window.flags |= WindowFlags::Minimized as u32;
        assert!(!window.can_move());
        window.flags = WindowFlags::Movable as u32;
        window.transient = true;
        assert!(!window.can_move());
    }
}
