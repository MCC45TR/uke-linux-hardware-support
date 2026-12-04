// SPDX-License-Identifier: MIT

use super::*;

const BOOT: &str = "fb429a0a3ab741a18bdd0854c650be4c";

fn rows(entries: impl IntoIterator<Item = Value>, complete: bool) -> Journal {
    let mut output = Vec::new();
    for entry in entries {
        output.extend_from_slice(entry.to_string().as_bytes());
        output.push(b'\n');
    }
    Journal { output, complete }
}

#[test]
fn groups_boots_deduplicates_filters_and_preserves_binary_journal_messages() {
    let mut requests = Vec::new();
    let result = scan(Vec::new(), None, |arguments| {
        requests.push(arguments.to_vec());
        match requests.len() {
            1 => Journal { complete: true, output: json!([
                {"index":-1,"boot_id":"foreign", "first_entry":0},
                {"index":0,"boot_id":BOOT,"first_entry":15677990000_i64}
            ]).to_string().into_bytes() },
            2 => rows([json!({"__CURSOR":"one","MESSAGE":[70,255,0,122],"PRIORITY":"4",
                "__MONOTONIC_TIMESTAMP":"4000", "__REALTIME_TIMESTAMP":"15678000000",
                "_SYSTEMD_USER_UNIT":"app.session","_COMM":"fallback"})], true),
            3 => rows([json!({"__CURSOR":"one","MESSAGE":"duplicate"}),
                json!({"__CURSOR":"two","MESSAGE":"timed out", "__MONOTONIC_TIMESTAMP":"9000"})], true),
            _ => panic!("unexpected journal query"),
        }
    });
    let current = &result["boots"][0];
    assert_eq!(current["id"], BOOT);
    assert_eq!(current["start_ms"], 15677990);
    assert_eq!(current["rows"][0]["cursor"], "two");
    assert_eq!(current["rows"][1]["level"], "warning");
    assert_eq!(current["rows"][1]["time_ms"], 15678000);
    assert_eq!(current["rows"][1]["message"], "F��z");
    assert_eq!(current["rows"][1]["source"], "app.session");
    assert_eq!(current["limited"], false);
    assert_eq!(result["notice"], "");
    assert_eq!(requests.len(), 3);
    assert!(requests[1].contains(&"--priority=warning".to_owned()));
    assert!(requests[2].iter().any(|option| option.starts_with("--grep=")));
}

#[test]
fn advances_only_the_selected_boot_and_retains_a_partial_scan_cursor() {
    let older = json!({"id": BOOT, "cursors": ["first", ""], "rows": [{"cursor":"prior", "monotonic":1500}]});
    let unchanged = json!({"id": BOOT, "cursors": ["unchanged", ""]});
    let mut calls = 0;
    let result = scan(vec![unchanged.clone(), older], Some(1), |arguments| {
        calls += 1;
        assert!(arguments.contains(&"--after-cursor=first".to_owned()));
        rows((0..=MAX_ROWS).map(|index| json!({
            "__CURSOR": format!("row-{index}"), "__MONOTONIC_TIMESTAMP": index, "MESSAGE":"failure"
        })), false)
    });
    assert_eq!(calls, 1);
    assert_eq!(result["notice"], "incomplete");
    assert_eq!(result["boots"][0], unchanged);
    let result = &result["boots"][1];
    assert_eq!(result["rows"].as_array().unwrap().len(), MAX_ROWS + 1);
    assert_eq!(result["rows"][0]["cursor"], "prior");
    assert_eq!(result["cursors"][0], "row-999");
    assert_eq!(result["cursors"][1], "");
    assert_eq!(result["limited"], true);
}
