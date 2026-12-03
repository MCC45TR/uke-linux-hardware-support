// SPDX-License-Identifier: MIT

pub mod runtime_pm;
pub mod ufs;
pub mod variant;

use crate::sysfs::Sysfs;
use serde_json::{json, Value};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const MAX_BYTES: usize = 1024 * 1024;
const COMPATIBLES: &[(&str, &str)] = &[
    ("qcom,cam-sensor", "camera_sensor"), ("qcom,cam-i2c-sensor", "camera_sensor"),
    ("ovti,ov13b10", "camera_sensor"), ("qcom,cliffs-camcc", "camera_clock"),
    ("qcom,pineapple-camcc", "camera_clock"), ("qcom,sm8550-camss", "camera_isp"),
    ("qcom,sm8650-camss", "camera_isp"), ("qcom,q6apm", "audio_apm"),
    ("qcom,q6prm", "audio_prm"), ("qcom,spf_core", "audio_oem_service"),
    ("qcom,audio_prm", "audio_oem_service"), ("qcom,spf-core-platform", "audio_oem_machine"),
    ("qcom,pineapple-asoc-snd", "audio_oem_machine"), ("foursemi,fs16xx", "speaker_amplifier"),
    ("foursemi,fs19xx", "speaker_amplifier"), ("xiaomi,uke-ssc-sensors", "ssc_firmware"),
    ("xiaomi,uke-ssc-sensor", "ssc_sensor"), ("xiaomi,uke-accessory-profile", "accessory_profile"),
    ("fm,fm19511", "nfc_tag"), ("ir-spi-led", "infrared_transmitter"),
    ("qcom,wcd9390-codec", "audio_codec"), ("qcom,wcd9395-codec", "audio_codec"),
    ("qcom,wcd939x-codec", "audio_oem_codec"), ("xiaomi,uke-wcd939x-typec", "usb_switch"),
    ("qcom,adreno-43030b00", "gpu"), ("qcom,adreno-gmu-732", "gpu_controller"),
    ("qcom,cliffs7-llcc", "system_cache"), ("qcom,sm7675-llcc", "system_cache"),
    ("qcom,bwmon4", "bandwidth_monitor"), ("qcom,bwmon5", "bandwidth_monitor"),
    ("qcom,memlat", "memory_latency_policy"), ("qcom,dcvs", "memory_frequency_policy"),
    ("qcom,cliffs-cdsp-pas", "compute_dsp"), ("qcom,sm7675-cdsp-pas", "compute_dsp"),
];

const GROUPS: &[(&str, &str, &[&str])] = &[
    ("alsa", "sys/class/sound", &["id", "dev"]),
    ("video", "sys/class/video4linux", &["name", "index", "dev"]),
    ("media", "sys/class/media", &["dev"]),
    ("gpr", "sys/bus/aprbus/devices", &[]),
    ("soundwire", "sys/bus/soundwire/devices", &["modalias"]),
    ("input", "sys/class/input", &["name", "capabilities/ev", "capabilities/key", "capabilities/abs", "properties"]),
    ("leds", "sys/class/leds", &["max_brightness"]),
    ("drm", "sys/class/drm", &["dev"]),
    ("accelerators", "sys/class/accel", &["dev"]),
    ("nfc_tags", "sys/class/misc", &["dev"]),
    ("infrared", "sys/class/lirc", &["dev"]),
    ("cpu_policies", "sys/devices/system/cpu/cpufreq", &[
        "affected_cpus", "scaling_driver", "scaling_governor", "scaling_min_freq", "scaling_max_freq", "cpuinfo_max_freq",
    ]),
    ("devfreq", "sys/class/devfreq", &["governor", "available_frequencies", "min_freq", "max_freq"]),
];

fn directory(sys: &Sysfs, path: &Path) -> bool {
    sys.resolve(path).is_some_and(|path| path.is_dir())
}

fn numbered(path: &Path, prefix: &str) -> bool {
    path.file_name().and_then(|name| name.to_str()).and_then(|name| name.strip_prefix(prefix))
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()))
}

fn bitmap_bit(bitmap: Option<&[u8]>, bit: usize) -> Option<bool> {
    let mut words = Vec::new();
    for word in std::str::from_utf8(bitmap?).ok()?.split_ascii_whitespace() {
        if words.len() == 32 {
            return None;
        }
        if !word.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        words.push(u64::from_str_radix(word, 16).ok()?);
    }
    if words.is_empty() { return None; }
    Some(words.iter().rev().nth(bit / 64).is_some_and(|word| word & (1 << (bit % 64)) != 0))
}

fn dt_strings(bytes: &[u8]) -> Option<Vec<String>> {
    let bytes = bytes.strip_suffix(b"\0")?;
    bytes.split(|byte| *byte == 0).map(|value| {
        (!value.is_empty()).then(|| String::from_utf8_lossy(value).into_owned())
    }).collect()
}

fn effective_status(sys: &Sysfs, node: &Path, base: &Path) -> Result<Option<bool>, String> {
    for node in node.ancestors().take_while(|node| node.starts_with(base)) {
        let status = node.join("status");
        match fs::symlink_metadata(&status) {
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(_) => return Ok(None),
            Ok(_) => {}
        }
        let Some(bytes) = sys.attribute_bytes(&status)? else { return Ok(None) };
        if !bytes.ends_with(b"\0") { return Ok(None); }
        if !matches!(bytes.as_slice(), b"okay\0" | b"ok\0") { return Ok(Some(false)); }
    }
    Ok(Some(true))
}

struct Budget {
    start: Instant,
    bytes: usize,
}

impl Budget {
    fn check_time(&self) -> Result<(), String> {
        if self.start.elapsed() > Duration::from_secs(5) {
            return Err("Hardware metadata time budget exceeded".into());
        }
        Ok(())
    }

    fn push(&mut self, objects: &mut Vec<Value>, object: Value) -> Result<(), String> {
        self.bytes += object.to_string().len() + 1;
        if self.bytes > MAX_BYTES {
            return Err("Hardware snapshot exceeds 1 MiB".into());
        }
        objects.push(object);
        Ok(())
    }
}

fn configured_node(sys: &Sysfs, base: &Path, path: &Path) -> Result<Option<Value>, String> {
    let Some(compatible) = sys.attribute_bytes(&path.join("compatible"))? else { return Ok(None) };
    let Some((name, stage)) = COMPATIBLES.iter().find(|(name, _)| {
        compatible.split_inclusive(|byte| *byte == 0).any(|item| item.strip_suffix(b"\0") == Some(name.as_bytes()))
    }) else { return Ok(None) };
    let relative = path.strip_prefix(base).map_err(|_| "Device tree metadata escaped its root")?;
    let mut entry = json!({
        "path": relative.to_string_lossy(), "stage": stage, "matched_compatible": name,
        "reported_status": sys.attribute(&path.join("status"))?,
        "effective_available": effective_status(sys, path, base)?,
        "model": sys.attribute(&path.join("model"))?, "label": sys.attribute(&path.join("label"))?,
    });
    if *stage == "ssc_sensor" {
        entry["transport"] = json!("qualcomm-ssc");
        entry["identity_confirmed"] = json!(false);
        entry["ssc_datatype"] = json!(sys.attribute(&path.join("qcom,ssc-datatype"))?);
        entry["model_candidates"] = json!(sys.attribute_bytes(&path.join("xiaomi,model-candidates"))?
            .as_deref().and_then(dt_strings));
    } else if *stage == "accessory_profile" {
        entry["connected"] = Value::Null;
        entry["pen_model"] = json!(sys.attribute(&path.join("pen-model"))?);
        entry["keyboard_model"] = json!(sys.attribute(&path.join("keyboard-model"))?);
    }
    Ok(Some(entry))
}

fn configured_nodes(sys: &Sysfs, base: PathBuf, budget: &mut Budget) -> Result<Vec<Value>, String> {
    let Some(base) = sys.resolve(&base) else { return Ok(Vec::new()) };
    const ENUMERATE: &str = "Device tree metadata could not be enumerated";
    let mut iterators = vec![fs::read_dir(&base).map_err(|_| ENUMERATE)?];
    let mut entries = Vec::new();
    let mut count = 0;
    while let Some(iterator) = iterators.last_mut() {
        budget.check_time()?;
        let Some(entry) = iterator.next() else { iterators.pop(); continue };
        count += 1;
        if count > 32768 { return Err("Device tree metadata exceeds node budget".into()); }
        let entry = entry.map_err(|_| ENUMERATE)?;
        // DirEntry::file_type does not follow symlinks.
        if !entry.file_type().map_err(|_| ENUMERATE)?.is_dir() { continue; }
        let path = entry.path();
        if let Some(object) = configured_node(sys, &base, &path)? {
            budget.push(&mut entries, object)?;
        }
        iterators.push(fs::read_dir(path).map_err(|_| ENUMERATE)?);
    }
    Ok(entries)
}

pub fn snapshot(root: &Path) -> Result<Value, String> {
    let sys = Sysfs::new(root)?;
    let mut budget = Budget { start: Instant::now(), bytes: 0 };
    let mut result = json!({
        "schema": "org.uke.control.hardware.v1", "live": sys.root() == Path::new("/"),
        "read_only": true, "device_nodes_opened": false, "firmware_rpcs_performed": false,
        "coherence": "sequential_metadata_reads", "physical_acceptance": null,
        "speaker_stimulus_admitted": false, "capture_admitted": false, "feature_support_inferred": false,
    });
    for &(name, relative, fields) in GROUPS {
        budget.check_time()?;
        let class = sys.root().join(relative);
        let mut devices = Vec::new();
        for path in sys.entries(&class)? {
            budget.check_time()?;
            let file = path.file_name().unwrap_or_default().to_string_lossy();
            if !directory(&sys, &path) || (name == "nfc_tags" && file != "fm-ntag") { continue; }
            let mut item = sys.object(&path, fields)?;
            if name == "input" && file.starts_with("input") {
                let keys = sys.attribute_bytes(&path.join("capabilities/key"))?;
                let axes = sys.attribute_bytes(&path.join("capabilities/abs"))?;
                item["pen_advertised"] = json!(bitmap_bit(keys.as_deref(), 320));
                item["pressure_advertised"] = json!(bitmap_bit(axes.as_deref(), 24));
                item["tilt_x_advertised"] = json!(bitmap_bit(axes.as_deref(), 26));
                item["tilt_y_advertised"] = json!(bitmap_bit(axes.as_deref(), 27));
            }
            budget.push(&mut devices, item)?;
        }
        result[name] = json!({"class_present": sys.resolve(&class).is_some(), "devices": devices});
    }
    let mut caches = Vec::new();
    for cpu in sys.entries(&sys.root().join("sys/devices/system/cpu"))? {
        budget.check_time()?;
        if !numbered(&cpu, "cpu") || !directory(&sys, &cpu) { continue; }
        let directory_path = cpu.join("cache");
        let mut entries = Vec::new();
        for entry in sys.entries(&directory_path)? {
            budget.check_time()?;
            if !numbered(&entry, "index") || !directory(&sys, &entry) { continue; }
            budget.push(&mut entries, sys.object(&entry, &[
                "level", "type", "size", "shared_cpu_list", "coherency_line_size", "number_of_sets", "ways_of_associativity",
            ])?)?;
        }
        caches.push(json!({"cpu": cpu.file_name().unwrap_or_default().to_string_lossy(),
            "class_present": sys.resolve(&directory_path).is_some(), "caches": entries}));
    }
    result["cpu_caches"] = json!(caches);
    let base = sys.root().join("sys/firmware/devicetree/base");
    result["identity"] = json!({
        "board": sys.attribute(&base.join("model"))?, "processor": sys.attribute(&base.join("cpus/model"))?,
        "ram_type": sys.attribute(&base.join("memory/model"))?,
        "pen_model": sys.attribute(&base.join("firmware/uke-accessories/pen-model"))?,
        "keyboard_model": sys.attribute(&base.join("firmware/uke-accessories/keyboard-model"))?,
    });
    result["configured_nodes"] = json!(configured_nodes(&sys, base, &mut budget)?);
    result["elapsed_ms"] = json!(budget.start.elapsed().as_millis() as u64);
    if result.to_string().len() > MAX_BYTES { return Err("Hardware snapshot exceeds 1 MiB".into()); }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn keeps_inherited_dt_status_and_exact_input_bits() {
        let root = std::env::temp_dir().join(format!("ukectl-hardware-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let base = root.join("sys/firmware/devicetree/base");
        let parent = base.join("soc");
        let node = parent.join("sensor");
        fs::create_dir_all(&node).unwrap();
        fs::write(parent.join("status"), b"disabled\0").unwrap();
        fs::write(node.join("compatible"), b"xiaomi,uke-ssc-sensor\0").unwrap();
        fs::write(node.join("xiaomi,model-candidates"), b"fitted-a\0fitted-b\0").unwrap();
        symlink("/sys", base.join("outside")).unwrap();
        let input = root.join("sys/class/input/input0/capabilities");
        fs::create_dir_all(&input).unwrap();
        fs::write(input.join("key"), b"1 0 0 0 0 0\n").unwrap();
        fs::write(input.join("abs"), b"5000000\n").unwrap();
        let result = snapshot(&root).unwrap();
        assert_eq!(result["configured_nodes"].as_array().unwrap().len(), 1);
        assert_eq!(result["configured_nodes"][0]["effective_available"], false);
        assert_eq!(result["configured_nodes"][0]["model_candidates"], json!(["fitted-a", "fitted-b"]));
        assert_eq!(result["input"]["devices"][0]["pen_advertised"], true);
        assert_eq!(result["input"]["devices"][0]["pressure_advertised"], true);
        assert_eq!(result["input"]["devices"][0]["tilt_y_advertised"], false);
        assert_eq!(result["device_nodes_opened"], false);
        fs::remove_dir_all(root).unwrap();
    }
}
