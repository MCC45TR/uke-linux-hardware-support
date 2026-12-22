use std::sync::atomic::{AtomicBool, Ordering};

use super::{
    Connection, Dispatch, FocusedField, KWinInput, OrgKdePlasmaWindow, Proxy, QueueHandle,
    State, org_kde_plasma_window::Event, org_kde_plasma_window_management::State as Flags,
};

// KWin translates text-input-v2/v3 purposes to the input-method-v1 wire values.
fn terminal_field(field: FocusedField, purpose: u32, terminal_app: bool) -> bool {
    field == FocusedField::Text && (purpose == 12 || (purpose == 0 && terminal_app))
}

fn terminal_app(id: &str) -> bool {
    let name = id.rsplit('/').next().unwrap_or_default().to_ascii_lowercase();
    matches!(
        name.strip_suffix(".desktop").unwrap_or(&name),
        "org.kde.konsole" | "konsole" | "org.kde.yakuake" | "yakuake"
        | "org.gnome.terminal" | "gnome-terminal" | "gnome-terminal-server"
        | "org.gnome.console" | "kgx" | "org.gnome.ptyxis" | "ptyxis"
        | "com.mitchellh.ghostty" | "ghostty" | "kitty" | "net.kovidgoyal.kitty"
        | "alacritty" | "org.alacritty.alacritty" | "org.wezfurlong.wezterm" | "wezterm"
        | "foot" | "footclient" | "xfce4-terminal" | "org.xfce.terminal"
        | "mate-terminal" | "lxterminal" | "qterminal" | "org.lxqt.qterminal"
        | "xterm" | "uxterm" | "urxvt" | "rxvt" | "terminator" | "guake"
        | "com.gexperts.tilix" | "tilix" | "io.elementary.terminal" | "deepin-terminal"
        | "com.raggesilver.blackbox" | "com.system76.cosmicterm" | "cosmic-term"
    )
}

// Keep one classification bit on each Wayland proxy. Never use a title,
// command line or surrounding text to identify the application.
#[derive(Default)]
pub(super) struct Application(AtomicBool);

impl Dispatch<OrgKdePlasmaWindow, Application> for State {
    fn event(
        state: &mut Self,
        window: &OrgKdePlasmaWindow,
        event: Event,
        app: &Application,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            Event::AppIdChanged { app_id } => {
                app.0.store(terminal_app(&app_id), Ordering::Relaxed);
            }
            Event::StateChanged { flags } if flags & Flags::Active as u32 != 0 => {
                state.active_window = Some(window.clone());
            }
            Event::StateChanged { .. } | Event::Unmapped => {
                if state.active_window.as_ref() == Some(window) {
                    state.active_window = None;
                }
                if matches!(event, Event::Unmapped) {
                    window.destroy();
                }
            }
            _ => (),
        }
    }
}

impl KWinInput {
    pub(crate) fn terminal_editor(&self) -> bool {
        let Some(active) = &self.state.active else {
            return false;
        };
        self.state.context.commit_serial(active.focus).is_some()
            && terminal_field(
                active.effective_field(),
                active.purpose,
                self.state.active_window.as_ref()
                    .and_then(|window| window.data::<Application>())
                    .is_some_and(|app| app.0.load(Ordering::Relaxed)),
            )
    }
}

#[test]
fn match_terminal_ids_and_only_ordinary_or_terminal_fields() {
    for id in ["org.kde.konsole", "Alacritty", "org.gnome.Ptyxis.desktop",
               "kitty", "com.mitchellh.ghostty", "org.wezfurlong.wezterm", "foot"] {
        assert!(terminal_app(id));
    }
    for id in ["", "org.kde.kate", "not-konsole", "terminal-settings", "kitty.conf"] {
        assert!(!terminal_app(id));
    }
    assert!(terminal_field(FocusedField::Text, 12, false));
    assert!(terminal_field(FocusedField::Text, 0, true));
    assert!(!terminal_field(FocusedField::Text, 0, false));
    assert!(!terminal_field(FocusedField::Text, 6, true));
    assert!(!terminal_field(FocusedField::Sensitive, 12, true));
    assert!(!terminal_field(FocusedField::Unknown, 0, true));
}
