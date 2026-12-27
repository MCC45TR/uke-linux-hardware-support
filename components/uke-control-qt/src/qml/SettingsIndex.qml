// SPDX-License-Identifier: MIT
import QtQuick

// Display categories are independent of the action catalog's fixed area numbers.
// A key is a topic or a topic/section. Links reuse the same destination.
QtObject {
    id: index
    required property var settings

    readonly property var groups: [
        {title: i18n("Device"), icon: "computer", areas: [1, 2, 4, 10]},
        {title: i18n("Access and applications"), icon: "applications-other", areas: [3, 11, 12]},
        {title: i18n("Management"), icon: "configure", areas: [5, 9, 6, 7]}
    ]
    readonly property var categories: [
        {area: 1, id: "power", title: i18n("Battery and charging"), icon: "battery", direct: "charging"},
        {area: 2, id: "display", title: i18n("Display and lights"), icon: "video-display"},
        {area: 4, id: "media", title: i18n("Sound and video"), icon: "audio-card"},
        {area: 10, id: "keyboard", title: i18n("Keyboard and touchpad"), icon: "input-keyboard-virtual", direct: "keyboard"},
        {area: 3, id: "connections", title: i18n("Connections"), icon: "network-wired"},
        {area: 11, id: "applications", title: i18n("Applications"), icon: "applications-other"},
        {area: 12, id: "security", title: i18n("Security"), icon: "security-high"},
        {area: 5, id: "storage", title: i18n("Storage"), icon: "drive-harddisk", direct: "storage"},
        {area: 9, id: "performance", title: i18n("Performance and sensors"), icon: "utilities-system-monitor"},
        {area: 6, id: "updates", title: i18n("System and updates"), icon: "system-software-update"},
        {area: 7, id: "diagnostics", title: i18n("Diagnostics and maintenance"), icon: "document-properties"}
    ]
    function category(area) {
        return categories.find(c => c.area === area) || {area: 0, id: "overview", title: i18n("Overview"), icon: "go-home"}
    }

    // Include secondary destinations and the release feed even when they are
    // not members of a legacy topic list. Never start a device query here.
    readonly property var entries: makeEntries()
    readonly property var shortcuts: ["charging/limits", "display/brightness", "usb", "keyboard"].map(key => entries[key])
    function destination(key) { return entries[key] }
    function makeEntries() {
        const result = {}
        const topics = {}
        for (const t of settings.topics(-1, "")) topics[t.id] = t
        function add(area, key, aliases, title, description, icon) {
            const [id, section] = key.split("/")
            const t = topics[id] || {}
            const item = {area, key, id, section: section || "", title: title || t.title || id,
                          description: description || t.description || "", icon: icon || t.icon || "configure",
                          path: category(area).title, aliases: aliases || ""}
            item.words = normalize([item.title, item.aliases, key].join(" "))
            item.fullText = normalize([item.words, item.description, item.path].join(" "))
            result[key] = item
        }
        add(1, "charging", "pil batarya battery charge güç")
        add(1, "charging/limits", "şarj sınır limit limiti yüzde pil batarya threshold charge",
            i18n("Charge limits"), i18n("Choose when charging starts and stops."))
        add(1, "charging/night", "gece zamanlama uyandırma schedule", i18n("Night charging"), i18n("Set the charging schedule."))
        add(1, "charging/health", "pil sağlığı döngü kapasite", i18n("Battery health"), i18n("Check reported battery health and capacity."))
        add(1, "charging/history", "pil geçmişi grafik", i18n("Battery history"), i18n("See how the charge level changed over time."))
        add(1, "charging/power", "adaptör protokol watt cihazı", i18n("Charger and power"), i18n("Inspect power readings and charging protocols."))
        add(1, "charging/wake", "uyku uyandırma", i18n("Sleep and wake"), i18n("Check which sources can wake the tablet."))

        add(2, "display", "ekran display")
        add(2, "display/brightness", "parlaklık otomatik ışık", i18n("Screen brightness"), i18n("Adjust brightness manually or use ambient light."))
        add(2, "display/color", "true tone renk beyaz denge ortam", i18n("Colors"), i18n("Adjust the color profile and white balance."))
        add(2, "display/refresh", "dönüş döndürme yenileme hızı hz vrr rotation", i18n("Rotation and refresh rate"), i18n("Choose when the screen rotates and adjust refresh settings."))
        add(2, "display/touch", "ıslak dokunma filtresi wet touch", i18n("Touchscreen"), i18n("Reduce accidental touches on a wet screen."))
        add(2, "sensors/gestures", "kaldırınca uyandır ekranı aç elde tut lift to wake keep awake", i18n("Screen gestures"), i18n("Turn on the screen when you lift the tablet."), "input-tablet")
        add(2, "display/wireless", "kablosuz ekran yansıt alıcı miracast mirror receive android auto", i18n("Wireless display"), i18n("Send or receive a screen with Miracast."))
        add(2, "usb/external", "monitör dp displayport usb-c ekran harici kablolu dock dsc", i18n("External display"), i18n("Check DisplayPort speeds and supported display modes."), "video-display")
        add(2, "flashlight", "fener el feneri torch ışık")
        add(2, "led", "led bildirim ışığı ışık renk")
        add(2, "display/video", "video oynatma kuyruk fps", i18n("Video playback"), i18n("Match the refresh rate to the video."))
        add(2, "display/performance", "fps gösterge ekran performansı", i18n("Display performance"), i18n("Inspect frame rates and display resources."))
        add(2, "display/kwin", "kwin uyumluluk grafik", i18n("KWin compatibility"), i18n("Review graphics options for the next KWin start."))

        add(4, "sound", "ses mikrofon hoparlör kulaklık öncelik priorities playback recording")
        add(4, "immersive-media", "dolby atmos vision")
        add(4, "hdr-conversion", "hdr sdr dönüştür")
        add(10, "keyboard", "klavye sanal klavye keyboard", i18n("On-screen keyboard"), i18n("Choose when the keyboard appears."), "input-keyboard-virtual")
        add(10, "keyboard/languages", "dil yazma öneri hunspell", i18n("Languages and typing"), i18n("Choose languages and typing preferences."))
        add(10, "keyboard/layout", "düzen boyut tuş ok yükseklik", i18n("Layout and size"), i18n("Set keyboard height and choose extra keys."))
        add(10, "keyboard/appearance", "görünüm saydamlık tuş önizleme", i18n("Appearance"), i18n("Adjust key previews and opacity."))
        add(10, "keyboard/static", "sabit statik mod", i18n("Static mode"), i18n("Adjust how the keyboard and touchpad share space."))
        add(10, "keyboard/touchpad", "touchpad dokunmatik yüzey imleç hızı pointer", i18n("Touchpad"), i18n("Adjust pointer speed and touchpad width."), "input-touchpad")
        add(10, "keyboard/pc", "pc klavyesi", i18n("PC keyboard"), i18n("Configure the PC keyboard layout."))

        add(3, "usb", "usb veri engelle sadece şarj yalnızca şarj aygıtlar charge only")
        add(3, "ethernet", "kablolu ağ ethernet")
        add(3, "remote-desktop", "uzak masaüstü paylaş rdp ssh")
        add(3, "nfc", "nfc etiket ndef")
        add(3, "infrared", "kızılötesi kumanda nec")
        add(3, "usb/developer", "usb geliştirici seri serial", i18n("USB developer mode"), i18n("Check developer connection options."))
        add(11, "waydroid", "android uygulamaları waydroid google play gapps vanilla", i18n("Android applications"), i18n("Review options for installing or opening Waydroid."), "system-software-install")
        add(11, "fex-apps", "fex x86 kısayol")
        add(11, "local-ai", "yerel yapay zeka gguf llama")
        add(12, "face-unlock", "yüz kilit açma")
        add(12, "usb/locked", "kilitliyken usb kilit ekranı koruma", i18n("USB access while locked"), i18n("Choose whether to block new USB devices while locked."), "security-high")
        add(12, "storage/encryption", "disk şifreleme luks şifre çözme", i18n("Disk encryption"), i18n("Check encryption and review changes before restarting."), "security-high")

        add(5, "storage", "depolama boş alan disk bölümler partitions")
        add(5, "storage/files", "kopyala dosya arşiv klasör", i18n("Copy files and archive folders"), i18n("Run a background job with read and write limits."))
        add(5, "storage/disk", "disk performans gecikme kuyruk", i18n("Disk performance"), i18n("Inspect storage activity and latency."))
        add(5, "storage/ufs", "ufs hata sayaç", i18n("UFS error counters"), i18n("Compare storage controller error counts."))
        add(9, "manager-overview", "senemos kernel manager performans özet")
        add(9, "profiles", "uygulama profil mesa shader thp cpu boost")
        add(9, "cpu", "işlemci cpu çekirdek hız")
        add(9, "gpu", "grafik işlemcisi gpu adreno")
        add(9, "memory", "bellek ram swap takas zram")
        add(9, "thermal", "ısı sıcaklık uyku uyanma soğutma")
        add(9, "sensors", "sensör ivmeölçer ölçüm grafik")
        add(6, "updates", "güncelleme yazılım kanal stable dev")
        add(6, "changelog", "yenilikler neler yeni sürüm notları")
        add(6, "splash", "plymouth açılış ekranı fastboot recovery kurtarma")
        add(6, "kernel", "kernel çekirdek slot yuva açılış a/b boot")
        add(6, "kernel/startup", "android açılış fedora başlangıç dual boot kapak", i18n("Startup system"), i18n("Review Fedora and Android startup choices on supported devices."))
        add(6, "about", "cihaz donanım kamera firmware")
        add(6, "about-uke", "hakkında lisans sürüm")
        add(7, "system-errors", "sistem hata uyarı günlük log")
        add(7, "diagnostics", "çekirdek tanılama")
        add(7, "support", "destek rapor günlük log hata")
        add(7, "snapshots", "kayıtlı ölçüm gözlem karşılaştır")
        add(7, "recovery", "kurtarma bakım disk boyutu singleboot multiboot")
        add(7, "catalog", "uzman araçları teknik eylem katalog", i18n("Expert tools"), i18n("Search technical actions by name, category or type."), "utilities-terminal")
        for (const area of [1, 2, 3, 4]) {
            for (const link of settings.nativeLinks(area)) {
                const owner = link.id === "kcm_screenlocker" ? 12 : area
                add(owner, link.id, "KDE", link.title, i18n("Open in KDE System Settings"), "preferences-system")
            }
        }
        return result
    }
    function normalize(value) {
        return value.toLowerCase().normalize("NFD").replace(/[\u0300-\u036f]/g, "")
                    .replace(/ı/g, "i").replace(/[-/]+/g, " ").trim().replace(/\s+/g, " ")
    }
    function search(value) {
        const query = normalize(value)
        if (!query) return shortcuts
        const words = query.split(" ")
        const found = []
        for (const item of Object.values(entries)) {
            if (!words.every(word => item.fullText.includes(word))) continue
            const score = item.key === "keyboard" && ["klavye", "sanal klavye"].includes(query) ? -1
                        : item.key === "charging/limits" && ["pil", "batarya", "sarj"].includes(query) ? -1
                        : normalize(item.title) === query || item.key === query ? 0
                        : item.words.includes(query) ? 1
                        : words.every(word => item.words.includes(word)) ? 2 : 3
            found.push({item, score, order: found.length})
        }
        if (found.length === 0) {
            // Keep existing SDK action names and IDs searchable.
            return settings.topics(-1, value).map(t => entries[t.id]).filter(Boolean)
        }
        found.sort((a,b) => a.score - b.score || a.order - b.order)
        return found.map(match => match.item)
    }
}
