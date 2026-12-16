// SPDX-License-Identifier: MIT
use super::{live_floor, tr};
use adw::{gio, glib, gtk, prelude::*};
use std::process::Command;

pub(super) fn append(body: &gtk::Box, read_only: bool) {
    let Some((current, maximum)) = live_floor::read() else {
        return;
    };
    body.append(&controls(current, maximum, read_only));
}

fn controls(current: u32, maximum: u32, read_only: bool) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title(tr("Active display mode", "Etkin ekran modu"))
        .description(tr(
            "Changes apply immediately. The saved boot setting stays unchanged.",
            "Değişiklik hemen uygulanır. Kayıtlı açılış ayarı korunur.",
        ))
        .build();
    let row = adw::ActionRow::builder()
        .title(tr(
            "Minimum refresh rate (Hz)",
            "En düşük yenileme hızı (Hz)",
        ))
        .build();
    let input = gtk::SpinButton::with_range(30.0, maximum.into(), 1.0);
    input.set_value(current.into());
    input.set_valign(gtk::Align::Center);
    input.set_sensitive(!read_only);
    row.add_suffix(&input);
    row.set_activatable_widget(Some(&input));
    let review = gtk::Button::builder()
        .label(tr("Review…", "Gözden geçir…"))
        .valign(gtk::Align::Center)
        .sensitive(false)
        .build();
    row.add_suffix(&review);
    group.add(&row);
    let weak = review.downgrade();
    input.connect_value_changed(move |input| {
        if let Some(button) = weak.upgrade() {
            button.set_sensitive(!read_only && input.value_as_int() as u32 != current);
        }
    });
    let weak = row.downgrade();
    review.connect_clicked(move |button|{
        let hz=input.value_as_int() as u32;
        if read_only || hz==current || !(30..=maximum).contains(&hz){return;}
        let message=format!("{current} Hz → {hz} Hz");
        let dialog=adw::AlertDialog::new(Some(tr("Change refresh rate now?","Yenileme hızı şimdi değiştirilsin mi?")),Some(&message));
        dialog.add_response("cancel",tr("Cancel","İptal"));
        dialog.add_response("apply",tr("Apply","Uygula"));
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        let weak=weak.clone();
        dialog.connect_response(Some("apply"),move |_,_| {
            let Some(row)=weak.upgrade() else {return;};
            row.set_sensitive(false);
            row.set_subtitle(tr("Waiting for authorization…","Yetki bekleniyor…"));
            let weak=weak.clone();
            glib::spawn_future_local(async move {
                let accepted=gio::spawn_blocking(move || {
                    Command::new("/usr/bin/pkexec")
                        .arg("/usr/libexec/uke-control-gtk/live-floor")
                        .args([current.to_string(),maximum.to_string(),hz.to_string()])
                        .status().is_ok_and(|status|status.success())
                }).await.unwrap_or(false);
                if let Some(row)=weak.upgrade(){
                    row.set_subtitle(if accepted {
                        tr("Applied. Reopen Display to adjust again.","Uygulandı. Tekrar ayarlamak için Ekran bölümünü yeniden açın.")
                    } else {
                        tr("Change not confirmed. Reopen Display to check the current value.",
                           "Değişiklik doğrulanamadı. Güncel değer için Ekran bölümünü yeniden açın.")
                    });
                }
            });
        });
        dialog.present(Some(button));
    });
    group
}

#[cfg(test)]
pub(super) fn check_controls() {
    for restricted in [true, false] {
        let group = controls(60, 119, restricted);
        let input = super::widgets::find::<gtk::SpinButton>(group.upcast_ref()).unwrap();
        let button = super::widgets::find::<adw::ActionRow>(group.upcast_ref()).unwrap();
        let last = input
            .next_sibling()
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap();
        assert!(button.is_sensitive());
        assert_eq!(input.is_sensitive(), !restricted);
        assert!(!last.is_sensitive());
        input.set_value(120.0);
        assert_eq!(input.value_as_int(), 119);
        assert_eq!(last.is_sensitive(), !restricted);
        input.set_value(60.0);
        assert!(!last.is_sensitive());
    }
}
