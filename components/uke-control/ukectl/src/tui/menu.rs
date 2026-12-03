// SPDX-License-Identifier: MIT

use super::Language;
use serde_json::Value;

#[derive(Debug)]
pub struct Menu {
    pub id: &'static str,
    pub parent: &'static str,
    title: [&'static str; 2],
    description: [&'static str; 2],
    topic: Option<(&'static str, &'static str)>,
}

impl Menu {
    const fn new(
        id: &'static str,
        parent: &'static str,
        title: [&'static str; 2],
        description: [&'static str; 2],
    ) -> Self {
        Self { id, parent, title, description, topic: None }
    }

    const fn with_action(mut self, action: &'static str, topic: &'static str) -> Self {
        self.topic = Some((action, topic));
        self
    }

    pub fn title(&self, language: Language) -> &'static str {
        self.title[language as usize]
    }

    pub fn description(&self, language: Language) -> &'static str {
        self.description[language as usize]
    }

    pub fn diagnostic(&self) -> Option<(&'static str, &'static str)> {
        self.topic
    }
}

pub const MENUS: &[Menu] = &[
    Menu::new("home", "",
        ["Categories", "Kategoriler"],
        ["Choose what you want to manage.", "Yönetmek istediğiniz alanı seçin."]),
    Menu::new("general", "home",
        ["Device overview", "Cihaza genel bakış"],
        ["Status, workload and hardware information", "Durum, iş yükü ve donanım bilgileri"]),
    Menu::new("power", "home",
        ["Power & battery", "Güç ve batarya"],
        ["Battery health, charging and sleep", "Batarya sağlığı, şarj ve uyku"]),
    Menu::new("screen", "home",
        ["Display & desktop", "Ekran ve masaüstü"],
        ["Brightness, rotation, displays and lights", "Parlaklık, döndürme, ekranlar ve ışıklar"]),
    Menu::new("connections", "home",
        ["Connections", "Bağlantılar"],
        ["USB, Ethernet, NFC and wireless diagnostic reports", "USB, Ethernet, NFC ve kablosuz tanılama raporları"]),
    Menu::new("input", "home",
        ["Sensors & touch", "Sensörler ve dokunmatik"],
        ["Sensor readings and input diagnostics", "Sensör okumaları ve giriş tanılaması"]),
    Menu::new("media", "home",
        ["Audio & camera", "Ses ve kamera"],
        ["Available audio and camera observations", "Mevcut ses ve kamera gözlemleri"]),
    Menu::new("disks", "home",
        ["Storage & recovery", "Depolama ve kurtarma"],
        ["Disks, swap and guarded maintenance", "Diskler, takas ve korumalı bakım"]),
    Menu::new("updates", "home",
        ["Updates", "Güncellemeler"],
        ["Repository channel and package updates", "Depo kanalı ve paket güncellemeleri"]),
    Menu::new("support", "home",
        ["Diagnostics & support", "Tanılama ve destek"],
        ["Reports, snapshots and troubleshooting", "Raporlar, anlık görüntüler ve sorun giderme"]),
    Menu::new("advanced", "home",
        ["Developer tools", "Geliştirici araçları"],
        ["API information and optional hardware tests", "API bilgileri ve isteğe bağlı donanım testleri"]),
    Menu::new("battery", "power",
        ["Battery", "Batarya"],
        ["Charge level, health and cell information", "Doluluk, sağlık ve hücre bilgileri"]),
    Menu::new("charging", "power",
        ["Charging", "Şarj"],
        ["Charging status, policy and end threshold", "Şarj durumu, politika ve bitiş eşiği"]),
    Menu::new("charge-expert", "power",
        ["Charging: advanced", "Şarj: gelişmiş"],
        ["Admission, protection and qualified helper operations", "Kabul, koruma ve nitelendirilmiş yardımcı işlemleri"]),
    Menu::new("sleep", "power",
        ["Sleep & wake", "Uyku ve uyandırma"],
        ["Inspect or request wake settings", "Uyandırma ayarlarını inceleyin veya isteyin"]),
    Menu::new("display", "screen",
        ["Display connections", "Ekran bağlantıları"],
        ["DisplayPort, lanes, compression and refresh policy", "DisplayPort, hatlar, sıkıştırma ve yenileme politikası"]),
    Menu::new("desktop", "screen",
        ["Desktop & brightness", "Masaüstü ve parlaklık"],
        ["Session, rotation and screen brightness", "Oturum, döndürme ve ekran parlaklığı"]),
    Menu::new("lights", "screen",
        ["Flashlight & LED", "Fener ve LED"],
        ["Flashlight and notification light", "Fener ve bildirim ışığı"]),
    Menu::new("usb", "connections",
        ["USB", "USB"],
        ["Role, power, CDC and transition recovery", "Rol, güç, CDC ve geçiş kurtarma"]),
    Menu::new("network", "connections",
        ["Ethernet", "Ethernet"],
        ["Wired network status and profile", "Kablolu ağ durumu ve profili"]),
    Menu::new("nfc", "connections",
        ["NFC", "NFC"],
        ["NFC observations and state request", "NFC gözlemleri ve durum isteği"]),
    Menu::new("wifi", "connections",
        ["Wi-Fi diagnostic report", "Wi-Fi tanılama raporu"],
        ["Collect existing state; no scanning or connection changes", "Mevcut durumu topla; tarama veya bağlantı değişikliği yok"]).with_action("diagnostics.collect", "wifi"),
    Menu::new("bluetooth", "connections",
        ["Bluetooth diagnostic report", "Bluetooth tanılama raporu"],
        ["Collect existing state; no discovery or pairing", "Mevcut durumu topla; keşif veya eşleştirme yok"]).with_action("diagnostics.collect", "bluetooth"),
    Menu::new("storage", "disks",
        ["Disks & swap", "Diskler ve takas"],
        ["Inventory, roots and swap settings", "Envanter, kökler ve takas ayarları"]),
    Menu::new("recovery", "disks",
        ["Recovery & maintenance", "Kurtarma ve bakım"],
        ["Read checks first; maintenance requires explicit approval", "Önce salt okunur denetimler; bakım açık onay gerektirir"]),
];

pub fn menu(id: &str) -> Result<&'static Menu, String> {
    MENUS.iter().find(|entry| entry.id == id)
        .ok_or_else(|| "Unknown menu".into())
}

pub(super) fn owner(action: &Value) -> Result<&'static Menu, String> {
    let id = action["id"].as_str().ok_or("Invalid action identifier")?;
    let category = action["category"].as_str().ok_or("Invalid action category")?;
    let destination = match id {
        "capabilities" => "advanced",
        "overview.nfc" => "nfc",
        id if id.starts_with("nfc.") => "nfc",
        id if id.starts_with("usb.") => "usb",
        id if id.starts_with("resize.") || id.starts_with("singleboot.") ||
            id.starts_with("multiboot.") => "recovery",
        _ if category == "charge" => match id {
            "overview.charge" | "charge.status" | "charge.settings" | "charge.modes" |
            "charge.plan" | "charge.temporary-preview" | "charge.mode" | "charge.limit" |
            "charge.thresholds" | "charge.night" | "charge.night-schedule" | "charge.night-status" => "charging",
            _ => "charge-expert",
        },
        _ => legacy(category),
    };
    menu(destination)
}

pub(super) fn legacy(id: &str) -> &str {
    match id {
        "overview" => "general",
        "charge" => "charging",
        "wake" => "sleep",
        "sensors" => "input",
        "diagnostics" => "support",
        "developer" => "advanced",
        _ => id,
    }
}

#[derive(Debug)]
pub enum Item<'a> {
    Menu(&'static Menu),
    Action(&'a Value),
}

pub(super) fn items<'a>(id: &str, descriptors: &'a [Value]) -> Result<Vec<Item<'a>>, String> {
    menu(id)?;
    let mut entries: Vec<_> = MENUS.iter().filter(|entry| entry.parent == id)
        .map(Item::Menu).collect();
    let mut requests = Vec::new();
    for descriptor in descriptors {
        if owner(descriptor)?.id == id {
            let entry = Item::Action(descriptor);
            if descriptor["effect"] == "read" {
                entries.push(entry);
            } else {
                requests.push(entry);
            }
        }
    }
    entries.extend(requests);
    Ok(entries)
}

pub(super) fn trail(target: &'static Menu) -> Result<Vec<&'static Menu>, String> {
    let mut current = target;
    let mut trail = Vec::new();
    while current.id != "home" {
        if trail.len() >= MENUS.len() {
            return Err("Menu path contains a cycle".into());
        }
        trail.push(current);
        current = menu(current.parent)?;
    }
    trail.reverse();
    Ok(trail)
}
