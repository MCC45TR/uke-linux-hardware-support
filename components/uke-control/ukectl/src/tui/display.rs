// SPDX-License-Identifier: MIT

use super::{text, Language};
use serde_json::Value;
use std::fmt::Write as _;

fn label(name: &str, language: Language) -> String {
    let (en, tr) = match name {
        "available" => ("Available", "Kullanılabilir"),
        "availability" => ("Availability", "Kullanılabilirlik"),
        "component" => ("Component", "Bileşen"),
        "physical_acceptance" => ("Physical acceptance", "Fiziksel kabul"),
        "observed_boottime_ns" => ("Observation boottime (ns)", "Gözlem boot zamanı (ns)"),
        "source_sample_age_ms" => ("Source sample age (ms)", "Kaynak örnek yaşı (ms)"),
        "collection_span_ms" => ("Collection duration (ms)", "Toplama süresi (ms)"),
        "provider_verified" => ("Provider identity verified", "Sağlayıcı kimliği doğrulandı"),
        "profile_qualified" => ("Profile qualified", "Profil doğrulandı"),
        "query_exit_status" => ("Query exit status", "Sorgu çıkış kodu"),
        "snapshot_coherent" => ("Snapshot coherent", "Görüntü tutarlı"),
        "value" => ("Value", "Değer"),
        "validity" => ("Validity", "Geçerlilik"),
        "unit" => ("Unit", "Birim"),
        "reason" => ("Reason", "Neden"),
        "requested_percent" => ("Requested brightness (%)", "İstenen parlaklık (%)"),
        "brightness_percent" => ("Applied brightness (%)", "Uygulanan parlaklık (%)"),
        "status" => ("Status", "Durum"),
        "output" => ("Output", "Çıktı"),
        "error" => ("Error", "Hata"),
        "data" => ("Observations", "Okumalar"),
        "pending" => ("Pending channel", "Bekleyen kanal"),
        "pending_readable" => ("Private pending state readable", "Özel bekleyen durum okunabilir"),
        "selected" => ("Selected channel", "Seçili kanal"),
        "operation_id" => ("Operation ID", "İşlem kimliği"),
        "phase" => ("Phase", "Aşama"),
        "root_available_bytes" => ("Available root space (bytes)", "Boş kök alanı (bayt)"),
        "root_capacity_bytes" => ("Root capacity (bytes)", "Kök kapasitesi (bayt)"),
        "application_version" => ("Application version", "Uygulama sürümü"),
        "running_kernel" => ("Running kernel", "Çalışan kernel"),
        "schema" => ("Data schema", "Veri şeması"),
        "read_only" => ("Read-only query", "Salt okunur sorgu"),
        "sample_age_unknown" => ("Sample age unknown", "Örnek yaşı bilinmiyor"),
        _ => return name.replace('_', " "),
    };
    language.choose(en, tr).into()
}

fn render(value: &Value, name: &str, language: Language, depth: usize, visited: &mut usize, output: &mut String) {
    *visited += 1;
    if *visited > 4096 || depth > 24 {
        if *visited == 4097 {
            let _ = writeln!(output, "{}", language.choose("[Display bound; inspect raw JSON]",
                "[Görüntüleme sınırı; ham JSON'u inceleyin]"));
        }
        return;
    }
    let indent = "  ".repeat(depth);
    let label = label(name, language);
    match value {
        Value::Object(fields) if !fields.is_empty() => {
            if !name.is_empty() { let _ = writeln!(output, "{indent}{label}:"); }
            for (key, nested) in fields {
                render(nested, key, language, depth + usize::from(!name.is_empty()), visited, output);
            }
        }
        Value::Array(values) if !values.is_empty() => {
            let _ = writeln!(output, "{indent}{label}:");
            for (index, nested) in values.iter().enumerate() {
                render(nested, &format!("[{index}]"), language, depth + 1, visited, output);
            }
        }
        value => {
            output.push_str(&indent);
            if !name.is_empty() { let _ = write!(output, "{label}: "); }
            match value {
                Value::Null => output.push_str(language.choose("Not reported", "Bildirilmedi")),
                Value::Bool(true) => output.push_str(language.choose("Yes", "Evet")),
                Value::Bool(false) => output.push_str(language.choose("No", "Hayır")),
                Value::String(value) => output.push_str(value),
                value => { let _ = write!(output, "{value}"); }
            }
            output.push('\n');
        }
    }
}

pub fn result(bytes: &[u8], language: Language, raw: bool) -> String {
    let Ok(mut value) = crate::strict_json::parse_strict(bytes, 65) else {
        return text::sanitize(bytes);
    };
    value.sort_all_objects();
    if raw {
        return serde_json::to_string_pretty(&value).unwrap_or_else(|_| text::sanitize(bytes));
    }
    let mut output = String::new();
    let mut visited = 0;
    render(&value, "", language, 0, &mut visited, &mut output);
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_numeric_zero_false_and_missing_observations_distinct() {
        let data = br#"{"cycles":0,"physical_acceptance":null,"available":false,"label":"SYNTHETIC"}"#;
        let english = result(data, Language::English, false);
        assert!(english.contains("cycles: 0"));
        assert!(english.contains("Available: No"));
        assert!(english.contains("Physical acceptance: Not reported"));
        let turkish = result(data, Language::Turkish, false);
        assert!(turkish.contains("Kullanılabilir: Hayır"));
        assert!(turkish.contains("Fiziksel kabul: Bildirilmedi"));
        assert!(result(data, Language::Turkish, true).contains("\"physical_acceptance\": null"));
    }
}
