use super::ScreenRectangle;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DisplayPlacement {
    pub position: (i32, i32),
    pub priority: u32,
    pub replica: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayLayout {
    pub identity: String,
    pub placement: DisplayPlacement,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayScreen {
    pub name: String,
    pub layout: DisplayLayout,
    pub geometry: ScreenRectangle,
}

pub struct StaticDisplayPlan {
    pub tablet: DisplayScreen,
    pub external: DisplayScreen,
    original: Vec<DisplayLayout>,
    requested: Vec<DisplayLayout>,
}

impl StaticDisplayPlan {
    pub fn new(screens: &[DisplayScreen], tablet_name: &str) -> Option<Self> {
        if screens.iter().enumerate().any(|(index, screen)| {
            screen.layout.identity.is_empty()
                || screen.layout.placement.priority == 0
                || screens[..index].iter().any(|previous| {
                    previous.name == screen.name
                        || previous.layout.identity == screen.layout.identity
                })
        }) {
            return None;
        }
        let tablet = screens.iter().find(|screen| screen.name == tablet_name)?;
        let external = screens
            .iter()
            .filter(|screen| screen.name != tablet_name)
            .min_by_key(|screen| {
                (
                    !screen.layout.placement.replica.is_empty(),
                    screen.layout.placement.priority,
                    screen.name.as_str(),
                )
            })?;
        let external_roots = || {
            screens.iter().filter(|screen| {
                screen.name != tablet_name
                    && (screen.name == external.name || screen.layout.placement.replica.is_empty())
            })
        };
        let mut tablet_position = tablet.layout.placement.position;
        if external_roots().any(|screen| screen.geometry.intersects(tablet.geometry)) {
            let lowest = external_roots().max_by_key(|screen| {
                (
                    i64::from(screen.geometry.y) + i64::from(screen.geometry.height),
                    &screen.name,
                )
            })?;
            let bottom = i64::from(lowest.geometry.y) + i64::from(lowest.geometry.height);
            tablet_position = (lowest.geometry.x, i32::try_from(bottom).ok()?);
        }

        let mut original = Vec::new();
        let mut requested = Vec::new();
        for screen in screens {
            let mut placement = screen.layout.placement.clone();
            if screen == tablet {
                placement.replica.clear();
                placement.position = tablet_position;
            } else if screen == external {
                placement.replica.clear();
            } else if placement.replica == tablet.layout.identity {
                placement.replica.clone_from(&external.layout.identity);
            }
            if screen.layout.placement != placement {
                original.push(screen.layout.clone());
                requested.push(DisplayLayout {
                    identity: screen.layout.identity.clone(),
                    placement,
                });
            }
        }
        Some(Self {
            tablet: tablet.clone(),
            external: external.clone(),
            original,
            requested,
        })
    }

    pub fn requested(&self) -> &[DisplayLayout] {
        &self.requested
    }

    pub fn confirmed(&self, applied: &[DisplayLayout]) -> Option<DisplayLease> {
        DisplayLease::matches_layout(&self.requested, applied).then(|| self.lease())
    }

    pub(crate) fn lease(&self) -> DisplayLease {
        DisplayLease {
            original: self.original.clone(),
            applied: self.requested.clone(),
        }
    }
}

/// Acknowledged output changes owned by the current static mode.
pub struct DisplayLease {
    original: Vec<DisplayLayout>,
    applied: Vec<DisplayLayout>,
}

impl DisplayLease {
    pub fn new(
        original: impl Into<Vec<DisplayLayout>>,
        applied: impl Into<Vec<DisplayLayout>>,
    ) -> Option<Self> {
        let (original, applied) = (original.into(), applied.into());
        (original.len() == applied.len()
            && Self::matches(&original, &applied, |before, after| {
                !before.identity.is_empty() && before.identity == after.identity
            }))
        .then_some(Self { original, applied })
    }

    /// Restore owned fields on surviving displays and preserve later edits.
    pub fn restoration(&self, current: &[DisplayLayout]) -> Vec<DisplayLayout> {
        let mut restored = Vec::new();
        for before in &self.original {
            let (Some(after), Some(live)) = (
                unique_layout(&self.applied, &before.identity),
                unique_layout(current, &before.identity),
            ) else {
                continue;
            };
            let before = &before.placement;
            let after = &after.placement;
            let mut desired = live.clone();
            if live.placement.position == after.position {
                desired.placement.position = before.position;
            }
            if live.placement.priority == after.priority {
                desired.placement.priority = before.priority;
            }
            if before.replica != after.replica
                && live.placement.replica == after.replica
                && replica_available(current, &restored, &live.identity, &before.replica)
            {
                desired.placement.replica.clone_from(&before.replica);
            }
            if desired != *live {
                restored.push(desired);
            }
        }
        restored
    }

    pub(crate) fn matches_layout(expected: &[DisplayLayout], current: &[DisplayLayout]) -> bool {
        Self::matches(expected, current, |expected, current| expected == current)
    }

    fn matches(
        expected: &[DisplayLayout],
        actual: &[DisplayLayout],
        predicate: impl Fn(&DisplayLayout, &DisplayLayout) -> bool,
    ) -> bool {
        expected.iter().all(|entry| {
            unique_layout(actual, &entry.identity)
                .is_some_and(|candidate| predicate(entry, candidate))
        }) && expected.iter().enumerate().all(|(index, entry)| {
            !expected[..index]
                .iter()
                .any(|previous| previous.identity == entry.identity)
        })
    }
}

fn unique_layout<'a>(layouts: &'a [DisplayLayout], identity: &str) -> Option<&'a DisplayLayout> {
    let mut matches = layouts.iter().filter(|layout| layout.identity == identity);
    let layout = matches.next()?;
    matches.next().is_none().then_some(layout)
}

fn replica_available<'a>(
    current: &'a [DisplayLayout],
    restored: &'a [DisplayLayout],
    output: &str,
    mut source: &'a str,
) -> bool {
    for _ in 0..current.len() {
        if source.is_empty() {
            return true;
        }
        if source == output {
            return false;
        }
        let Some(layout) =
            unique_layout(restored, source).or_else(|| unique_layout(current, source))
        else {
            return false;
        };
        source = &layout.placement.replica;
    }
    source.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(name: &str, x: i32, priority: u32, replica: &str) -> DisplayScreen {
        DisplayScreen {
            name: name.into(),
            layout: DisplayLayout {
                identity: name.into(),
                placement: DisplayPlacement {
                    position: (x, 0),
                    priority,
                    replica: replica.into(),
                },
            },
            geometry: ScreenRectangle {
                x,
                y: 0,
                width: 800,
                height: 600,
            },
        }
    }

    #[test]
    fn separates_mirrors_without_showing_the_tablet_on_secondary_monitors() {
        let screens = [
            screen("DSI-1", 0, 1, ""),
            screen("DP-1", 0, 2, "DSI-1"),
            screen("DP-2", 0, 3, "DSI-1"),
        ];
        let plan = StaticDisplayPlan::new(&screens, "DSI-1").unwrap();
        assert_eq!(plan.external.name, "DP-1");
        let [tablet, external, mirror] = plan.requested() else {
            panic!("expected three changes")
        };
        assert_eq!(tablet.placement.position, (0, 600));
        assert_eq!(tablet.placement.priority, 1);
        assert_eq!(external.placement.priority, 2);
        assert_eq!(external.placement.replica, "");
        assert_eq!(mirror.placement.replica, "DP-1");
    }

    #[test]
    fn leaves_independent_displays_and_concurrent_unowned_edits_alone() {
        let screens = [
            screen("DSI-1", 0, 1, ""),
            screen("DP-1", 800, 2, ""),
            screen("DP-2", 1600, 3, ""),
        ];
        let plan = StaticDisplayPlan::new(&screens, "DSI-1").unwrap();
        assert!(plan.requested().is_empty());
        let mut received = screens
            .iter()
            .map(|screen| screen.layout.clone())
            .collect::<Vec<_>>();
        received[2].placement.position = (1800, 200);
        let lease = plan.confirmed(&received).unwrap();
        assert!(lease.restoration(&received).is_empty());
    }

    fn layouts(tablet: (i32, i32), display: (i32, i32), mirror: bool) -> [DisplayLayout; 2] {
        [
            DisplayLayout {
                identity: "tablet".into(),
                placement: DisplayPlacement {
                    position: tablet,
                    priority: if mirror { 1 } else { 2 },
                    replica: String::new(),
                },
            },
            DisplayLayout {
                identity: "external".into(),
                placement: DisplayPlacement {
                    position: display,
                    priority: if mirror { 2 } else { 1 },
                    replica: if mirror {
                        "tablet".into()
                    } else {
                        String::new()
                    },
                },
            },
        ]
    }

    #[test]
    fn restores_the_saved_mirror_after_an_owned_change() {
        let original = layouts((0, 0), (480, 0), true);
        let mut active = layouts((0, 600), (0, 0), false);
        let lease = DisplayLease::new(original.clone(), active.clone()).unwrap();
        active.swap(0, 1);
        assert_eq!(lease.restoration(&active), original);

        active[0].placement.position = (100, 0);
        active[0].placement.priority = 3;
        let mut expected = original;
        expected[1].placement.position = (100, 0);
        expected[1].placement.priority = 3;
        assert_eq!(lease.restoration(&active), expected);
    }

    #[test]
    fn a_replacement_or_ambiguous_output_cannot_inherit_the_saved_layout() {
        let original = layouts((0, 0), (480, 0), true);
        let active = layouts((0, 600), (0, 0), false);
        let lease = DisplayLease::new(original.clone(), active.clone()).unwrap();
        let mut replaced = active.clone();
        replaced[1].identity = "another-monitor".into();
        assert_eq!(lease.restoration(&replaced), [original[0].clone()]);
        assert!(DisplayLease::new(original.clone(), replaced).is_none());

        let duplicate = [active[0].clone(), active[0].clone()];
        assert!(lease.restoration(&duplicate).is_empty());
        assert!(DisplayLease::new(duplicate, original).is_none());
    }

    #[test]
    fn restores_the_tablet_position_when_its_original_mirror_source_disappears() {
        let mut original = layouts((0, 0), (480, 0), false);
        original[0].placement.replica = "external".into();
        let active = layouts((0, 600), (0, 0), false);
        let lease = DisplayLease::new(original.clone(), active.clone()).unwrap();
        original[0].placement.replica.clear();
        assert_eq!(lease.restoration(&active[..1]), [original[0].clone()]);
    }

    #[test]
    fn preserves_a_later_mirror_choice_without_creating_a_cycle() {
        let mut original = layouts((0, 0), (0, 0), false);
        original[0].placement.replica = "external".into();
        let active = layouts((0, 600), (0, 0), false);
        let lease = DisplayLease::new(original.clone(), active.clone()).unwrap();
        let mut live = active;
        live[1].placement.replica = "tablet".into();
        original[0].placement.replica.clear();
        assert_eq!(lease.restoration(&live), [original[0].clone()]);
    }
}
