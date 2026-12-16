// SPDX-License-Identifier: MIT
use super::*;
use std::collections::BTreeSet;
fn params<const N: usize>(p: [(&str, &str); N]) -> Parameters {
    p.into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
}
#[test]
fn action_and_tool_inventory() {
    let client = Client::new(None, false).unwrap();
    let source: Value =
        serde_json::from_str(include_str!("../../ukectl/data/action-catalog.json")).unwrap();
    assert_eq!(source["catalog"]["schema"], "org.uke.control.actions.v1");
    assert_eq!(source["catalog"]["api_version"], 1);
    let expected: BTreeSet<_> = include_str!("../../../tests/actions.txt").lines().collect();
    let mut found = BTreeSet::new();
    for action in client.catalog.search("", Language::English).unwrap() {
        let id = text(&action["id"]);
        assert!(found.insert(id));
        for field in ["inspect_action", "preview_action"] {
            if let Some(target) = action[field].as_str().filter(|s| !s.is_empty()) {
                client.catalog.action(target).unwrap();
            }
        }
        let defaults = client.catalog.defaults(id).unwrap();
        let template = source["templates"][id].as_array().unwrap();
        assert!(!template.is_empty());
        for arg in template {
            if let Some((_, rest)) = text(arg).split_once('{') {
                assert!(defaults.contains_key(rest.split_once('}').unwrap().0))
            }
        }
        if action["presentation"] == "capture" {
            assert_eq!(action["effect"], "read");
            assert_ne!(action["access"], "root");
            assert!(action["query_timeout_seconds"].as_u64().unwrap() > 0);
        }
    }
    assert_eq!(expected.len(), 143);
    assert_eq!(expected, found);
    assert_eq!(client.sections.len(), 13);
    for (_, _, _, ids) in &client.sections {
        for id in ids {
            client.catalog.action(id).unwrap();
        }
    }
    assert_eq!(client.tools.len(), 102);
    for tool in client.tools.iter() {
        let exe = &tool.command[0];
        assert!(exe.starts_with("/usr/") || matches!(exe.as_str(), "@news" | "@history"));
        assert!(!exe.contains("uke-control-qt"));
        for arg in &tool.command {
            if let Some(spec) = arg.strip_prefix('?') {
                assert!(spec.contains('|') || spec.contains('#'))
            }
        }
    }
}
#[test]
fn requests_and_confirmation() {
    let c = Client::new(None, true).unwrap();
    assert_eq!(
        c.plan("sensors.inventory", &Parameters::new())
            .unwrap()
            .arguments(),
        [
            "/usr/bin/ukectl",
            "--json",
            "sensors",
            "inventory",
            "--include-desktop"
        ]
    );
    for (id, p, last) in [
        (
            "charge.thresholds",
            params([("start", "70"), ("end", "80")]),
            "80",
        ),
        (
            "charge.night-schedule",
            params([("mode", "on"), ("wake", "07:30")]),
            "07:30",
        ),
        ("channel.set", params([("channel", "dev")]), "dev"),
        (
            "sensors.sample",
            params([("source", "hwmon3/temp1_input")]),
            "hwmon3/temp1_input",
        ),
    ] {
        let plan = c.plan(id, &p).unwrap();
        assert_eq!(plan.arguments().last().unwrap(), last);
        if id == "channel.set" {
            assert_eq!(handoff(&plan), ["channel=unstable"])
        }
    }
    for (id, p) in [
        (
            "charge.thresholds",
            params([("start", "81"), ("end", "80")]),
        ),
        (
            "charge.night-schedule",
            params([("mode", "on"), ("wake", "25:00")]),
        ),
        ("sensors.sample", params([("source", "--help")])),
        ("channel.set", params([("channel", "unstable")])),
        ("channel.set", params([("channel", "test")])),
        ("flashlight.level", params([("percent", "101")])),
    ] {
        assert!(c.plan(id, &p).is_err(), "{id}")
    }
    for (id, phrase) in [
        ("update.apply", "APPLY"),
        ("resize.prepare", "resize.prepare"),
    ] {
        let plan = c.plan(id, &Parameters::new()).unwrap();
        assert_eq!(plan.confirmation(Language::English), phrase);
        assert!(plan
            .admit(Mode::ReadOnly, Language::English, phrase, true)
            .is_err());
        assert!(plan
            .admit(Mode::Fixture, Language::English, phrase, true)
            .is_err());
        assert!(plan.admit(Mode::Live, Language::English, "", true).is_err());
        assert!(plan
            .admit(Mode::Live, Language::English, phrase, false)
            .is_err());
        assert_eq!(
            plan.admit(Mode::Live, Language::English, phrase, true),
            Ok(Execution::Terminal)
        );
    }
}
#[test]
fn simulation_rejects_unsafe_inputs() {
    let catalog = Catalog::load().unwrap();
    let dir = std::env::temp_dir().join(format!("uke-gtk-test-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("input");
    for item in [
        r#"{"status":{"status":-1}}"#,
        r#"{"status":{"stdout":false}}"#,
        r#"{},"results":{}"#,
        r#"{"bad.action":{}}"#,
        r#"{"status":{"delay_ms":30001}}"#,
    ] {
        std::fs::write(
            &path,
            format!(r#"{{"schema":"org.uke.control.tui-fixture.v1","results":{item}}}"#),
        )
        .unwrap();
        assert!(Fixture::load(&path, &catalog).is_err());
    }
    std::fs::write(&path,r#"{"schema":"org.uke.control.tui-fixture.v1","results":{"status":{"data":{"empty":null,"zero":0}}}}"#).unwrap();
    assert!(Fixture::load(&path, &catalog).is_ok());
    let link = dir.join("symlink");
    std::os::unix::fs::symlink(&path, &link).unwrap();
    assert!(Fixture::load(&link, &catalog).is_err());
    std::fs::remove_dir_all(dir).unwrap()
}
