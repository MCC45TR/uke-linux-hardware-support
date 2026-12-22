// SPDX-License-Identifier: MIT
use uke_gtk_providers::application;
fn main() {
    println!(
        "{}",
        serde_json::json!({
            "applications": application::application_scopes(),
            "last": application::last_application_preset()
        })
    );
}
