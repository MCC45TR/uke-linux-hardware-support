use std::error::Error;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use uke_keyboard::static_laptop::{
    DisplayLayout, LaptopAdmission, LaptopPolicy, LaptopTransition, PostureSample,
    StaticDisplayPlan,
};
use uke_keyboard::wayland::KWinInput;
use wayland_client::Connection;

const OUTPUTS: [&str; 2] = ["Virtual-0", "Virtual-1"];
const READY: LaptopAdmission = LaptopAdmission {
    unlocked_local_session: true,
    external_output_present: true,
    typing_keyboard_attached: Some(false),
    pointer_boundary_ready: true,
};

enum ExitTrigger {
    Closure,
    Keyboard,
    Lock,
    StaleSample,
    ProviderLoss,
    NormalKeyboard,
}

impl ExitTrigger {
    fn exercise(&self, policy: &mut LaptopPolicy, now: u64) -> LaptopTransition {
        let mut admission = READY;
        let mut time = now + 1;
        match self {
            Self::Closure => policy.observe(
                PostureSample {
                    known: true,
                    inclination: 45.01,
                    boot_time_us: time,
                },
                time,
            ),
            Self::Keyboard => admission.typing_keyboard_attached = Some(true),
            Self::Lock => admission.unlocked_local_session = false,
            Self::StaleSample => {
                time = policy.fresh_until_us().expect("fixture has a fresh sample")
            }
            Self::ProviderLoss => policy.provider_lost(),
            Self::NormalKeyboard => policy.normal_keyboard(),
        }
        policy.transition(admission, true, time)
    }
}

fn observe_angle(policy: &mut LaptopPolicy, inclination: f64, now: u64) {
    policy.observe(
        PostureSample {
            known: true,
            inclination,
            boot_time_us: now,
        },
        now,
    );
}

fn await_layout(
    input: &mut KWinInput,
    predicate: impl Fn(&[DisplayLayout; 2]) -> bool,
) -> Result<[DisplayLayout; 2], Box<dyn Error>> {
    loop {
        if let Some(layout) = input.static_display_layout(OUTPUTS)
            && predicate(&layout)
        {
            return Ok(layout);
        }
        input.blocking_dispatch()?;
    }
}

fn apply(input: &mut KWinInput, desired: &[DisplayLayout]) -> Result<(), Box<dyn Error>> {
    input.configure_static_display(desired)?;
    if input.configure_static_display(desired).is_ok() {
        return Err("the output transaction accepted a duplicate pending request".into());
    }
    input.flush()?;
    loop {
        if let Some(result) = input.take_static_display_result() {
            return result.map_err(Into::into);
        }
        input.blocking_dispatch()?;
    }
}

fn tablet_only(input: &mut KWinInput) -> Result<DisplayLayout, Box<dyn Error>> {
    loop {
        if let Some(screens) = input.static_display_screens()
            && let [tablet] = screens.as_slice()
            && tablet.name == OUTPUTS[0]
        {
            return Ok(tablet.layout.clone());
        }
        input.blocking_dispatch()?;
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").ok_or("missing runtime")?);
    if std::env::var_os("WAYLAND_SOCKET").is_none()
        || std::env::var("UKE_STATIC_LAYOUT_PROBE").as_deref() != Ok("1")
        || !runtime.join(".uke-static-fixture").is_file()
    {
        return Err("launch this probe through its private KWin input-method session".into());
    }
    let scenario = std::env::var("UKE_STATIC_LAYOUT_SCENARIO")?;
    if !matches!(
        scenario.as_str(),
        "extended" | "mirror-tablet" | "mirror-external"
    ) {
        return Err("unknown display fixture".into());
    }
    let connection = Connection::connect_to_env()?;
    let mut input = KWinInput::attach(&connection)?;
    input.flush()?;
    eprintln!("UKE_STATIC_LAYOUT_READY");
    let deadline = Instant::now() + Duration::from_secs(5);
    while !runtime.join(".uke-static-start").is_file() {
        if Instant::now() >= deadline {
            return Err("missing fixture start signal".into());
        }
        thread::sleep(Duration::from_millis(20));
    }
    let original = await_layout(&mut input, |[tablet, external]| {
        external.placement.position == (480, 0)
            && match scenario.as_str() {
                "mirror-tablet" => external.placement.replica == tablet.identity,
                "mirror-external" => tablet.placement.replica == external.identity,
                _ => tablet.placement.replica.is_empty() && external.placement.replica.is_empty(),
            }
    })?;
    let screens = input
        .static_display_screens()
        .ok_or("missing display geometry")?;
    for screen in &screens {
        let geometry = screen.geometry;
        eprintln!(
            "UKE_STATIC_LAYOUT_GEOMETRY {} {} {} {} {}",
            screen.name, geometry.x, geometry.y, geometry.width, geometry.height,
        );
    }
    let plan = StaticDisplayPlan::new(&screens, OUTPUTS[0]).ok_or("invalid fixture topology")?;
    if std::env::var("UKE_STATIC_LAYOUT_DISCONNECT").as_deref() == Ok("1") {
        apply(&mut input, plan.requested())?;
        let applied = await_layout(&mut input, |layout| plan.confirmed(layout).is_some())?;
        let lease = plan.confirmed(&applied).ok_or("layout identity changed")?;
        eprintln!("UKE_STATIC_LAYOUT_DISCONNECT_READY");
        let tablet = tablet_only(&mut input)?;
        let restore = lease.restoration(&[tablet]);
        apply(&mut input, &restore)?;
        while {
            let tablet = tablet_only(&mut input)?;
            tablet.placement.position != original[0].placement.position
                || !tablet.placement.replica.is_empty()
        } {
            input.blocking_dispatch()?;
        }
        eprintln!("UKE_STATIC_LAYOUT_DISCONNECT_RESTORED {scenario}");
        return Ok(());
    }
    let mut policy = LaptopPolicy::default();
    for (cycle, trigger) in [
        ExitTrigger::Closure,
        ExitTrigger::Keyboard,
        ExitTrigger::Lock,
        ExitTrigger::StaleSample,
        ExitTrigger::ProviderLoss,
        ExitTrigger::NormalKeyboard,
    ]
    .into_iter()
    .enumerate()
    {
        let now = 10_000_000 + cycle as u64 * 4_000_000;
        observe_angle(&mut policy, 20.0, now);
        if policy.transition(READY, false, now) != LaptopTransition::Enter {
            return Err("valid fixture inputs failed to admit static mode".into());
        }
        apply(&mut input, plan.requested())?;
        let applied = await_layout(&mut input, |layout| plan.confirmed(layout).is_some())?;
        let lease = plan.confirmed(&applied).ok_or("layout identity changed")?;
        observe_angle(&mut policy, 45.0, now + 1);
        if policy.transition(READY, true, now + 1) != LaptopTransition::Keep {
            return Err("exactly 45 degrees changed the applied layout".into());
        }
        if trigger.exercise(&mut policy, now + 1) != LaptopTransition::Restore {
            return Err("fixture exit did not revoke static mode".into());
        }
        let current = input
            .static_display_layout(OUTPUTS)
            .ok_or("missing output readback")?;
        let restore = lease.restoration(&current);
        apply(&mut input, &restore)?;
        await_layout(&mut input, |layout| layout == &original)?;
        if matches!(trigger, ExitTrigger::Closure) {
            observe_angle(&mut policy, 40.0, now + 3);
            if policy.transition(READY, false, now + 3) != LaptopTransition::Keep {
                return Err("exactly 40 degrees reopened the restored display".into());
            }
            observe_angle(&mut policy, 39.99, now + 4);
            if policy.transition(READY, false, now + 4) != LaptopTransition::Enter {
                return Err("the display could not reenter below 40 degrees".into());
            }
            apply(&mut input, plan.requested())?;
            let applied = await_layout(&mut input, |layout| plan.confirmed(layout).is_some())?;
            let lease = plan
                .confirmed(&applied)
                .ok_or("reopened layout identity changed")?;
            if ExitTrigger::Keyboard.exercise(&mut policy, now + 4) != LaptopTransition::Restore {
                return Err("typing keyboard did not exit the reopened display".into());
            }
            let restore = lease.restoration(&applied);
            apply(&mut input, &restore)?;
            await_layout(&mut input, |layout| layout == &original)?;
            eprintln!("UKE_STATIC_THRESHOLDS_RESTORED {scenario}");
        }
    }
    eprintln!("UKE_STATIC_LAYOUT_RESTORED {scenario}");
    Ok(())
}
