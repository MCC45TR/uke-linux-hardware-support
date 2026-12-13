//! Session policy shared by the static laptop presentation and its KWin integration.

#[cfg(feature = "qt-panel")]
mod boundary;
#[cfg(feature = "qt-panel")]
mod desktop;
mod display;
#[cfg(feature = "qt-panel")]
mod motion;
#[cfg(feature = "qt-panel")]
pub(crate) mod panel;
mod pointer;
mod posture;
#[cfg(feature = "qt-panel")]
pub(crate) mod session;
#[cfg(feature = "qt-panel")]
pub(crate) mod windows;

#[cfg(feature = "qt-panel")]
pub use boundary::PointerBoundary;
#[cfg(feature = "qt-panel")]
pub use desktop::StaticDesktop;
pub use display::{
    DisplayLayout, DisplayLease, DisplayPlacement, DisplayScreen, StaticDisplayPlan,
};
#[cfg(feature = "qt-panel")]
pub use motion::{MotionLease, boot_time_us};
pub use pointer::{PointerPosition, ScreenRectangle, project_pointer};
pub use posture::{LaptopAdmission, LaptopPolicy, LaptopTransition, PostureSample};
