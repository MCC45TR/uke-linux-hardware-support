use std::error::Error;

use wayland_client::backend::{InvalidId, WaylandError};
use wayland_client::globals::{self, GlobalList, GlobalListContents};
use wayland_client::protocol::wl_output::WlOutput;
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, DispatchError, EventQueue, Proxy, QueueHandle};

#[cfg(feature = "qt-panel")]
use wayland_client::protocol::{wl_compositor::WlCompositor, wl_region::WlRegion};
#[cfg(feature = "qt-panel")]
use crate::desktop_input::{DesktopInput, DesktopInputMode, KWinDesktopDevice, read_keycaps};
use crate::input::{FocusToken, InputContext, SurroundingText};
#[cfg(feature = "qt-panel")]
use crate::output_topology::{
    OutputTopology,
    configuration::{
        kde_output_configuration_v2::{self, KdeOutputConfigurationV2},
        kde_output_management_v2::KdeOutputManagementV2,
    },
    protocol::{
        kde_output_device_mode_v2::{self, KdeOutputDeviceModeV2},
        kde_output_device_registry_v2::{self, KdeOutputDeviceRegistryV2},
        kde_output_device_v2::{self, KdeOutputDeviceV2},
    },
};
use crate::presentation::{FocusedField, GREETER};
#[cfg(feature = "qt-panel")]
use crate::static_laptop::windows::{
    WindowPlacement,
    protocol::{
        org_kde_plasma_stacking_order::{self, OrgKdePlasmaStackingOrder},
        org_kde_plasma_window::{self, OrgKdePlasmaWindow},
        org_kde_plasma_window_management::{self, OrgKdePlasmaWindowManagement},
    },
};
#[cfg(feature = "qt-panel")]
use crate::static_laptop::{DisplayLayout, DisplayScreen};
#[cfg(feature = "qt-panel")]
use wayland_client::protocol::wl_keyboard::{self, WlKeyboard};
#[cfg(feature = "qt-panel")]
use wayland_client::protocol::wl_seat::WlSeat;

#[cfg(feature = "qt-panel")]
mod terminal;

mod protocol {
    use wayland_client;
    use wayland_client::protocol::*;

    mod __interfaces {
        use wayland_client::backend as wayland_backend;
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/input-method-unstable-v1.xml");
    }

    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("protocols/input-method-unstable-v1.xml");
}

use protocol::zwp_input_method_context_v1::{self, ZwpInputMethodContextV1};
use protocol::zwp_input_method_v1::{self, ZwpInputMethodV1};
use protocol::zwp_input_panel_surface_v1::{Position, ZwpInputPanelSurfaceV1};
use protocol::zwp_input_panel_v1::ZwpInputPanelV1;

#[cfg(feature = "qt-panel")]
mod background_effect {
    use wayland_client;
    use wayland_client::protocol::*;

    mod __interfaces {
        use wayland_client::backend as wayland_backend;
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/ext-background-effect-v1.xml");
    }

    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("protocols/ext-background-effect-v1.xml");
}

#[cfg(feature = "qt-panel")]
use background_effect::{
    ext_background_effect_manager_v1::{self, ExtBackgroundEffectManagerV1},
    ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
};

#[cfg(feature = "qt-panel")]
struct SurfaceBlur {
    surface: WlSurface,
    effect: ExtBackgroundEffectSurfaceV1,
    shape: (i32, i32, i32),
}

#[cfg(feature = "qt-panel")]
mod erase;

struct ActiveContext {
    #[cfg(feature = "qt-panel")]
    erase: Option<erase::Watch>,
    focus: FocusToken,
    proxy: ZwpInputMethodContextV1,
    field: FocusedField,
    manual_private: bool,
    auto_capitalization_hint: bool,
    #[cfg(feature = "qt-panel")]
    glide_allowed: bool,
    #[cfg(feature = "qt-panel")]
    purpose: u32,
    #[cfg(feature = "qt-panel")]
    navigation_keyboard: Option<WlKeyboard>,
    surrounding: Option<SurroundingText>,
}

impl ActiveContext {
    fn effective_field(&self) -> FocusedField {
        if self.manual_private { FocusedField::Sensitive } else { self.field }
    }
}

pub struct EditorState<'a> {
    pub field: FocusedField,
    pub surrounding: Option<&'a SurroundingText>,
    pub auto_capitalization_hint: bool,
}

#[cfg(feature = "qt-panel")]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct TextEditor {
    pub(crate) focus: FocusToken,
    serial: u32,
}

#[cfg(feature = "qt-panel")]
struct DisplayTransaction {
    request: KdeOutputConfigurationV2,
    reason: Option<String>,
}

#[derive(Default)]
struct State {
    active: Option<ActiveContext>,
    context: InputContext,
    #[cfg(feature = "qt-panel")]
    desktop: Option<DesktopInput>,
    #[cfg(feature = "qt-panel")]
    shortcut_keyboard: Option<(WlSeat, WlKeyboard)>,
    #[cfg(feature = "qt-panel")]
    shortcut_keycaps: Vec<Vec<String>>,
    #[cfg(feature = "qt-panel")]
    outputs: OutputTopology,
    #[cfg(feature = "qt-panel")]
    display_transaction: Option<DisplayTransaction>,
    #[cfg(feature = "qt-panel")]
    display_result: Option<Result<(), String>>,
    #[cfg(feature = "qt-panel")]
    display_generation: u64,
    #[cfg(feature = "qt-panel")]
    window_placement: Option<WindowPlacement>,
    #[cfg(feature = "qt-panel")]
    active_window: Option<OrgKdePlasmaWindow>,
    #[cfg(feature = "qt-panel")]
    blur_available: bool,
    #[cfg(feature = "qt-panel")]
    navigation: (bool, bool),
    #[cfg(feature = "qt-panel")]
    navigation_modifiers: u32,
    #[cfg(feature = "qt-panel")]
    navigation_held: std::collections::HashSet<u32>,
    #[cfg(feature = "qt-panel")]
    navigation_events: Vec<(FocusToken, i32, bool)>,
}

pub struct KWinInput {
    _input_method: ZwpInputMethodV1,
    panel: Option<ZwpInputPanelSurfaceV1>,
    panel_manager: Option<ZwpInputPanelV1>,
    globals: GlobalList,
    queue: EventQueue<State>,
    state: State,
    #[cfg(feature = "qt-panel")]
    desktop_group: u32,
    #[cfg(feature = "qt-panel")]
    _output_registry: Option<KdeOutputDeviceRegistryV2>,
    #[cfg(feature = "qt-panel")]
    output_manager: Option<KdeOutputManagementV2>,
    #[cfg(feature = "qt-panel")]
    window_manager: Option<OrgKdePlasmaWindowManagement>,
    #[cfg(feature = "qt-panel")]
    blur_manager: Option<ExtBackgroundEffectManagerV1>,
    #[cfg(feature = "qt-panel")]
    region_compositor: Option<WlCompositor>,
    #[cfg(feature = "qt-panel")]
    pub(crate) touch_suggestions: bool,
    #[cfg(feature = "qt-panel")]
    blurred_windows: std::collections::HashMap<usize, SurfaceBlur>,
}

impl KWinInput {
    pub fn attach(connection: &Connection) -> Result<Self, Box<dyn Error>> {
        let (globals, queue) = globals::registry_queue_init(connection)?;
        let input_method = globals.bind(&queue.handle(), 1..=1, ())?;
        #[cfg(feature = "qt-panel")]
        let output_registry = globals.bind(&queue.handle(), 21..=26, ()).ok();
        #[cfg(feature = "qt-panel")]
        let blur_manager = globals.bind(&queue.handle(), 1..=1, ()).ok();
        #[cfg(feature = "qt-panel")]
        let window_manager = if *GREETER {
            None
        } else {
            globals.bind(&queue.handle(), 21..=21, ()).ok()
        };
        Ok(Self {
            _input_method: input_method,
            panel: None,
            panel_manager: None,
            globals,
            queue,
            state: State::default(),
            #[cfg(feature = "qt-panel")]
            desktop_group: 0,
            #[cfg(feature = "qt-panel")]
            _output_registry: output_registry,
            #[cfg(feature = "qt-panel")]
            output_manager: None,
            #[cfg(feature = "qt-panel")]
            window_manager,
            #[cfg(feature = "qt-panel")]
            blur_manager,
            #[cfg(feature = "qt-panel")]
            region_compositor: None,
            #[cfg(feature = "qt-panel")]
            touch_suggestions: false,
            #[cfg(feature = "qt-panel")]
            blurred_windows: Default::default(),
        })
    }

    #[cfg(feature = "qt-panel")]
    pub(crate) fn blur_available(&self) -> bool {
        self.state.blur_available
    }

    #[cfg(feature = "qt-panel")]
    pub(crate) fn set_dock_region(
        &mut self,
        surface: &WlSurface,
        width: i32,
        height: i32,
        top: i32,
    ) {
        // KWin positions an input panel by its input bounding box. Keep the
        // original buffer origin and let Qt commit the input region with its frame.
        // A single transparent row retains the role at the end of the slide.
        if width <= 0 || height <= 0 || top <= 0 {
            surface.set_input_region(None);
            return;
        }
        let handle = self.queue.handle();
        if self.region_compositor.is_none() {
            self.region_compositor = self.globals.bind(&handle, 1..=1, ()).ok();
        }
        let Some(compositor) = &self.region_compositor else {
            return;
        };
        let top = top.clamp(0, height - 1);
        let region = compositor.create_region(&handle, ());
        region.add(0, top, width, height - top);
        surface.set_input_region(Some(&region));
        region.destroy();
    }

    #[cfg(feature = "qt-panel")]
    pub(crate) fn set_window_blur(
        &mut self,
        window: usize,
        surface: Option<WlSurface>,
        width: i32,
        height: i32,
        radius: i32,
    ) -> bool {
        let old = self.blurred_windows.remove(&window);
        let mut keep = None;
        if let Some(old) = old {
            if surface.as_ref() == Some(&old.surface) && width > 0 && height > 0 {
                keep = Some(old);
            } else {
                // Destroying the effect is valid even after Qt destroyed its surface.
                old.effect.destroy();
            }
        }
        let Some(surface) = surface.filter(|_| width > 0 && height > 0) else {
            let _ = self.flush();
            return false;
        };
        let Some(manager) = &self.blur_manager else {
            return false;
        };
        let handle = self.queue.handle();
        if self.region_compositor.is_none() {
            self.region_compositor = self.globals.bind(&handle, 1..=1, ()).ok();
        }
        let Some(compositor) = &self.region_compositor else {
            return false;
        };
        let mut blur = keep.unwrap_or_else(|| SurfaceBlur {
            effect: manager.get_background_effect(&surface, &handle, ()),
            surface,
            shape: (0, 0, 0),
        });
        let radius = radius.clamp(0, width.min(height) / 2);
        if blur.shape != (width, height, radius) {
            let region = compositor.create_region(&handle, ());
            // KWin clips the effect to the input panel's moving frame.
            // Applying the buffer's slide inset here as well would move
            // the blur edge twice as far as the keys.
            if height > 2 * radius {
                region.add(0, radius, width, height - 2 * radius);
            }
            // Keep the background effect out of transparent floating corners.
            let r = f64::from(radius);
            for y in 0..radius {
                let dy = r - f64::from(y) - 0.5;
                let inset = (r - (r * r - dy * dy).sqrt()).round() as i32;
                region.add(inset, y, width - 2 * inset, 1);
                region.add(inset, height - y - 1, width - 2 * inset, 1);
            }
            blur.effect.set_blur_region(Some(&region));
            region.destroy();
            blur.shape = (width, height, radius);
        }
        // Qt sends the Wayland surface commit with the corresponding visual update.
        self.blurred_windows.insert(window, blur);
        let _ = self.flush();
        self.blur_available()
    }

    #[cfg(feature = "qt-panel")]
    pub fn static_display_layout<const N: usize>(
        &self,
        outputs: [&str; N],
    ) -> Option<[DisplayLayout; N]> {
        self.state.outputs.display_layout(outputs)
    }

    #[cfg(feature = "qt-panel")]
    pub fn static_display_screens(&self) -> Option<Vec<DisplayScreen>> {
        self.state.outputs.display_screens()
    }

    #[cfg(feature = "qt-panel")]
    pub(crate) fn static_display_generation(&self) -> (u64, u64) {
        (
            self.state.outputs.generation(),
            self.state.display_generation,
        )
    }

    #[cfg(feature = "qt-panel")]
    pub(crate) fn active_output(&self, name: &str) -> bool {
        self.state.outputs.active_output(name)
    }

    #[cfg(feature = "qt-panel")]
    pub fn start_static_window_placement(
        &mut self,
        tablet: DisplayScreen,
        external: DisplayScreen,
    ) -> Result<(), Box<dyn Error>> {
        if self.state.window_placement.is_some() {
            return Err("static window placement already exists".into());
        }
        let (Some(tablet_area), Some(external_area)) = (
            self.state.outputs.independent_geometry(&tablet),
            self.state.outputs.independent_geometry(&external),
        ) else {
            return Err("static placement requires two independent outputs".into());
        };
        if tablet_area.intersects(external_area) {
            return Err("static placement requires separated outputs".into());
        }
        let queue = self.queue.handle();
        if self.window_manager.is_none() {
            self.window_manager = Some(self.globals.bind(&queue, 21..=21, ())?);
        }
        let manager = self
            .window_manager
            .as_ref()
            .expect("window manager was bound");
        let mut placement = WindowPlacement::new(tablet, external);
        self.globals.contents().with_list(|globals| {
            for output in globals
                .iter()
                .filter(|global| global.interface == "wl_output" && global.version >= 4)
            {
                placement.add_output(output.name, || {
                    self.globals
                        .registry()
                        .bind(output.name, 4, &queue, output.name)
                });
            }
        });
        placement.snapshot = Some(manager.get_stacking_order(&queue, manager.clone()));
        self.state.window_placement = Some(placement);
        if let Err(error) = self.flush_static_requests() {
            self.state.window_placement = None;
            return Err(error.into());
        }
        Ok(())
    }

    /// Stops new transfers and restores owned windows. Passing `true` keeps
    /// observing pending movements until they settle or the caller's deadline.
    #[cfg(feature = "qt-panel")]
    pub fn restore_static_windows(&mut self, settle_pending: bool) -> Result<bool, WaylandError> {
        if let Some(placement) = &mut self.state.window_placement {
            placement.start_restoring();
        }
        self.reconcile_static_windows()?;
        if settle_pending
            && self
                .state
                .window_placement
                .as_ref()
                .is_some_and(WindowPlacement::pending)
        {
            return Ok(false);
        }
        self.state.window_placement = None;
        self.flush_static_requests()?;
        Ok(true)
    }

    #[cfg(feature = "qt-panel")]
    fn reconcile_static_windows(&mut self) -> Result<(), WaylandError> {
        let Some(placement) = &mut self.state.window_placement else {
            return Ok(());
        };
        if let (Some(tablet), Some(external)) = (
            self.state.outputs.independent_geometry(&placement.tablet),
            self.state.outputs.independent_geometry(&placement.external),
        ) {
            placement.reconcile(tablet, external);
        }
        // Registry and window-announcement callbacks can queue requests too.
        self.flush_static_requests()
    }

    #[cfg(feature = "qt-panel")]
    pub(crate) fn flush_static_requests(&self) -> Result<(), WaylandError> {
        match self.flush() {
            Err(WaylandError::Io(error)) if error.kind() == std::io::ErrorKind::WouldBlock => {
                Ok(())
            }
            result => result,
        }
    }

    /// Queue a layout change on the existing Wayland connection. The caller flushes
    /// and dispatches it, then consumes the single result before making another change.
    #[cfg(feature = "qt-panel")]
    pub fn configure_static_display(
        &mut self,
        layouts: &[DisplayLayout],
    ) -> Result<(), &'static str> {
        if self.state.display_transaction.is_some() || self.state.display_result.is_some() {
            return Err("an output configuration is already pending");
        }
        let mut changes = Vec::with_capacity(layouts.len());
        for (index, layout) in layouts.iter().enumerate() {
            if layouts[..index]
                .iter()
                .any(|previous| previous.identity == layout.identity)
            {
                return Err("duplicate output identity");
            }
            let current = self
                .state
                .outputs
                .placement_target(&layout.identity)
                .ok_or("the requested output is unavailable")?;
            if !layout.placement.replica.is_empty()
                && (layout.placement.replica == layout.identity
                    || self
                        .state
                        .outputs
                        .placement_target(&layout.placement.replica)
                        .is_none())
            {
                return Err("the requested mirror source is unavailable");
            }
            if *current.1 != layout.placement {
                changes.push((current, &layout.placement));
            }
        }
        if changes.is_empty() {
            self.state.display_result = Some(Ok(()));
            return Ok(());
        }

        let handle = self.queue.handle();
        if self.output_manager.is_none() {
            self.output_manager = self.globals.bind(&handle, 13..=22, ()).ok();
        }
        let manager = self
            .output_manager
            .as_ref()
            .ok_or("KWin output management is unavailable")?;
        let request = manager.create_configuration(&handle, ());
        for ((device, current), desired) in changes {
            if current.position != desired.position {
                request.position(device, desired.position.0, desired.position.1);
            }
            if current.priority != desired.priority {
                request.set_priority(device, desired.priority);
            }
            if current.replica != desired.replica {
                request.set_replication_source(device, desired.replica.clone());
            }
        }
        request.apply();
        self.state.display_transaction = Some(DisplayTransaction {
            request,
            reason: None,
        });
        Ok(())
    }

    #[cfg(feature = "qt-panel")]
    pub fn take_static_display_result(&mut self) -> Option<Result<(), String>> {
        self.state.display_result.take()
    }

    #[cfg(feature = "qt-panel")]
    pub(crate) fn enable_desktop_input(
        &mut self,
        mode: DesktopInputMode,
    ) -> Result<(), Box<dyn Error>> {
        if self
            .state
            .desktop
            .as_ref()
            .is_none_or(|input| input.mode != mode)
        {
            // The inherited KWin input-method connection belongs to this provider.
            let handle = self.queue.handle();
            let device: KWinDesktopDevice = self.globals.bind(&handle, 5..=6, ())?;
            let keyboard = if mode != DesktopInputMode::Mirror {
                match self.globals.bind::<WlSeat, _, _>(&handle, 5..=9, ()) {
                    Ok(seat) => {
                        let keyboard = seat.get_keyboard(&handle, ());
                        Some((seat, keyboard))
                    }
                    Err(error) => {
                        device.destroy();
                        return Err(error.into());
                    }
                }
            } else {
                None
            };
            self.disable_desktop_input();
            self.state.desktop = Some(DesktopInput::new(mode, device, keyboard));
            if let Err(error) = self.flush() {
                self.state.desktop = None;
                return Err(error.into());
            }
        }
        Ok(())
    }

    #[cfg(feature = "qt-panel")]
    pub(crate) fn is_mirrored(&self) -> bool {
        self.state.outputs.is_mirrored()
    }

    #[cfg(feature = "qt-panel")]
    pub(crate) fn has_pc_keyboard(&self) -> bool {
        self.state
            .desktop
            .as_ref()
            .is_some_and(|input| input.mode != DesktopInputMode::Mirror)
    }

    #[cfg(feature = "qt-panel")]
    pub(crate) fn set_mirror_touchpad(&mut self, enabled: bool) -> bool {
        if self
            .state
            .desktop
            .as_ref()
            .is_some_and(|input| input.mode != DesktopInputMode::Mirror)
        {
            return false;
        }
        if enabled && self.is_mirrored() && self.editor_state().is_some() {
            self.enable_desktop_input(DesktopInputMode::Mirror).is_ok()
        } else {
            self.disable_desktop_input();
            false
        }
    }

    #[cfg(feature = "qt-panel")]
    pub(crate) fn disable_desktop_input(&mut self) {
        if self.state.desktop.take().is_some() {
            let _ = self.flush();
        }
    }

    #[cfg(feature = "qt-panel")]
    pub(crate) fn desktop_input(&mut self, event: impl FnOnce(&mut DesktopInput)) {
        if let Some(desktop) = self.state.desktop.as_mut() {
            event(desktop);
            let _ = self.flush();
        }
    }

    #[cfg(feature = "qt-panel")]
    pub(crate) fn disable_static_desktop_input(&mut self) {
        if self
            .state
            .desktop
            .as_ref()
            .is_some_and(|input| input.mode == DesktopInputMode::Static)
        {
            self.disable_desktop_input();
        }
    }

    #[cfg(feature = "qt-panel")]
    pub(crate) fn set_desktop_group(&mut self, group: u32) {
        self.desktop_group = group;
    }

    #[cfg(feature = "qt-panel")]
    pub(crate) fn desktop_keycaps(&mut self) -> Option<Vec<String>> {
        self.state
            .desktop
            .as_mut()?
            .group_keycaps(self.desktop_group)
    }

    pub fn blocking_dispatch(&mut self) -> Result<usize, DispatchError> {
        let count = self.queue.blocking_dispatch(&mut self.state)?;
        #[cfg(feature = "qt-panel")]
        self.reconcile_static_windows()?;
        Ok(count)
    }

    pub fn dispatch_pending(&mut self) -> Result<usize, DispatchError> {
        let count = self.queue.dispatch_pending(&mut self.state)?;
        #[cfg(feature = "qt-panel")]
        if count > 0 {
            self.reconcile_static_windows()?;
            if self.state.active.as_ref().is_some_and(|active| active.navigation_keyboard.is_some()) {
                self.queue.flush().map_err(DispatchError::Backend)?;
            }
        }
        Ok(count)
    }

    #[cfg(feature = "qt-panel")]
    pub(crate) fn set_keyboard_navigation(&mut self, enabled: bool, select: bool) {
        self.state.navigation = (enabled, select);
        if enabled
            && let Some(active) = self.state.active.as_mut()
            && active.effective_field() == FocusedField::Text
            && active.navigation_keyboard.is_none()
        {
            active.navigation_keyboard = Some(active.proxy.grab_keyboard(&self.queue.handle(), ()));
            let _ = self.flush();
        }
    }

    #[cfg(feature = "qt-panel")]
    pub(crate) fn take_navigation_events(&mut self) -> Vec<(FocusToken, i32, bool)> {
        std::mem::take(&mut self.state.navigation_events)
    }

    pub fn dock_panel(
        &mut self,
        surface: &WlSurface,
        output: &WlOutput,
    ) -> Result<(), Box<dyn Error>> {
        if self.panel.is_some() {
            return Err("an input panel is already attached".into());
        }
        let handle = self.queue.handle();
        if self.panel_manager.is_none() {
            self.panel_manager = Some(self.globals.bind(&handle, 1..=1, ())?);
        }
        let manager = self.panel_manager.as_ref().expect("input panel manager");
        let panel = manager.get_input_panel_surface(surface, &handle, ());
        panel.send_request(protocol::zwp_input_panel_surface_v1::Request::SetToplevel {
            output: output.clone(),
            position: Position::CenterBottom as u32,
        })?;
        self.panel = Some(panel);
        Ok(())
    }

    pub fn forget_panel(&mut self) {
        self.panel = None;
    }

    pub fn flush(&self) -> Result<(), WaylandError> {
        self.queue.flush()
    }

    pub fn current_focus(&self) -> Option<FocusToken> {
        self.state.active.as_ref().map(|active| active.focus)
    }

    #[cfg(feature = "qt-panel")]
    pub(crate) fn editor_commit(&self) -> Option<(FocusToken, u32)> {
        let focus = self.current_focus()?;
        Some((focus, self.state.context.commit_serial(focus)?))
    }

    pub fn editor_state(&self) -> Option<EditorState<'_>> {
        let active = self.state.active.as_ref()?;
        self.state.context.commit_serial(active.focus)?;
        Some(EditorState {
            field: active.effective_field(),
            auto_capitalization_hint: !active.manual_private && active.auto_capitalization_hint,
            surrounding: (active.effective_field() == FocusedField::Text)
                .then_some(active.surrounding.as_ref())
                .flatten(),
        })
    }

    #[cfg(feature = "qt-panel")]
    pub(crate) fn privacy_context(&self) -> (bool, bool) {
        self.state.active.as_ref()
            .filter(|active| self.state.context.commit_serial(active.focus).is_some())
            .map(|active| (active.field == FocusedField::Sensitive, active.manual_private))
            .unwrap_or_default()
    }

    // The override belongs to this activation, never to the next editor.
    #[cfg(feature = "qt-panel")]
    pub(crate) fn set_private_typing(&mut self, enabled: bool) -> bool {
        let Some(active) = self.state.active.as_mut() else {
            return false;
        };
        if active.field != FocusedField::Text || self.state.context.commit_serial(active.focus).is_none() {
            return false;
        }
        active.manual_private = enabled;
        if enabled {
            active.erase = None;
            active.surrounding = None;
        }
        true
    }

    #[cfg(feature = "qt-panel")]
    pub(crate) fn text_editor(&self) -> Option<TextEditor> {
        let active = self
            .state
            .active
            .as_ref()
            .filter(|active| active.effective_field() == FocusedField::Text)?;
        Some(TextEditor {
            focus: active.focus,
            serial: self.state.context.commit_serial(active.focus)?,
        })
    }

    #[cfg(feature = "qt-panel")]
    pub(crate) fn glide_editor(&self) -> Option<TextEditor> {
        self.state
            .active
            .as_ref()
            .filter(|active| active.glide_allowed)
            .and_then(|_| self.text_editor())
    }

    #[cfg(feature = "qt-panel")]
    pub(crate) fn touch_context(&self) -> Option<(&str, &str)> {
        if !self.touch_suggestions || self.terminal_editor() {
            return None;
        }
        // Use the same normal text purposes and privacy gate as glide.
        self.glide_editor()?;
        self.editor_state()?.surrounding?.touch_context()
    }

    pub fn commit_text(&self, focus: FocusToken, text: &str) -> Result<bool, InvalidId> {
        let Some(active) = &self.state.active else {
            return Ok(false);
        };
        let Some(serial) = self.state.context.commit_serial(focus) else {
            return Ok(false);
        };
        if text.as_bytes().contains(&0) {
            return Ok(false);
        }
        active
            .proxy
            .send_request(zwp_input_method_context_v1::Request::CommitString {
                serial,
                text: text.to_owned(),
            })?;
        Ok(true)
    }

    pub fn edit_text(
        &self,
        focus: FocusToken,
        commit: &str,
        preedit: &str,
        replacement_start: i32,
        replacement_length: i32,
    ) -> Result<bool, InvalidId> {
        use zwp_input_method_context_v1::Request;

        let Some(active) = &self.state.active else {
            return Ok(false);
        };
        let Some(serial) = self.state.context.commit_serial(focus) else {
            return Ok(false);
        };
        if commit.as_bytes().contains(&0) || preedit.as_bytes().contains(&0) {
            return Ok(false);
        }
        let replaces_text = replacement_start != 0 || replacement_length != 0;
        if replaces_text {
            let deletion = self
                .editor_state()
                .and_then(|editor| editor.surrounding)
                .and_then(|text| text.replacement(replacement_start, replacement_length));
            let Some(deletion) = deletion else {
                return Ok(false);
            };
            active.proxy.send_request(Request::DeleteSurroundingText {
                index: deletion.index,
                length: deletion.length,
            })?;
        }

        if replaces_text || !commit.is_empty() {
            active.proxy.send_request(Request::CommitString {
                serial,
                text: commit.to_owned(),
            })?;
        }
        if (commit.is_empty() && !replaces_text) || !preedit.is_empty() {
            active.proxy.send_request(Request::PreeditCursor {
                index: preedit.len().try_into().unwrap_or(i32::MAX),
            })?;
            active.proxy.send_request(Request::PreeditString {
                serial,
                text: preedit.to_owned(),
                commit: preedit.to_owned(),
            })?;
        }
        Ok(true)
    }

    #[cfg(feature = "qt-panel")]
    pub(crate) fn prepare_shortcuts(&mut self) -> Result<(), Box<dyn Error>> {
        if self.state.shortcut_keyboard.is_none() {
            let handle = self.queue.handle();
            let seat: WlSeat = self.globals.bind(&handle, 5..=9, ())?;
            let keyboard = seat.get_keyboard(&handle, ());
            self.state.shortcut_keyboard = Some((seat, keyboard));
            self.flush()?;
        }
        Ok(())
    }

    #[cfg(feature = "qt-panel")]
    pub(crate) fn shortcut(
        &self,
        focus: FocusToken,
        key: i32,
        label: &str,
        control: bool,
        alt: bool,
    ) -> bool {
        if !(control || alt) || self.text_editor().is_none_or(|editor| editor.focus != focus) {
            return false;
        }
        let keymap = self.state.shortcut_keycaps.get(self.desktop_group as usize);
        let Some((code, shift)) = shortcut_code(key, label, keymap.map(Vec::as_slice)) else {
            return false;
        };
        let Ok(device): Result<KWinDesktopDevice, _> = self.globals.bind(&self.queue.handle(), 5..=6, ()) else {
            return false;
        };
        device.authenticate("Uke Plasma Keyboard".into(), "On-screen keyboard shortcut".into());
        let modifiers = [(29, control), (56, alt), (42, shift)];
        for (code, enabled) in modifiers {
            if enabled {
                device.keyboard_key(code, 1);
            }
        }
        device.keyboard_key(code, 1);
        device.keyboard_key(code, 0);
        for (code, enabled) in modifiers.into_iter().rev() {
            if enabled {
                device.keyboard_key(code, 0);
            }
        }
        device.destroy();
        self.flush().is_ok()
    }

    pub fn send_key(&self, focus: FocusToken, sym: u32, pressed: bool) -> Result<bool, InvalidId> {
        let Some(active) = &self.state.active else {
            return Ok(false);
        };
        let Some(serial) = self.state.context.commit_serial(focus) else {
            return Ok(false);
        };
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u32;
        active
            .proxy
            .send_request(zwp_input_method_context_v1::Request::Keysym {
                serial,
                time,
                sym,
                state: u32::from(pressed),
                modifiers: 0,
            })?;
        Ok(true)
    }
}

#[cfg(feature = "qt-panel")]
fn shortcut_code(key: i32, label: &str, keycaps: Option<&[String]>) -> Option<(u32, bool)> {
    // Qt function keys are independent of the active XKB layout.
    let code = match key {
        0x0100_0001 => 15,  // Tab
        0x0100_0003 => 14,  // Backspace
        0x0100_0004 | 0x0100_0005 => 28, // Return / Enter
        0x0100_0007 => 111, // Delete
        0x0100_0010 => 102, // Home
        0x0100_0011 => 107, // End
        0x0100_0012 => 105, // Left
        0x0100_0013 => 103, // Up
        0x0100_0014 => 106, // Right
        0x0100_0015 => 108, // Down
        0x20 => 57,        // Space
        _ => {
            if label.is_empty() {
                return None;
            }
            let keys = keycaps?;
            let lower = label.to_lowercase();
            return keys
                .chunks_exact(4)
                .position(|levels| !levels[0].is_empty() && levels[0].to_lowercase() == lower)
                .map(|position| (position as u32, false))
                .or_else(|| {
                    keys.chunks_exact(4)
                        .position(|levels| levels[1] == label)
                        .map(|position| (position as u32, true))
                });
        }
    };
    Some((code, false))
}

#[cfg(all(test, feature = "qt-panel"))]
mod shortcut_tests {
    use super::shortcut_code;

    #[test]
    fn shortcut_uses_active_keycap_instead_of_a_fixed_latin_position() {
        let mut caps = vec![String::new(); 48 * 4];
        caps[46 * 4] = "ğ".into();
        caps[46 * 4 + 1] = "Ğ".into();
        caps[47 * 4] = "8".into();
        caps[47 * 4 + 1] = "*".into();
        assert_eq!(shortcut_code(0, "Ğ", Some(&caps)), Some((46, false)));
        assert_eq!(shortcut_code(0, "*", Some(&caps)), Some((47, true)));
        assert_eq!(shortcut_code(0, "@", Some(&caps)), None);
    }

    #[test]
    fn navigation_codes_are_independent_of_the_layout() {
        assert_eq!(shortcut_code(0x0100_0010, "", None), Some((102, false)));
        assert_eq!(shortcut_code(0x0100_0011, "", None), Some((107, false)));
        assert_eq!(shortcut_code(0, "", None), None);
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _state: &mut Self,
        _registry: &WlRegistry,
        _event: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _queue: &QueueHandle<Self>,
    ) {
        #[cfg(feature = "qt-panel")]
        if let Some(placement) = &mut _state.window_placement {
            use wayland_client::protocol::wl_registry::Event;
            match _event {
                Event::Global {
                    name,
                    interface,
                    version,
                } if interface == "wl_output" && version >= 4 => {
                    placement.add_output(name, || _registry.bind(name, 4, _queue, name));
                }
                Event::GlobalRemove { name } => placement.remove_output(name),
                _ => (),
            }
        }
    }
}

#[cfg(feature = "qt-panel")]
impl Dispatch<WlOutput, u32> for State {
    fn event(
        state: &mut Self,
        _: &WlOutput,
        event: <WlOutput as Proxy>::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let Some(placement) = &mut state.window_placement
            && let wayland_client::protocol::wl_output::Event::Name { name } = event
        {
            placement.name_output(*id, name);
        }
    }
}

#[cfg(feature = "qt-panel")]
impl Dispatch<OrgKdePlasmaWindowManagement, ()> for State {
    fn event(
        state: &mut Self,
        manager: &OrgKdePlasmaWindowManagement,
        event: org_kde_plasma_window_management::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let org_kde_plasma_window_management::Event::WindowWithUuid { uuid, .. } = event {
            if !*GREETER {
                manager.get_window_by_uuid(uuid.clone(), queue, terminal::Application::default());
            }
            if let Some(placement) = &mut state.window_placement {
                placement.watch(uuid, |id| {
                    manager.get_window_by_uuid(id.into(), queue, String::from(id))
                });
            }
        }
    }
}

#[cfg(feature = "qt-panel")]
impl Dispatch<OrgKdePlasmaStackingOrder, OrgKdePlasmaWindowManagement> for State {
    fn event(
        state: &mut Self,
        order: &OrgKdePlasmaStackingOrder,
        event: org_kde_plasma_stacking_order::Event,
        manager: &OrgKdePlasmaWindowManagement,
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let Some(placement) = &mut state.window_placement
            && placement.snapshot.as_ref() == Some(order)
        {
            match event {
                org_kde_plasma_stacking_order::Event::Window { uuid } => {
                    placement.watch(uuid, |id| {
                        manager.get_window_by_uuid(id.into(), queue, String::from(id))
                    });
                }
                org_kde_plasma_stacking_order::Event::Done => placement.snapshot = None,
            }
        }
    }
}

#[cfg(feature = "qt-panel")]
impl Dispatch<OrgKdePlasmaWindow, String> for State {
    fn event(
        state: &mut Self,
        window: &OrgKdePlasmaWindow,
        event: org_kde_plasma_window::Event,
        uuid: &String,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let Some(placement) = &mut state.window_placement {
            placement.window_event(uuid, window, event);
        }
    }
}

wayland_client::delegate_noop!(State: ignore ZwpInputPanelV1);
wayland_client::delegate_noop!(State: ignore ZwpInputPanelSurfaceV1);
#[cfg(feature = "qt-panel")]
wayland_client::delegate_noop!(State: ignore WlCompositor);
#[cfg(feature = "qt-panel")]
wayland_client::delegate_noop!(State: ignore WlRegion);
#[cfg(feature = "qt-panel")]
wayland_client::delegate_noop!(State: ignore ExtBackgroundEffectSurfaceV1);

#[cfg(feature = "qt-panel")]
impl Dispatch<ExtBackgroundEffectManagerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ExtBackgroundEffectManagerV1,
        event: ext_background_effect_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let ext_background_effect_manager_v1::Event::Capabilities { flags } = event;
        state.blur_available = u32::from(flags) & 1 != 0;
    }
}
#[cfg(feature = "qt-panel")]
wayland_client::delegate_noop!(State: ignore KWinDesktopDevice);
#[cfg(feature = "qt-panel")]
wayland_client::delegate_noop!(State: ignore WlSeat);
#[cfg(feature = "qt-panel")]
wayland_client::delegate_noop!(State: ignore KdeOutputManagementV2);

#[cfg(feature = "qt-panel")]
impl Dispatch<KdeOutputConfigurationV2, ()> for State {
    fn event(
        state: &mut Self,
        configuration: &KdeOutputConfigurationV2,
        event: kde_output_configuration_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(transaction) = state
            .display_transaction
            .as_mut()
            .filter(|pending| &pending.request == configuration)
        else {
            return;
        };
        let result = match event {
            kde_output_configuration_v2::Event::FailureReason { reason } => {
                transaction.reason = Some(reason);
                return;
            }
            kde_output_configuration_v2::Event::Applied => Ok(()),
            kde_output_configuration_v2::Event::Failed => Err(transaction
                .reason
                .take()
                .unwrap_or_else(|| "KWin refused the output configuration".into())),
        };
        configuration.destroy();
        state.display_transaction = None;
        state.display_result = Some(result);
        state.display_generation = state.display_generation.wrapping_add(1);
    }
}

#[cfg(feature = "qt-panel")]
impl Dispatch<KdeOutputDeviceRegistryV2, ()> for State {
    fn event(
        state: &mut Self,
        _: &KdeOutputDeviceRegistryV2,
        event: kde_output_device_registry_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            kde_output_device_registry_v2::Event::Output { output } => {
                state.outputs.add(output);
            }
            kde_output_device_registry_v2::Event::Finished => state.outputs.clear(),
        }
    }

    wayland_client::event_created_child!(State, KdeOutputDeviceRegistryV2, [
        kde_output_device_registry_v2::EVT_OUTPUT_OPCODE => (KdeOutputDeviceV2, ())
    ]);
}

#[cfg(feature = "qt-panel")]
impl Dispatch<KdeOutputDeviceV2, ()> for State {
    fn event(
        state: &mut Self,
        device: &KdeOutputDeviceV2,
        event: kde_output_device_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, kde_output_device_v2::Event::Removed) {
            state.outputs.remove(&device.id());
            device.release();
        } else {
            state.outputs.update(&device.id(), event);
        }
    }

    wayland_client::event_created_child!(State, KdeOutputDeviceV2, [
        kde_output_device_v2::EVT_MODE_OPCODE => (KdeOutputDeviceModeV2, ())
    ]);
}

#[cfg(feature = "qt-panel")]
impl Dispatch<KdeOutputDeviceModeV2, ()> for State {
    fn event(
        state: &mut Self,
        mode: &KdeOutputDeviceModeV2,
        event: kde_output_device_mode_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            kde_output_device_mode_v2::Event::Size { width, height } => {
                state.outputs.mode_size(mode.id(), width, height);
            }
            kde_output_device_mode_v2::Event::Removed => {
                state.outputs.remove_mode(&mode.id());
                if mode.version() >= 26 {
                    mode.release();
                }
            }
            _ => (),
        }
    }
}

#[cfg(feature = "qt-panel")]
impl Dispatch<WlKeyboard, ()> for State {
    fn event(
        state: &mut Self,
        keyboard: &WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let Some(active) = state.active.as_ref().filter(|active| {
            active.navigation_keyboard.as_ref() == Some(keyboard)
        }) {
            match event {
                wl_keyboard::Event::Modifiers {
                    serial, mods_depressed, mods_latched, mods_locked, group,
                } => {
                    state.navigation_modifiers = mods_depressed | mods_latched;
                    active.proxy.modifiers(serial, mods_depressed, mods_latched, mods_locked, group);
                }
                wl_keyboard::Event::Key { serial, time, key, state: key_state } => {
                    let key_state: u32 = key_state.into();
                    let qt_key = match key {
                        105 => Some(0x0100_0012), // Left
                        103 => Some(0x0100_0013), // Up
                        106 => Some(0x0100_0014), // Right
                        108 => Some(0x0100_0015), // Down
                        28 | 96 => Some(0x0100_0004), // Return or keypad Enter
                        _ => None,
                    };
                    let captured = match (key_state, qt_key) {
                        (0, _) => state.navigation_held.remove(&key),
                        (1, Some(qt_key))
                            if state.navigation.0
                                && state.navigation_modifiers == 0
                                && active.effective_field() == FocusedField::Text
                                && (qt_key != 0x0100_0004 || state.navigation.1) =>
                        {
                            state.navigation_held.insert(key);
                            true
                        }
                        (2, _) => state.navigation_held.contains(&key),
                        _ => false,
                    };
                    if !captured {
                        active.proxy.key(serial, time, key, key_state);
                    } else if state.navigation.0
                        && active.effective_field() == FocusedField::Text
                        && let Some(qt_key) = qt_key
                    {
                        state.navigation_events.push((active.focus, qt_key, key_state != 0));
                    }
                }
                _ => (),
            }
            return;
        }
        if let wl_keyboard::Event::Keymap { format, fd, size } = event
            && format == wayland_client::WEnum::Value(wl_keyboard::KeymapFormat::XkbV1)
        {
            if state.shortcut_keyboard.as_ref().is_some_and(|(_, owned)| owned == keyboard) {
                state.shortcut_keycaps = read_keycaps(fd, size).unwrap_or_default();
            } else if let Some(desktop) = state.desktop.as_mut().filter(|desktop| {
                desktop
                    .keyboard
                    .as_ref()
                    .is_some_and(|(_, owned)| owned == keyboard)
            })
            {
                desktop.update_keymap(fd, size);
            }
        }
    }
}

impl Dispatch<ZwpInputMethodV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwpInputMethodV1,
        event: zwp_input_method_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_input_method_v1::Event::Activate { id } => {
                state.active = Some(ActiveContext {
                    #[cfg(feature = "qt-panel")]
                    erase: None,
                    focus: state.context.activate(),
                    proxy: id,
                    // Surrounding text can precede the first content hint.
                    field: if *GREETER { FocusedField::Sensitive } else { FocusedField::Unknown },
                    manual_private: false,
                    auto_capitalization_hint: false,
                    #[cfg(feature = "qt-panel")]
                    glide_allowed: false,
                    #[cfg(feature = "qt-panel")]
                    purpose: 0,
                    #[cfg(feature = "qt-panel")]
                    navigation_keyboard: None,
                    surrounding: None,
                });
            }
            zwp_input_method_v1::Event::Deactivate { context } => {
                if state
                    .active
                    .as_ref()
                    .is_some_and(|active| active.proxy == context)
                    && let Some(active) = state.active.take()
                {
                    state.context.deactivate(active.focus);
                    #[cfg(feature = "qt-panel")]
                    {
                        state.navigation_held.clear();
                        state.navigation_events.clear();
                        state.navigation_modifiers = 0;
                    }
                }
                context.destroy();
            }
        }
    }

    wayland_client::event_created_child!(State, ZwpInputMethodV1, [
        zwp_input_method_v1::EVT_ACTIVATE_OPCODE => (ZwpInputMethodContextV1, ())
    ]);
}

impl Dispatch<ZwpInputMethodContextV1, ()> for State {
    fn event(
        state: &mut Self,
        proxy: &ZwpInputMethodContextV1,
        event: zwp_input_method_context_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_input_method_context_v1::Event;

        let Some(active) = state
            .active
            .as_mut()
            .filter(|active| &active.proxy == proxy)
        else {
            return;
        };
        match event {
            Event::SurroundingText {
                text,
                cursor,
                anchor,
            } => {
                if active.effective_field() != FocusedField::Sensitive {
                    let next = SurroundingText::new(text, cursor, anchor);
                    #[cfg(feature = "qt-panel")]
                    if let Some(watch) = &mut active.erase {
                        watch.updated(next == active.surrounding);
                    }
                    active.surrounding = next;
                }
            }
            Event::ContentType { hint, purpose } => {
                active.field = FocusedField::from_content(*GREETER, hint, purpose);
                active.auto_capitalization_hint = active.field == FocusedField::Text && hint & 0x04 != 0;
                if active.effective_field() != FocusedField::Text {
                    #[cfg(feature = "qt-panel")]
                    { active.erase = None; }
                    active.surrounding = None;
                }
                #[cfg(feature = "qt-panel")]
                {
                    active.purpose = purpose;
                    active.glide_allowed =
                        active.field == FocusedField::Text && matches!(purpose, 0 | 1 | 7);
                }
            }
            Event::CommitState { serial } => {
                if active.effective_field() != FocusedField::Text {
                    active.surrounding = None;
                }
                state.context.set_serial(active.focus, serial);
            }
            Event::Reset => {
                active.surrounding = None;
                #[cfg(feature = "qt-panel")]
                { active.erase = None; }
            }
            _ => {}
        }
    }
}
