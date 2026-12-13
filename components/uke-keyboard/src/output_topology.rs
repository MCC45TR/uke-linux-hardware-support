use std::collections::HashMap;

use wayland_client::Proxy;
use wayland_client::backend::ObjectId;

use crate::static_laptop::{DisplayLayout, DisplayPlacement, DisplayScreen, ScreenRectangle};

pub(crate) mod protocol {
    pub(super) mod __interfaces {
        use wayland_client::backend as wayland_backend;
        wayland_scanner::generate_interfaces!("protocols/kde-output-device-v2.xml");
    }

    use self::__interfaces::*;
    use wayland_client;
    wayland_scanner::generate_client_code!("protocols/kde-output-device-v2.xml");
}

pub(crate) mod configuration {
    use super::protocol::{kde_output_device_mode_v2, kde_output_device_v2};
    use wayland_client;

    mod __interfaces {
        use super::super::protocol::__interfaces::*;
        use wayland_client::backend as wayland_backend;
        wayland_scanner::generate_interfaces!("protocols/kde-output-management-v2.xml");
    }

    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("protocols/kde-output-management-v2.xml");
}

use protocol::kde_output_device_v2::{Event, KdeOutputDeviceV2};

#[derive(Clone, Default, PartialEq)]
struct Output {
    enabled: bool,
    uuid: String,
    name: String,
    placement: DisplayPlacement,
    mode: Option<ObjectId>,
    scale: Option<f64>,
    transform: i32,
}

struct OutputState {
    proxy: KdeOutputDeviceV2,
    pending: Output,
    committed: Option<Output>,
}

#[derive(Default)]
struct OutputMode {
    device: Option<ObjectId>,
    size: Option<(i32, i32)>,
}

#[derive(Default)]
pub(crate) struct OutputTopology {
    devices: HashMap<ObjectId, OutputState>,
    modes: HashMap<ObjectId, OutputMode>,
    generation: u64,
}

impl OutputTopology {
    pub(crate) fn add(&mut self, proxy: KdeOutputDeviceV2) {
        self.devices.insert(
            proxy.id(),
            OutputState {
                proxy,
                pending: Output::default(),
                committed: None,
            },
        );
    }

    pub(crate) fn remove(&mut self, id: &ObjectId) {
        self.devices.remove(id);
        self.modes
            .retain(|_, mode| mode.device.as_ref() != Some(id));
        self.generation = self.generation.wrapping_add(1);
    }

    pub(crate) fn clear(&mut self) {
        self.devices.clear();
        self.modes.clear();
        self.generation = self.generation.wrapping_add(1);
    }

    pub(crate) fn update(&mut self, id: &ObjectId, event: Event) {
        let Some(device) = self.devices.get_mut(id) else {
            return;
        };
        match event {
            Event::Enabled { enabled } => device.pending.enabled = enabled == 1,
            Event::Uuid { uuid } => device.pending.uuid = uuid,
            Event::Name { name } => device.pending.name = name,
            Event::Geometry {
                x, y, transform, ..
            } => {
                device.pending.placement.position = (x, y);
                device.pending.transform = transform;
            }
            Event::CurrentMode { mode } => device.pending.mode = Some(mode.id()),
            Event::Mode { mode } => {
                self.modes.entry(mode.id()).or_default().device = Some(id.clone())
            }
            Event::Scale { factor } => device.pending.scale = Some(factor),
            Event::Priority { priority } => device.pending.placement.priority = priority,
            Event::ReplicationSource { source } => device.pending.placement.replica = source,
            Event::Done if device.committed.as_ref() != Some(&device.pending) => {
                device.committed = Some(device.pending.clone());
                self.generation = self.generation.wrapping_add(1);
            }
            _ => (),
        }
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    pub(crate) fn active_output(&self, name: &str) -> bool {
        self.devices.values().filter_map(|device| device.committed.as_ref())
            .any(|output| output.enabled && output.name == name)
    }

    pub(crate) fn mode_size(&mut self, mode: ObjectId, width: i32, height: i32) {
        self.modes.entry(mode).or_default().size = Some((width, height));
    }

    pub(crate) fn remove_mode(&mut self, mode: &ObjectId) {
        self.modes.remove(mode);
    }

    pub(crate) fn display_screens(&self) -> Option<Vec<DisplayScreen>> {
        let mut screens = Vec::with_capacity(self.devices.len());
        for device in self.devices.values() {
            let output = device.committed.as_ref()?;
            if !output.enabled {
                continue;
            }
            if output.uuid.is_empty() || output.name.is_empty() {
                return None;
            }
            screens.push(DisplayScreen {
                name: output.name.clone(),
                layout: DisplayLayout {
                    identity: output.uuid.clone(),
                    placement: output.placement.clone(),
                },
                geometry: self.geometry(output)?,
            });
        }
        screens.sort_unstable_by(|left, right| left.name.cmp(&right.name));
        Some(screens)
    }

    pub(crate) fn independent_geometry(&self, screen: &DisplayScreen) -> Option<ScreenRectangle> {
        let (_, output) = self.enabled_output(|output| {
            output.uuid == screen.layout.identity
                && output.name == screen.name
                && output.placement.replica.is_empty()
        })?;
        self.geometry(output)
    }

    fn geometry(&self, output: &Output) -> Option<ScreenRectangle> {
        let pixels = self.modes.get(output.mode.as_ref()?)?.size?;
        let (width, height) = logical_size(pixels, output.scale.unwrap_or(1.0), output.transform)?;
        Some(ScreenRectangle {
            x: output.placement.position.0,
            y: output.placement.position.1,
            width,
            height,
        })
    }

    pub(crate) fn display_layout<const N: usize>(
        &self,
        names: [&str; N],
    ) -> Option<[DisplayLayout; N]> {
        let mut layout = Vec::with_capacity(N);
        for name in names {
            let (_, output) = self.enabled_output(|output| output.name == name)?;
            layout.push(DisplayLayout {
                identity: output.uuid.clone(),
                placement: output.placement.clone(),
            });
        }
        layout.try_into().ok()
    }

    pub(crate) fn placement_target(
        &self,
        uuid: &str,
    ) -> Option<(&KdeOutputDeviceV2, &DisplayPlacement)> {
        let (device, output) = self.enabled_output(|output| output.uuid == uuid)?;
        Some((&device.proxy, &output.placement))
    }

    fn enabled_output(
        &self,
        matching: impl Fn(&Output) -> bool,
    ) -> Option<(&OutputState, &Output)> {
        let mut matches = self.devices.values().filter_map(|entry| {
            let output = entry.committed.as_ref()?;
            (output.enabled && !output.uuid.is_empty() && matching(output))
                .then_some((entry, output))
        });
        let entry = matches.next()?;
        matches.next().is_none().then_some(entry)
    }

    pub(crate) fn is_mirrored(&self) -> bool {
        // Wait for each announced output to have a complete state. Only one
        // logical desktop may be active, so the panel stays on the shared
        // touchscreen desktop even when focus follows a mouse click.
        if self
            .devices
            .values()
            .any(|device| device.committed.is_none())
        {
            return false;
        }
        one_mirrored_desktop(
            self.devices
                .values()
                .filter_map(|device| device.committed.as_ref()),
        )
    }
}

fn logical_size(
    (mut width, mut height): (i32, i32),
    scale: f64,
    transform: i32,
) -> Option<(u32, u32)> {
    if width <= 0
        || height <= 0
        || !scale.is_finite()
        || scale <= 0.0
        || !(0..=7).contains(&transform)
    {
        return None;
    }
    if transform % 2 == 1 {
        std::mem::swap(&mut width, &mut height);
    }
    let width = (f64::from(width) / scale).ceil();
    let height = (f64::from(height) / scale).ceil();
    (width <= f64::from(u32::MAX) && height <= f64::from(u32::MAX))
        .then_some((width as u32, height as u32))
}

fn one_mirrored_desktop<'a>(outputs: impl Iterator<Item = &'a Output> + Clone) -> bool {
    let enabled = outputs.filter(|output| output.enabled);
    let Some(source) = enabled
        .clone()
        .find(|output| output.placement.replica.is_empty())
    else {
        return false;
    };
    if source.uuid.is_empty() {
        return false;
    }
    let mut replicas = enabled
        .filter(|output| !std::ptr::eq(*output, source))
        .peekable();
    replicas.peek().is_some()
        && replicas.all(|replica| {
            !replica.uuid.is_empty()
                && replica.uuid != source.uuid
                && replica.placement.replica == source.uuid
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_the_rotated_logical_extent_at_fractional_scale() {
        assert_eq!(logical_size((3200, 2136), 2.5, 0), Some((1280, 855)));
        assert_eq!(logical_size((3200, 2136), 2.5, 5), Some((855, 1280)));
        assert_eq!(logical_size((1280, 720), 1.0, 2), Some((1280, 720)));
        assert_eq!(logical_size((1280, 720), 0.0, 2), None);
        assert_eq!(logical_size((1280, 720), 1.0, 8), None);
    }

    fn output(uuid: &str, source: &str, enabled: bool) -> Output {
        Output {
            enabled,
            uuid: uuid.into(),
            placement: DisplayPlacement {
                replica: source.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn follows_the_shared_output_in_either_mirror_direction() {
        let mut outputs = [
            output("tablet", "", true),
            output("display", "tablet", true),
        ];
        assert!(one_mirrored_desktop(outputs.iter()));
        outputs[0].placement.replica = "display".into();
        outputs[1].placement.replica.clear();
        assert!(one_mirrored_desktop(outputs.iter()));
    }

    #[test]
    fn keeps_the_normal_policy_for_extended_or_incomplete_layouts() {
        let source = output("tablet", "", true);
        for other in [
            output("display", "", true),
            output("display", "tablet", false),
            output("display", "gone", true),
            output("tablet", "tablet", true),
        ] {
            assert!(!one_mirrored_desktop([source.clone(), other].iter()));
        }
        let mixed = [
            source,
            output("display", "tablet", true),
            output("other", "", true),
        ];
        assert!(!one_mirrored_desktop(mixed.iter()));
    }
}
