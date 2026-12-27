// SPDX-License-Identifier: MIT
use super::*;
fn check(ok: bool, what: &str) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(what.to_owned())
    }
}
async fn read(v: &Rc<View>, id: &str, cancel: bool) -> Result<Rc<Entry>, String> {
    v.open(id, false);
    let ui = v.controls.borrow().clone().unwrap();
    ui.run.emit_clicked();
    check(v.cancel.borrow().is_some(), "query did not start")?;
    if cancel {
        ui.stop.emit_clicked()
    }
    let start = Instant::now();
    while v.cancel.borrow().is_some() {
        check(
            start.elapsed() < Duration::from_secs(35),
            "observation timed out",
        )?;
        glib::timeout_future(Duration::from_millis(20)).await;
    }
    v.results
        .borrow()
        .get(id)
        .cloned()
        .ok_or_else(|| ui.status.text().to_string())
}
fn checked_reply(entry: &Entry) -> bool {
    !entry.running
        && entry.status == 0
        && !entry.cancelled
        && !entry.timed_out
        && !entry.truncated
        && serde_json::from_slice::<Value>(&entry.output)
            .is_ok_and(|value| value.as_object().is_some_and(|fields| !fields.is_empty()))
}
pub(super) async fn test(v: &Rc<View>) -> Result<(), String> {
    let win = v.owner.upgrade().ok_or("No window")?;
    if v.client.mode != Mode::Fixture {
        check(
            v.client.mode == Mode::ReadOnly,
            "Live smoke must run read-only",
        )?;
        let entry = read(v, "charge.status", false).await?;
        check(checked_reply(&entry), "charging status query failed or returned invalid data")?;
        glib::timeout_future(Duration::from_secs(2)).await;
        return Ok(());
    }
    for n in 0..v.client.sections.len() {
        v.section(n)
    }
    for a in v.client.catalog.search("", lang())? {
        v.open(text(&a["id"]), false)
    }
    let status = read(v, "status", false).await?;
    check(
        String::from_utf8_lossy(&status.output).contains("unknown"),
        "missing status",
    )?;
    for id in ["charge.mode", "update.apply"] {
        v.open(id, false);
        v.request();
        let dialog = win
            .visible_dialog()
            .and_downcast::<adw::AlertDialog>()
            .ok_or("missing review")?;
        if id == "update.apply" {
            let entry = dialog
                .extra_child()
                .and_then(|c| c.last_child())
                .and_downcast::<gtk::Entry>()
                .ok_or("missing confirmation")?;
            entry.set_text(lang().choose("APPLY", "UYGULA"))
        }
        check(
            !dialog.is_response_enabled("apply"),
            "simulation enabled changes",
        )?;
        dialog.force_close();
        glib::timeout_future(Duration::from_millis(230)).await;
    }
    v.open("charge.mode", false);
    check(
        forms::values(&v.fields.borrow())["mode"] == "hold70-80",
        "choice default",
    )?;
    v.open("charge.plan", true);
    v.request();
    glib::timeout_future(Duration::from_millis(100)).await;
    check(
        v.results
            .borrow()
            .get("charge.plan")
            .is_some_and(|e| e.status == 0),
        "preview failed",
    )?;
    v.go_back();
    check(v.id().as_deref() == Some("charge.mode"), "back failed")?;
    check(
        read(v, "charge.status", true).await?.cancelled,
        "cancel failed",
    )?;
    check(
        read(v, "overview.audio", false).await?.status == 69,
        "missing fixture",
    )?;
    let err = read(v, "charge.status", false).await?;
    check(err.status == 69 && !err.error.is_empty(), "stderr lost")?;
    v.open("charge.thresholds", false);
    let f = v.fields.borrow();
    let (forms::Field::Number(a), forms::Field::Number(b)) = (&f["start"], &f["end"]) else {
        return Err("charge fields".into());
    };
    b.set_value(80.);
    a.set_value(90.);
    check(a.value_as_int() == 79, "charge limits crossed")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completed_query_still_needs_a_successful_reply() {
        let catalog = Catalog::load().unwrap();
        let review = catalog.review("charge.status", &Parameters::new()).unwrap();
        let mut entry = Entry::new(&review);
        entry.running = false;
        entry.status = 0;
        for bad in ["", "partial", "{}", "[]", "null", "{\"x\":1} junk"] {
            entry.output = bad.as_bytes().to_vec();
            assert!(!checked_reply(&entry));
        }
        entry.output = br#"{"available":true}"#.to_vec();
        assert!(checked_reply(&entry));
        entry.status = 69;
        assert!(!checked_reply(&entry));
        entry.status = 0;
        entry.timed_out = true;
        assert!(!checked_reply(&entry));
        entry.timed_out = false;
        entry.cancelled = true;
        assert!(!checked_reply(&entry));
        entry.cancelled = false;
        entry.truncated = true;
        assert!(!checked_reply(&entry));
    }
}
