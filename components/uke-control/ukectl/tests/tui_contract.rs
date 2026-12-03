// SPDX-License-Identifier: MIT

use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::time::Duration;
use ukectl::tui::{menu::{Item, MENUS}, text, Access, Catalog, Entry, Execution, Fixture, Invocation, Language, Mode, Parameters};

fn catalog_action_ids() -> BTreeSet<String> {
    let source = include_str!("../data/action-catalog.json");
    let reference: Value = serde_json::from_str(source).unwrap();
    reference["catalog"]["actions"].as_array().unwrap().iter()
        .map(|action| action["id"].as_str().unwrap().to_owned()).collect()
}

fn menu_snapshot(catalog: &Catalog) -> Value {
    Value::Array(MENUS.iter().map(|menu| {
        let (action, topic) = menu.diagnostic().unwrap_or(("", ""));
        let items: Vec<_> = catalog.items(menu.id).unwrap().into_iter().map(|item| {
            match item {
                Item::Menu(entry) => json!({"id":entry.id,"action":false}),
                Item::Action(action) => json!({"id":action["id"],"action":true}),
            }
        }).collect();
        json!({
            "id": menu.id,
            "parent": menu.parent,
            "title": [menu.title(Language::English), menu.title(Language::Turkish)],
            "description": [menu.description(Language::English), menu.description(Language::Turkish)],
            "action": action, "topic": topic, "items": items,
        })
    }).collect())
}

#[test]
fn covers_every_action_in_the_same_bilingual_menu_order() {
    let catalog = Catalog::load().unwrap();
    let mut seen = BTreeSet::new();
    for menu in MENUS {
        let mut request_seen = false;
        for item in catalog.items(menu.id).unwrap() {
            if let Item::Action(action) = item {
                assert!(seen.insert(action["id"].as_str().unwrap().to_owned()));
                let read = action["effect"] == "read";
                assert!(!read || !request_seen);
                request_seen |= !read;
            } else {
                assert!(!request_seen);
            }
        }
    }
    assert_eq!(MENUS.len(), 25);
    assert_eq!(seen, catalog_action_ids());
    let mut snapshot = menu_snapshot(&catalog);
    let menus = snapshot.as_array_mut().unwrap();
    for (menu_id, action_ids) in [
        ("charging", &["charge.thresholds", "charge.night", "charge.night-schedule", "charge.night-status"][..]),
        ("display", &["display.plan-rgb8", "display.plan-rgb10"][..]),
    ] {
        let menu = menus.iter_mut().find(|menu| menu["id"] == menu_id).unwrap();
        let items = menu["items"].as_array_mut().unwrap();
        for &id in action_ids {
            let position = items.iter().position(|item| item["id"] == id).unwrap();
            assert_eq!(items.remove(position)["action"], true);
        }
    }
    if let Some(path) = std::env::var_os("UKE_TUI_LEGACY_REFERENCE") {
        let reference: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(snapshot, reference);
        println!("PASS: all 25 bilingual menus and 134 action placements match the C++ frontend");
    }
}

#[test]
fn accepts_existing_options_and_preserves_start_routes() {
    let parse = |args: &[&str]| Invocation::parse(&args.iter().copied().map(OsString::from).collect::<Vec<_>>());
    assert_eq!(parse(&["-h"]).unwrap(), Invocation::Help);
    assert_eq!(parse(&["--version"]).unwrap(), Invocation::Version);
    assert_eq!(parse(&["--language", "de"]).unwrap_err(), "Language must be tr or en");
    assert_eq!(parse(&["--start"]).unwrap_err(), "Missing TUI option value");
    assert_eq!(parse(&["--fixture", "one", "--fixture", "two"]).unwrap_err(), "Duplicate TUI option");
    let Invocation::Session(defaults) = parse(&[]).unwrap() else { panic!("Expected a session"); };
    assert_eq!(defaults.language, Language::Turkish);
    assert!(defaults.color && !defaults.read_only && defaults.fixture.is_none());
    let file = OsString::from_vec(b"/tmp/uke-\xff".to_vec());
    let Invocation::Session(options) = Invocation::parse(&[
        "--fixture".into(), file.clone(), "--read-only".into(), "--no-color".into(),
        "--language".into(), "en".into(),
    ]).unwrap() else { panic!("Expected a session"); };
    assert_eq!(options.fixture.unwrap().as_os_str(), file.as_os_str());
    assert_eq!(options.language, Language::English);
    assert!(options.read_only && !options.color);

    let catalog = Catalog::load().unwrap();
    for (id, route) in [("charge", &["power", "charging"][..]), ("nfc.status", &["connections", "nfc"]),
                       ("resize.prepare", &["disks", "recovery"]), ("wifi", &["connections", "wifi"])] {
        let start = catalog.start(id).unwrap();
        assert!(start.trail.iter().map(|menu| menu.id).eq(route.iter().copied()));
    }
    let wifi = catalog.start("wifi").unwrap();
    assert_eq!(wifi.topic, Some("wifi"));
    assert_eq!(wifi.action.unwrap()["id"], "diagnostics.collect");
    assert!(catalog.start("unrecognized").is_err());
    let plan = catalog.plan("charge.mode", &["mode=firmware".into()]).unwrap();
    assert_eq!(plan["argv"], json!(["/usr/bin/uke-control", "charge", "mode", "firmware"]));
    assert_eq!(plan["confirmation_required"], true);
    assert!(catalog.plan("charge.mode", &["mode=--help".into()]).is_err());
}

#[test]
fn fixture_preserves_bounds_duplicate_refusals_and_path_admission() {
    let root = std::env::temp_dir().join(format!("uke-tui-fixture-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let input = root.join("fixture.json");
    let catalog = Catalog::load().unwrap();
    fs::write(&input, br#"{"schema":"org.uke.control.tui-fixture.v1","results":{"nfc.status":{"data":{"z":1,"a":2},"status":69.0,"delay_ms":84}}}"#).unwrap();
    let fixture = Fixture::load(&input, &catalog).unwrap();
    let record = fixture.result("nfc.status").unwrap();
    assert_eq!((record.status, record.delay, record.output.as_str()), (69, Duration::from_millis(84), "{\"a\":2,\"z\":1}"));
    assert!(fixture.result("nfc.off").is_none());
    let link = root.join("symlink");
    symlink(&input, &link).unwrap();
    assert!(Fixture::load(&link, &catalog).is_err());
    assert!(Fixture::load(&root, &catalog).is_err());
    for case in [
        r#"{"data":{"x":0,"x":1}}"#,
        r#"{"status":0,"status":1}"#,
        r#"{"unknown":0}"#,
        r#"{"data":2,"stdout":"duplicate"}"#,
        r#"{"delay_ms":3001}"#,
        r#"{"status":256}"#,
        r#"{"delay_ms":1.5}"#,
    ] {
        fs::write(&input, format!(r#"{{"schema":"org.uke.control.tui-fixture.v1","results":{{"nfc.status":{case}}}}}"#)).unwrap();
        assert!(Fixture::load(&input, &catalog).is_err(), "{case}");
    }
    let deep = format!("{}null{}", "[".repeat(41), "]".repeat(41));
    fs::write(&input, format!(r#"{{"schema":"org.uke.control.tui-fixture.v1","results":{{"nfc.status":{{"data":{deep}}}}}}}"#)).unwrap();
    assert!(Fixture::load(&input, &catalog).is_err());
    fs::write(&input, vec![b' '; 1024 * 1024 + 1]).unwrap();
    assert!(Fixture::load(&input, &catalog).err().unwrap().contains("1 MiB"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn handles_wide_cells_and_untrusted_output() {
    let locale = unsafe { libc::newlocale(libc::LC_CTYPE_MASK, c"C.UTF-8".as_ptr(), std::ptr::null_mut()) };
    assert!(!locale.is_null());
    let original = unsafe { libc::uselocale(locale) };
    let width = text::cells("İ界e\u{0301}");
    let clipped = text::clipped("界界\nB", 3);
    let wrapped = text::wrap(b"one two\nthree four", 7, 3);
    unsafe {
        libc::uselocale(original);
        libc::freelocale(locale);
    }
    assert_eq!(width, 4);
    assert_eq!(clipped, "界");
    assert_eq!(wrapped, ["one two", "three", "four"]);
    assert_eq!(text::wrap(b"x\ny", 50, 1), ["x", "[Display limit / Görüntüleme sınırı]"]);
    assert_eq!(text::sanitize(b"\x1b[2J\t\xe2\x80\xae\n\xff\0"), "\\u001b[2J    \\u202e\n�\\u0000");
}

#[test]
fn reviews_exact_arguments_and_separates_fixtures_reads_and_approval() {
    let catalog = Catalog::load().unwrap();
    let english = Language::English;
    let read = catalog.review("nfc.status", &Parameters::new()).unwrap();
    assert_eq!(read.admit(Mode::Fixture, english, "", false).unwrap(), Execution::Synthetic);
    assert_eq!(read.admit(Mode::ReadOnly, english, "", false).unwrap(), Execution::Capture);
    assert_eq!(read.arguments(), ["/usr/bin/uke-control", "--json", "nfc", "status"]);
    let interactive_read = catalog.review("display.vrr-status", &Parameters::new()).unwrap();
    assert_eq!(interactive_read.access(), Access::Root);
    assert_eq!(interactive_read.capture_timeout(), None);
    assert_eq!(interactive_read.admit(Mode::ReadOnly, english, "", false).unwrap(), Execution::Terminal);

    let maintenance = catalog.review("resize.prepare", &Parameters::new()).unwrap();
    assert_eq!(maintenance.confirmation(english), "resize.prepare");
    assert!(maintenance.admit(Mode::Live, english, "resize.prepare", false).is_err());
    assert!(maintenance.admit(Mode::Live, english, "Resize.prepare", true).is_err());
    assert!(maintenance.admit(Mode::ReadOnly, english, "resize.prepare", true).is_err());
    assert!(maintenance.admit(Mode::Fixture, english, "resize.prepare", true).is_err());
    assert_eq!(maintenance.admit(Mode::Live, english, "resize.prepare", true).unwrap(), Execution::Terminal);

    let packages = catalog.review("channel.set", &Parameters::from([("channel".into(), "stable".into())])).unwrap();
    assert_eq!(packages.confirmation(english), "APPLY");
    assert_eq!(packages.confirmation(Language::Turkish), "UYGULA");
    assert!(packages.admit(Mode::Live, Language::Turkish, "APPLY", true).is_err());
    let publication = catalog.review("report.publish", &Parameters::from([
        ("directory".into(), "/tmp/Fixture with spaces".into()), ("repository".into(), "owner/project".into()),
    ])).unwrap();
    assert_eq!(publication.confirmation(english), "owner/project");
    assert!(publication.arguments().iter().any(|argument| argument == "/tmp/Fixture with spaces"));
    assert!(publication.admit(Mode::Live, english, "owner/other", true).is_err());
}

#[test]
fn review_admits_metadata_for_every_existing_action() {
    fn sample(parameter: &Value) -> String {
        let default = parameter["default"].as_str().unwrap();
        if !default.is_empty() || parameter["optional"] == true {
            return default.into();
        }
        match parameter["kind"].as_str().unwrap() {
            "path" | "identifier" => "fixture".into(),
            "absolute_path" => "/tmp/fixture".into(),
            "clock_time" => "06:45".into(),
            "interface" => "eth0".into(),
            "usb_device" => "1-2".into(),
            "input_device" => "/dev/input/event0".into(),
            "partition_uuid" => "0123-abcd".into(),
            "rgb_hex" => "#123abc".into(),
            "swap_size" => "512".into(),
            "repository" => "owner/repo".into(),
            "integer" => parameter["minimum"].to_string(),
            "choice" => parameter["choices"][0]["value"].as_str().unwrap().into(),
            other => panic!("Unknown parameter kind {other}"),
        }
    }
    let catalog = Catalog::load().unwrap();
    let mut checked = BTreeSet::new();
    for menu in MENUS {
        for item in catalog.items(menu.id).unwrap() {
            if let Item::Action(action) = item {
                let id = action["id"].as_str().unwrap();
                let values = action["parameters"].as_array().unwrap().iter().map(|parameter|
                    (parameter["id"].as_str().unwrap().into(), sample(parameter))).collect();
                let review = catalog.review(id, &values).unwrap_or_else(|reason| panic!("{id}: {reason}"));
                assert_eq!(review.capture_timeout().is_some(), action["presentation"] == "capture", "{id}");
                assert!(checked.insert(id.to_owned()));
            }
        }
    }
    assert_eq!(checked, catalog_action_ids());
}

#[test]
fn saves_only_completed_private_receipts_without_overwriting() {
    let root = std::env::temp_dir().join(format!("uke-tui-receipt-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let path = root.join("result.json");
    let catalog = Catalog::load().unwrap();
    let review = catalog.review("nfc.status", &Parameters::new()).unwrap();
    let mut entry = Entry::new(&review);
    assert!(entry.save(path.to_str().unwrap(), Mode::Live).is_err());
    entry.running = false;
    entry.output = b"some \xff output".to_vec();
    entry.status = 1;
    entry.elapsed_ms = 120;
    for mode in [Mode::ReadOnly, Mode::Fixture] {
        assert!(entry.save(path.to_str().unwrap(), mode).is_err());
    }
    assert!(!path.exists());
    assert!(entry.save("-unsafe", Mode::Live).is_err());
    entry.save(path.to_str().unwrap(), Mode::Live).unwrap();
    let original = fs::read(&path).unwrap();
    let receipt: Value = serde_json::from_slice(&original).unwrap();
    assert_eq!(receipt["schema"], "org.uke.control.client-receipt.v1");
    assert_eq!(receipt["application_version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(receipt["exit_status"], 1);
    assert_eq!(receipt["action_id"], "nfc.status");
    assert_eq!(receipt["physical_acceptance"], Value::Null);
    assert_eq!(receipt["output"], "some � output");
    assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    assert!(entry.save(path.to_str().unwrap(), Mode::Live).is_err());
    let link = root.join("link");
    symlink(&path, &link).unwrap();
    assert!(entry.save(link.to_str().unwrap(), Mode::Live).is_err());
    assert_eq!(fs::read(path).unwrap(), original);
    fs::remove_dir_all(root).unwrap();
}
