// SPDX-License-Identifier: MIT
use uke_gtk_providers::resource::{setting, Roots};
fn main() {
    let rows: Vec<_> = [
        "cpu.idle-governor", "memory.swappiness", "memory.thp", "memory.ksm",
        "memory.mglru", "storage.scheduler", "storage.read-ahead", "storage.requests",
        "storage.read-expire", "storage.write-expire", "storage.fifo-batch", "storage.writes-starved",
    ].iter().map(|id| setting(id, Roots::default())).collect();
    println!("{}", serde_json::Value::Array(rows));
}
