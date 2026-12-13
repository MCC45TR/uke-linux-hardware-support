use std::process::Command;

use dbus::blocking::Connection;
use dbus::blocking::stdintf::org_freedesktop_dbus::Properties;

use crate::kwin_dbus::TIMEOUT;

pub(crate) type LayoutNames = (String, String, String);

pub(crate) fn plasma_locales(layouts: &[LayoutNames]) -> Vec<Option<&'static str>> {
    let codes: Vec<&str> = layouts.iter().map(|(code, _, _)| code.as_str()).collect();
    let configured = read_kconfig("LayoutList").filter(|list| !list.is_empty());
    if let Some(layout_list) = configured {
        return read_kconfig("VariantList").map_or_else(
            || vec![None; codes.len()],
            |variants| map_groups(&codes, &layout_list, &variants),
        );
    }

    if let Ok(layout_list) = std::env::var("XKB_DEFAULT_LAYOUT")
        && layout_list.split(',').eq(codes.iter().copied())
    {
        let variants = std::env::var("XKB_DEFAULT_VARIANT").unwrap_or_default();
        return map_groups(&codes, &layout_list, &variants);
    }

    if let Ok(system) = Connection::new_system() {
        let locale = system.with_proxy(
            "org.freedesktop.locale1",
            "/org/freedesktop/locale1",
            TIMEOUT,
        );
        let interface = "org.freedesktop.locale1";
        if let Ok(layout_list) = locale.get::<String>(interface, "X11Layout")
            && layout_list.split(',').eq(codes.iter().copied())
            && let Ok(variants) = locale.get::<String>(interface, "X11Variant")
        {
            return map_groups(&codes, &layout_list, &variants);
        }
    }

    vec![None; codes.len()]
}

fn read_kconfig(key: &str) -> Option<String> {
    let output = Command::new("kreadconfig6")
        .args(["--file", "kxkbrc", "--group", "Layout", "--key", key])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8(output.stdout).ok()?.trim_end().to_owned())
}

fn map_groups(codes: &[&str], layout_list: &str, variants: &str) -> Vec<Option<&'static str>> {
    if !layout_list.split(',').eq(codes.iter().copied()) {
        return vec![None; codes.len()];
    }
    let mut variants = variants.split(',').chain(std::iter::repeat(""));
    codes
        .iter()
        .map(|code| qt_locale(code, variants.next().unwrap_or("")))
        .collect()
}

fn qt_locale(code: &str, variant: &str) -> Option<&'static str> {
    if !variant.is_empty() {
        return match (code, variant) {
            ("tr", "f") => Some("tr_TR@f"),
            _ => None,
        };
    }
    Some(match code {
        "et" => "am_ET",
        "ara" => "ar_AR",
        "bg" => "bg_BG",
        "ca" => "fr_CA",
        "cn" => "zh_CN",
        "cz" => "cs_CZ",
        "de" => "de_DE",
        "dk" => "da_DK",
        "ee" => "et_EE",
        "epo" => "eo",
        "es" => "es_ES",
        "fi" => "fi_FI",
        "fr" => "fr_FR",
        "gb" => "en_GB",
        "gr" => "el_GR",
        "hr" => "hr_HR",
        "hu" => "hu_HU",
        "id" => "id_ID",
        "il" => "he_IL",
        "in" => "hi_IN",
        "ir" => "fa_FA",
        "it" => "it_IT",
        "jp" => "ja_JP",
        "kr" => "ko_KR",
        "latam" => "es_MX",
        "lv" => "lv_LV",
        "my" => "ms_MY",
        "nl" => "nl_NL",
        "no" => "nb_NO",
        "pl" => "pl_PL",
        "br" => "pt_BR",
        "pt" => "pt_PT",
        "ro" => "ro_RO",
        "rs" => "sr_SP",
        "ru" => "ru_RU",
        "se" => "sv_SE",
        "si" => "sl_SI",
        "sk" => "sk_SK",
        "al" => "sq_AL",
        "th" => "th_TH",
        "tr" => "tr_TR",
        "tw" => "zh_TW",
        "ua" => "uk_UA",
        "us" => "en_US",
        "vn" => "vi_VN",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_duplicate_turkish_groups_and_reordered_variants() {
        assert_eq!(
            map_groups(&["tr", "tr", "us"], "tr,tr,us", ",f"),
            [Some("tr_TR"), Some("tr_TR@f"), Some("en_US")]
        );
        assert_eq!(
            map_groups(&["tr", "us", "tr"], "tr,us,tr", "f,,"),
            [Some("tr_TR@f"), Some("en_US"), Some("tr_TR")]
        );
    }

    #[test]
    fn refuses_mismatched_lists_and_unavailable_variants() {
        assert_eq!(map_groups(&["tr", "us"], "us,tr", ",f"), [None, None]);
        assert_eq!(
            map_groups(&["tr", "us", "de"], "tr,us,de", "alt,dvorak"),
            [None, None, Some("de_DE")]
        );
    }
}
