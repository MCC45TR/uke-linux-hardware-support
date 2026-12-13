use std::error::Error;
use std::os::fd::{AsFd, BorrowedFd};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::{DisplayLayout, DisplayLease, PointerBoundary, StaticDisplayPlan};
use crate::wayland::KWinInput;

const DISPLAY_WAIT: Duration = Duration::from_secs(2);
const WINDOW_WAIT: Duration = Duration::from_millis(500);

#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    Applying {
        plan: StaticDisplayPlan,
        reply: DisplayReply,
        cancelled: bool,
    },
    Active {
        tablet: String,
        layout: DisplayLease,
        pointer: PointerBoundary,
    },
    ReturningWindows {
        layout: DisplayLease,
        until: Instant,
    },
    RestoringLayout {
        expected: Vec<DisplayLayout>,
        reply: DisplayReply,
    },
}

struct DisplayReply {
    until: Option<Instant>,
    acknowledged: bool,
}

impl DisplayReply {
    fn new(now: Instant) -> Self {
        Self {
            until: Some(now + DISPLAY_WAIT),
            acknowledged: false,
        }
    }

    fn receive(&mut self, input: &mut KWinInput) -> Result<(), String> {
        if !self.acknowledged
            && let Some(result) = input.take_static_display_result()
        {
            result?;
            self.acknowledged = true;
        }
        Ok(())
    }

    fn expired(&self, now: Instant) -> bool {
        self.until.is_some_and(|deadline| now >= deadline)
    }
}

/// Owns the compositor changes for one static laptop session. The caller
/// drives it on Wayland and D-Bus events, admission changes and its deadline.
#[derive(Default)]
pub struct StaticDesktop {
    stage: Stage,
    error: Option<String>,
}

impl StaticDesktop {
    pub fn start(
        &mut self,
        input: &Mutex<KWinInput>,
        tablet: &str,
        now: Instant,
    ) -> Result<(), Box<dyn Error>> {
        if !self.idle() {
            return Err("the previous static desktop transaction is still active".into());
        }
        self.error = None;
        let mut input = lock_input(input)?;
        let screens = input
            .static_display_screens()
            .ok_or("output state is incomplete")?;
        let plan = StaticDisplayPlan::new(&screens, tablet).ok_or("no usable external output")?;
        input.configure_static_display(plan.requested())?;
        self.stage = Stage::Applying {
            plan,
            reply: DisplayReply::new(now),
            cancelled: false,
        };
        input.flush_static_requests()?;
        Ok(())
    }

    pub fn idle(&self) -> bool {
        matches!(self.stage, Stage::Idle)
    }

    pub fn tablet_output(&self) -> Option<&str> {
        match &self.stage {
            Stage::Active { tablet, .. } => Some(tablet),
            _ => None,
        }
    }

    pub fn pointer_fd(&self) -> Option<BorrowedFd<'_>> {
        match &self.stage {
            Stage::Active { pointer, .. } => Some(pointer.as_fd()),
            _ => None,
        }
    }

    pub fn deadline(&self) -> Option<Instant> {
        match &self.stage {
            Stage::Applying { reply, .. } | Stage::RestoringLayout { reply, .. } => reply.until,
            Stage::ReturningWindows { until, .. } => Some(*until),
            _ => None,
        }
    }

    pub fn take_error(&mut self) -> Option<String> {
        self.error.take()
    }

    pub fn advance(&mut self, input: &Mutex<KWinInput>, allowed: bool, now: Instant) {
        let stage = std::mem::take(&mut self.stage);
        self.stage = match self.transition(stage, input, allowed, now) {
            Ok(stage) => stage,
            Err(error) => {
                self.note_error(error.to_string());
                Stage::Idle
            }
        };
    }

    fn transition(
        &mut self,
        stage: Stage,
        input: &Mutex<KWinInput>,
        allowed: bool,
        now: Instant,
    ) -> Result<Stage, Box<dyn Error>> {
        match stage {
            Stage::Idle => Ok(Stage::Idle),
            Stage::Applying {
                plan,
                mut reply,
                mut cancelled,
            } => {
                cancelled |= !allowed;
                let layout = {
                    let mut input = lock_input(input)?;
                    reply.receive(&mut input)?;
                    reply
                        .acknowledged
                        .then(|| layouts(&input))
                        .flatten()
                        .and_then(|current| plan.confirmed(&current))
                };
                if let Some(layout) = layout {
                    if !cancelled {
                        match start_routing(input, plan) {
                            Ok((tablet, pointer)) => {
                                return Ok(Stage::Active {
                                    tablet,
                                    layout,
                                    pointer,
                                });
                            }
                            Err(error) => self.note_error(error.to_string()),
                        }
                    }
                    return self.restore_layout(input, layout, Instant::now());
                }
                if reply.expired(now) {
                    self.note_error("KWin did not confirm the static display layout".into());
                    if reply.acknowledged {
                        return self.restore_layout(input, plan.lease(), now);
                    }
                    // A late success still owns the applied settings and must be rolled back.
                    cancelled = true;
                    reply.until = None;
                } else if cancelled && reply.acknowledged && reply.until.is_none() {
                    reply.until = Some(now + DISPLAY_WAIT);
                }
                Ok(Stage::Applying {
                    plan,
                    reply,
                    cancelled,
                })
            }
            Stage::Active {
                tablet,
                layout,
                mut pointer,
            } => {
                if allowed && pointer.receive() {
                    return Ok(Stage::Active {
                        tablet,
                        layout,
                        pointer,
                    });
                }
                drop(pointer);
                self.return_windows(input, layout, now + WINDOW_WAIT, now)
            }
            Stage::ReturningWindows { layout, until } => {
                self.return_windows(input, layout, until, now)
            }
            Stage::RestoringLayout {
                expected,
                mut reply,
            } => {
                let mut input = lock_input(input)?;
                reply.receive(&mut input)?;
                if reply.acknowledged
                    && layouts(&input)
                        .is_some_and(|current| DisplayLease::matches_layout(&expected, &current))
                {
                    return Ok(Stage::Idle);
                }
                if reply.expired(now) {
                    self.note_error(
                        "KWin did not confirm restoration of the previous display layout".into(),
                    );
                    if reply.acknowledged {
                        return Ok(Stage::Idle);
                    }
                    reply.until = None;
                } else if reply.acknowledged && reply.until.is_none() {
                    reply.until = Some(now + DISPLAY_WAIT);
                }
                Ok(Stage::RestoringLayout { expected, reply })
            }
        }
    }

    fn return_windows(
        &mut self,
        input: &Mutex<KWinInput>,
        layout: DisplayLease,
        until: Instant,
        now: Instant,
    ) -> Result<Stage, Box<dyn Error>> {
        if !lock_input(input)?.restore_static_windows(now < until)? {
            return Ok(Stage::ReturningWindows { layout, until });
        }
        self.restore_layout(input, layout, now)
    }

    fn restore_layout(
        &mut self,
        input: &Mutex<KWinInput>,
        layout: DisplayLease,
        now: Instant,
    ) -> Result<Stage, Box<dyn Error>> {
        let mut input = lock_input(input)?;
        let current = layouts(&input).ok_or("could not read the display layout for restoration")?;
        let expected = layout.restoration(&current);
        if expected.is_empty() {
            return Ok(Stage::Idle);
        }
        input.configure_static_display(&expected)?;
        let mut reply = DisplayReply::new(now);
        if let Err(error) = input.flush_static_requests() {
            self.note_error(error.to_string());
        }
        reply.receive(&mut input)?;
        Ok(Stage::RestoringLayout { expected, reply })
    }

    fn note_error(&mut self, message: String) {
        if self.error.is_none() {
            self.error = Some(message);
        }
    }
}

fn start_routing(
    input: &Mutex<KWinInput>,
    plan: StaticDisplayPlan,
) -> Result<(String, PointerBoundary), Box<dyn Error>> {
    // Acquiring through D-Bus can block. Qt must remain free to dispatch Wayland.
    let pointer = PointerBoundary::acquire(&plan.tablet.name, &plan.external.name)?;
    let tablet = plan.tablet.name.clone();
    lock_input(input)?.start_static_window_placement(plan.tablet, plan.external)?;
    Ok((tablet, pointer))
}

fn layouts(input: &KWinInput) -> Option<Vec<DisplayLayout>> {
    input
        .static_display_screens()
        .map(|screens| screens.into_iter().map(|screen| screen.layout).collect())
}

fn lock_input(input: &Mutex<KWinInput>) -> Result<MutexGuard<'_, KWinInput>, Box<dyn Error>> {
    input
        .lock()
        .map_err(|_| "KWin input connection is unavailable".into())
}
