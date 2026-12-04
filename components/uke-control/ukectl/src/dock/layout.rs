// SPDX-License-Identifier: MIT

use std::cmp::Reverse;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Mode {
    pub(super) id: String,
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) refresh: f64,
    pub(super) preferred: bool,
}

impl Mode {
    pub(super) fn valid(&self) -> bool {
        !self.id.is_empty()
            && self.id.len() <= 128
            && (1..=16_384).contains(&self.width)
            && (1..=16_384).contains(&self.height)
            && self.refresh.is_finite()
            && self.refresh > 0.0
    }
}

#[derive(Clone, Debug)]
pub(super) struct Output {
    pub(super) name: String,
    pub(super) identity: Vec<u8>,
    pub(super) builtin: bool,
    pub(super) enabled: bool,
    pub(super) priority: u32,
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) transform: u32,
    pub(super) scale: f64,
    pub(super) mode: String,
    pub(super) underscan: Option<bool>,
    pub(super) color_mode: Option<u32>,
    pub(super) modes: Vec<Mode>,
}

impl Output {
    pub(super) fn new(name: String, identity: Vec<u8>, builtin: bool) -> Self {
        Self {
            name, identity, builtin, enabled: false, priority: 0,
            x: 0, y: 0, transform: 0, scale: 1.0, mode: String::new(),
            underscan: None, color_mode: None, modes: Vec::new(),
        }
    }

    fn current_mode(&self) -> Option<&Mode> {
        self.modes.iter().find(|mode| mode.id == self.mode)
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Layout {
    pub(super) serial: u32,
    pub(super) layout_mode: u32,
    pub(super) outputs: Vec<Output>,
}

pub(super) struct Dock {
    pub(super) identity: [Vec<u8>; 2],
    pub(super) target: Layout,
}

fn best_mode(output: &Output, high: bool) -> Option<&Mode> {
    let mut best: Option<&Mode> = None;
    for mode in output.modes.iter().filter(|mode| mode.valid()) {
        let acceptable = if high {
            let limit = if mode.width > 2560 { 60.1 } else { 75.1 };
            mode.width >= 2560 && mode.height >= 1440 && (59.0..=limit).contains(&mode.refresh)
        } else {
            mode.width <= 1920 && mode.height <= 1080 && mode.refresh <= 60.1
        };
        if acceptable && best.is_none_or(|current| {
            (mode.width, mode.height, mode.refresh, high && mode.preferred)
                > (current.width, current.height, current.refresh, high && current.preferred)
        }) {
            best = Some(mode);
        }
    }
    best
}

fn arrange(layout: &mut Layout) -> Option<()> {
    let mut x = 0i32;
    for output in layout.outputs.iter_mut().filter(|output| output.enabled) {
        output.x = x;
        output.y = 0;
        if let Some(mode) = output.current_mode() {
            let width = if output.transform % 2 == 0 { mode.width } else { mode.height };
            let scale = if layout.layout_mode == 2 { 1.0 } else { output.scale };
            if !(0.5..=8.0).contains(&scale) {
                return None;
            }
            x = x.checked_add((f64::from(width) / scale).round() as i32)?;
        }
    }
    Some(())
}

pub(super) fn plan(current: &Layout) -> Option<Dock> {
    if current.outputs.len() != 3 || current.outputs.iter().filter(|output| output.builtin).count() != 1 {
        return None;
    }
    let mut target = current.clone();
    target.outputs.sort_by(|left, right| {
        let key = |output: &Output| (output.builtin, Reverse(output.enabled),
            if output.enabled { output.priority } else { 0 }, output.x, output.y);
        key(left).cmp(&key(right)).then_with(|| left.name.cmp(&right.name))
    });
    let [first, second, panel] = target.outputs.as_mut_slice() else { return None; };
    if !first.name.starts_with("DP-") || !second.name.starts_with("DP-") {
        return None;
    }
    let first_mode = best_mode(first, true)?;
    let second_mode = best_mode(second, true)?;
    if first_mode.width <= 2560 && second_mode.width <= 2560 {
        return None;
    }
    let mut identity = [first.identity.clone(), second.identity.clone()];
    identity.sort();
    first.mode = first_mode.id.clone();
    second.mode = second_mode.id.clone();
    first.enabled = true;
    second.enabled = true;
    first.priority = 1;
    second.priority = 2;
    panel.enabled = false;
    panel.priority = 0;
    arrange(&mut target)?;
    Some(Dock { identity, target })
}

pub(super) fn fallbacks(target: &Layout, current: &Layout) -> Vec<Layout> {
    let [primary, secondary, _] = target.outputs.as_slice() else { return Vec::new(); };
    let mut active = current.outputs.iter().filter(|output| !output.builtin && output.enabled);
    if let Some(working) = active.next() {
        if active.next().is_some() || working.name != primary.name || working.current_mode().is_none() {
            return Vec::new();
        }
        let Some(mode) = best_mode(secondary, false) else { return Vec::new(); };
        let mut safe = target.clone();
        safe.outputs[0].mode.clone_from(&working.mode);
        safe.outputs[1].mode.clone_from(&mode.id);
        return arrange(&mut safe).map(|()| safe).into_iter().collect();
    }

    let mut result = Vec::new();
    for index in [1, 0] {
        if let Some(mode) = best_mode(&target.outputs[index], false) {
            let mut safe = target.clone();
            safe.outputs[index].mode.clone_from(&mode.id);
            if arrange(&mut safe).is_some() {
                result.push(safe);
            }
        }
    }
    if let Some(mode) = best_mode(primary, false) {
        let mut safe = target.clone();
        safe.outputs[0].mode.clone_from(&mode.id);
        safe.outputs[1].enabled = false;
        safe.outputs[1].priority = 0;
        if arrange(&mut safe).is_some() {
            result.push(safe);
        }
    }
    result
}

pub(super) fn same_outputs(left: &Layout, right: &Layout) -> bool {
    left.outputs.len() == right.outputs.len() && left.outputs.iter().all(|output| {
        right.outputs.iter().any(|other| output.name == other.name && output.identity == other.identity)
    })
}

pub(super) fn same_configuration(left: &Layout, right: &Layout) -> bool {
    left.layout_mode == right.layout_mode && same_outputs(left, right)
        && left.outputs.iter().all(|output| {
            right.outputs.iter().find(|other| other.name == output.name).is_some_and(|other| {
                output.enabled == other.enabled && (!output.enabled
                    || (output.mode == other.mode && output.x == other.x && output.y == other.y
                        && (output.priority == 1) == (other.priority == 1)
                        && output.transform == other.transform
                        && (output.scale - other.scale).abs() <= 0.001))
            })
        })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in crate::dock) fn output(name: &str, builtin: bool, enabled: bool, priority: u32) -> Output {
        let mut output = Output::new(name.into(), name.as_bytes().into(), builtin);
        output.enabled = enabled;
        output.priority = priority;
        output.mode = "fhd".into();
        output.modes = [
            ("fhd", 1920, 1080, 60.0),
            ("qhd75", 2560, 1440, 74.997),
            ("uhd60", 3840, 2160, 59.94),
        ].into_iter().map(|(id, width, height, refresh)| Mode {
            id: id.into(), width, height, refresh, preferred: false,
        }).collect();
        output
    }

    #[test]
    fn retains_the_working_external_and_restores_only_the_same_configuration() {
        let mut open = Layout { outputs: vec![
            output("DSI-1", true, true, 1),
            output("DP-2", false, false, 0),
            output("DP-3", false, true, 2),
        ], ..Layout::default() };
        open.outputs[1].modes.pop();
        let dock = plan(&open).unwrap();
        let [first, second, panel] = dock.target.outputs.as_slice() else { panic!("dock shape") };
        assert_eq!((&*first.name, first.priority, &*first.mode), ("DP-3", 1, "uhd60"));
        assert_eq!((&*second.mode, second.x), ("qhd75", 3840));
        assert!(!panel.enabled);
        let fallback = fallbacks(&dock.target, &open);
        assert_eq!(fallback.len(), 1);
        assert_eq!((&*fallback[0].outputs[0].mode, &*fallback[0].outputs[1].mode), ("fhd", "fhd"));
        assert!(fallbacks(&dock.target, &dock.target).is_empty());
        assert!(same_outputs(&open, &dock.target));
        assert!(!same_configuration(&open, &dock.target));

        let mut replacement = dock.target.clone();
        replacement.outputs[0].identity = b"another monitor".to_vec();
        assert!(!same_outputs(&replacement, &dock.target));
        let mut reversed = dock.target.clone();
        reversed.outputs.reverse();
        assert!(same_configuration(&reversed, &dock.target));
        reversed.outputs.last_mut().unwrap().priority = 2;
        assert!(!same_configuration(&reversed, &dock.target));
    }

    #[test]
    fn tries_safe_modes_in_order_and_preserves_rotated_scaled_width() {
        let mut open = Layout { outputs: vec![
            output("DSI-1", true, true, 1),
            output("DP-2", false, false, 0),
            output("DP-3", false, false, 0),
        ], ..Layout::default() };
        open.outputs[1].scale = 1.5;
        open.outputs[1].transform = 1;
        open.outputs[1].modes.push(Mode {
            id: "uhd120".into(), width: 3840, height: 2160, refresh: 120.0, preferred: true,
        });
        let dock = plan(&open).unwrap();
        assert_eq!(dock.target.outputs[0].mode, "uhd60");
        assert_eq!(dock.target.outputs[1].x, 1440);
        let safe = fallbacks(&dock.target, &open);
        assert_eq!(safe.len(), 3);
        assert_eq!(safe[0].outputs[1].mode, "fhd");
        assert_eq!(safe[1].outputs[0].mode, "fhd");
        assert!(safe[2].outputs[0].enabled && !safe[2].outputs[1].enabled && !safe[2].outputs[2].enabled);
        open.layout_mode = 2;
        assert_eq!(plan(&open).unwrap().target.outputs[1].x, 2160);
        open.outputs[1].modes.truncate(2);
        open.outputs[2].modes.truncate(2);
        assert!(plan(&open).is_none());
    }
}
