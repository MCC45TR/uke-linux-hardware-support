// SPDX-License-Identifier: Apache-2.0
// Compatible with the schema-1 GPT and ownership records from the C++ layout engine.

use super::gpt;
use crate::{collection, state, update_status::disk::sha256};
use serde_json::{json, Value};
use std::ffi::{CStr, CString};
use std::fmt::Write as _;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::{ffi::OsStrExt, fs::{FileExt, MetadataExt, OpenOptionsExt}};
use std::path::{Component, Path};

pub(super) const PROFILE: &str = "uke-fedora-userdata-v1";
const LIMIT: u64 = 4 << 20;
const BAD_RECORD: &str = "Malformed or incomplete layout record";
const GPT_REGIONS: [gpt::RegionName; 5] = [gpt::RegionName::PrimaryTable, gpt::RegionName::PrimaryHeader,
    gpt::RegionName::BackupTable, gpt::RegionName::BackupHeader, gpt::RegionName::ProtectiveMbr];

fn need(value: bool, failure: &'static str) -> Result<(), String> {
    if value { Ok(()) } else { Err(failure.into()) }
}

fn hash(value: &Value) -> Option<&str> {
    value.as_str().filter(|text| text.len() == 64
        && text.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)))
}

fn inside(directory: &File, name: &CStr, flags: libc::c_int) -> Result<File, String> {
    let fd = unsafe { libc::openat(directory.as_raw_fd(), name.as_ptr(),
        flags | libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK) };
    need(fd >= 0, "Layout record is missing or cannot be opened safely")?;
    Ok(unsafe { File::from_raw_fd(fd) })
}

fn open_private(path: &Path, trusted_ancestors: bool) -> Result<File, String> {
    need(path.is_absolute() && path.as_os_str().as_bytes().len() <= 4096
        && !path.as_os_str().as_bytes().contains(&b'\n'), "Use an absolute private layout directory")?;
    let mut file = OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY).open("/")
        .map_err(|_| "Cannot open layout directory")?;
    let mut count = 0;
    for component in path.components().skip(1) {
        let Component::Normal(name) = component else { return Err("Invalid layout directory component".into()) };
        count += 1;
        need(count <= 64, "Layout directory has too many components")?;
        let name = CString::new(name.as_bytes()).map_err(|_| "Invalid layout directory component")?;
        file = inside(&file, &name, libc::O_DIRECTORY)?;
        if trusted_ancestors {
            let info = file.metadata().map_err(|_| "Cannot verify layout journal ancestor")?;
            need(info.uid() == 0 && info.mode() & 0o022 == 0, "Journal ancestors must be real root-owned directories without other write access")?;
        }
    }
    let info = file.metadata().map_err(|_| "Cannot verify private layout directory")?;
    need(count > 0 && info.uid() == unsafe { libc::geteuid() } && info.mode() & 0o7777 == 0o700,
        "Layout directory must have the current owner's mode 0700")?;
    Ok(file)
}

fn private(path: &Path) -> Result<File, String> { open_private(path, false) }

pub(super) fn trusted(path: &Path) -> Result<File, String> {
    let normalized = path.components().collect::<std::path::PathBuf>();
    need(path.as_os_str() == normalized.as_os_str(), "Use an absolute normalized layout journal path")?;
    open_private(path, true)
}

fn read(directory: &File, name: &str, limit: u64) -> Result<Vec<u8>, String> {
    let name = CString::new(name).map_err(|_| BAD_RECORD)?;
    let file = inside(directory, &name, 0)?;
    let metadata = file.metadata().map_err(|_| "Cannot verify private layout record")?;
    need(metadata.is_file() && metadata.uid() == unsafe { libc::geteuid() }
        && metadata.nlink() == 1 && metadata.mode() & 0o7777 == 0o600 && metadata.len() <= limit,
        "Layout record must be a private, bounded mode-0600 regular file")?;
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).map_err(|_| "Cannot read private layout record")?;
    need(bytes.len() as u64 == metadata.len(), "Layout record changed while reading")?;
    Ok(bytes)
}

fn sealed(input: &[u8], field: &str) -> Result<Value, String> {
    let value = state::strict_json(input, 32).map_err(|_| BAD_RECORD)?;
    let digest = hash(&value[field]).ok_or(BAD_RECORD)?;
    let text = std::str::from_utf8(input).map_err(|_| BAD_RECORD)?;
    // JsonCpp's two-space pretty printer puts top-level string members on one line.
    // Preserve all other original bytes, including escapes, when verifying the legacy seal.
    let legacy = format!("  \"{field}\" : \"{digest}\"");
    let native = format!("  \"{field}\": \"{digest}\"");
    let mut lines = text.split_inclusive('\n').collect::<Vec<_>>();
    let mut found = lines.iter().enumerate().filter_map(|(index, line)| {
        let plain = line.strip_suffix('\n')?;
        [legacy.as_str(), native.as_str()].into_iter().any(|expected|
            plain == expected || plain.strip_suffix(',') == Some(expected)).then_some((index, plain.ends_with(',')))
    });
    let (index, comma) = found.next().ok_or(BAD_RECORD)?;
    need(found.next().is_none() && index > 0 && lines.last() == Some(&"}\n"), BAD_RECORD)?;
    lines.remove(index);
    let mut unsealed = String::with_capacity(input.len());
    for (offset, line) in lines.into_iter().enumerate() {
        if !comma && offset == index - 1 {
            if offset == 0 { unsealed.push_str(line); }
            else {
                unsealed.push_str(line.strip_suffix(",\n").ok_or(BAD_RECORD)?);
                unsealed.push('\n');
            }
        } else { unsealed.push_str(line); }
    }
    need(sha256(unsealed.as_bytes())? == digest, "Layout record checksum differs")?;
    Ok(value)
}

pub(super) struct Original {
    pub table: Value,
    pub manifest: String,
}

fn record_json(value: &Value) -> Result<String, String> {
    fn quote(output: &mut String, text: &str) {
        for character in serde_json::to_string(text).expect("a JSON string always serializes").chars() {
            if character.is_ascii() { output.push(character); }
            else {
                for unit in character.encode_utf16(&mut [0u16; 2]) { let _ = write!(output, "\\u{unit:04x}"); }
            }
        }
    }

    fn line(output: &mut String, depth: usize) {
        output.push('\n');
        for _ in 0..depth { output.push_str("  "); }
    }

    fn append(output: &mut String, value: &Value, depth: usize, member: bool) -> Result<(), String> {
        need(depth < 32 && output.len() as u64 <= LIMIT, "Layout record exceeds its depth or size limit")?;
        match value {
            Value::Object(object) if !object.is_empty() => {
                if member { line(output, depth); }
                output.push('{');
                let mut fields = object.iter().collect::<Vec<_>>();
                fields.sort_unstable_by(|a, b| a.0.cmp(b.0));
                for (index, (key, child)) in fields.into_iter().enumerate() {
                    if index != 0 { output.push(','); }
                    line(output, depth + 1);
                    quote(output, key);
                    output.push_str(" : ");
                    append(output, child, depth + 1, true)?;
                }
                line(output, depth);
                output.push('}');
            }
            Value::Array(rows) if !rows.is_empty() => {
                if member { line(output, depth); }
                output.push('[');
                for (index, child) in rows.iter().enumerate() {
                    if index != 0 { output.push(','); }
                    line(output, depth + 1);
                    append(output, child, depth + 1, false)?;
                }
                line(output, depth);
                output.push(']');
            }
            Value::String(text) => quote(output, text),
            Value::Number(number) if number.is_f64() => return Err("Layout records require integer measurements".into()),
            _ => write!(output, "{value}").map_err(|_| BAD_RECORD)?,
        }
        Ok(())
    }

    let mut output = String::new();
    append(&mut output, value, 0, false)?;
    output.push('\n');
    need(output.len() as u64 <= LIMIT, "Layout record exceeds its size limit")?;
    Ok(output)
}

pub(super) fn create(path: &Path) -> Result<File, String> {
    let parent = private(path.parent().ok_or("Cannot identify the layout journal parent")?)?;
    let name = path.file_name().ok_or("Cannot identify the layout journal name")?;
    let name = CString::new(name.as_bytes()).map_err(|_| "Invalid layout journal name")?;
    need(unsafe { libc::mkdirat(parent.as_raw_fd(), name.as_ptr(), 0o700) } == 0, "Cannot exclusively create layout journal directory")?;
    parent.sync_all().map_err(|_| "Cannot make layout journal directory durable")?;
    inside(&parent, &name, libc::O_DIRECTORY)
}

fn save(directory: &File, name: &str, bytes: &[u8]) -> Result<(), String> {
    let name = CString::new(name).map_err(|_| BAD_RECORD)?;
    let fd = unsafe { libc::openat(directory.as_raw_fd(), name.as_ptr(),
        libc::O_WRONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_CREAT | libc::O_EXCL, 0o600) };
    need(fd >= 0, "Cannot exclusively create layout record")?;
    let mut file = unsafe { File::from_raw_fd(fd) };
    file.write_all(bytes).and_then(|()| file.sync_all()).map_err(|_| "Cannot make layout record durable")?;
    directory.sync_all().map_err(|_| "Cannot synchronize the layout journal directory".into())
}

fn seal_record(mut record: Value) -> Result<(Value, String), String> {
    need(record.is_object() && record.get("sha256").is_none(), "Cannot seal a malformed or previously sealed layout record")?;
    record["sha256"] = sha256(record_json(&record)?.as_bytes())?.into();
    let text = record_json(&record)?;
    Ok((record, text))
}

pub(super) fn save_sealed(directory: &File, name: &str, record: Value) -> Result<Value, String> {
    let (record, text) = seal_record(record)?;
    save(directory, name, text.as_bytes())?;
    need(read(directory, name, LIMIT)? == text.as_bytes(), "Durable layout record readback differs")?;
    Ok(record)
}

fn replace_record(directory: &File, name: &str, data: &[u8]) -> Result<(), String> {
    read(directory, name, LIMIT)?;
    let sibling = format!("{name}.next");
    save(directory, &sibling, data)?;
    let sibling = CString::new(sibling).map_err(|_| BAD_RECORD)?;
    let name = CString::new(name).map_err(|_| BAD_RECORD)?;
    let fd = directory.as_raw_fd();
    need(unsafe { libc::renameat(fd, sibling.as_ptr(), fd, name.as_ptr()) } == 0, "Cannot publish the durable layout checkpoint")?;
    directory.sync_all().map_err(|_| "Cannot synchronize the layout checkpoint".into())
}

pub(super) fn replace_sealed(directory: &File, name: &str, mut record: Value) -> Result<Value, String> {
    let body = record.as_object_mut().ok_or(BAD_RECORD)?;
    body.shift_remove("sha256");
    let (record, text) = seal_record(record)?;
    replace_record(directory, name, text.as_bytes())?;
    Ok(record)
}

pub(super) fn load_sealed(directory: &File, name: &str) -> Result<Value, String> {
    sealed(&read(directory, name, LIMIT)?, "sha256")
}

pub(super) fn load_state(directory: &File) -> Result<Value, String> {
    state::strict_json(&read(directory, "state.json", LIMIT)?, 32).map_err(|_| BAD_RECORD.into())
}

pub(super) fn present(directory: &File, name: &str) -> Result<bool, String> {
    let name = CString::new(name).map_err(|_| BAD_RECORD)?;
    let mut attributes = std::mem::MaybeUninit::<libc::stat>::uninit();
    if unsafe { libc::fstatat(directory.as_raw_fd(), name.as_ptr(), attributes.as_mut_ptr(), libc::AT_SYMLINK_NOFOLLOW) } == 0 {
        return Ok(true);
    }
    if std::io::Error::last_os_error().kind() == std::io::ErrorKind::NotFound { Ok(false) }
    else { Err("Cannot inspect private layout record".into()) }
}

pub(super) fn save_state(directory: &File, record: &Value, replace: bool) -> Result<(), String> {
    let data = record_json(record)?;
    if !replace { return save(directory, "state.json", data.as_bytes()); }
    // The admitted operation holds the sole journal lock. The previous
    // checkpoint remains durable if preparation of the new one fails.
    replace_record(directory, "state.json", data.as_bytes())
}

pub(super) fn copy_receipt(source: &Path, target: &File) -> Result<(), String> {
    let directory = trusted(source.parent().ok_or("Missing ownership receipt directory")?)?;
    let name = source.file_name().and_then(|name| name.to_str()).ok_or("Invalid ownership receipt name")?;
    let bytes = read(&directory, name, LIMIT)?;
    sealed(&bytes, "sha256")?;
    save(target, "previous-ownership.json", &bytes)
}

pub(super) fn copy_original(source: &Path, target: &Path, live: &Value) -> Result<Original, String> {
    let directory = trusted(source)?;
    let verified = original(source, live)?;
    let destination = create(target)?;
    for file in GPT_REGIONS.iter().map(|name| name.file()).chain(["partition-table.json", "manifest.json", "SHA256SUMS"]) {
        save(&destination, file, &read(&directory, file, LIMIT)?)?;
    }
    let copy = original(target, live)?;
    need(copy.manifest == verified.manifest, "Original GPT archive changed during copy")?;
    Ok(copy)
}

pub(super) fn snapshot(path: &Path, live: &Value, regions: &[gpt::Region]) -> Result<Original, String> {
    let capacity = live["bytes"].as_u64().ok_or(BAD_RECORD)?;
    let sector = live["logical_sector_bytes"].as_u64().ok_or(BAD_RECORD)?;
    need(capacity <= i64::MAX as u64 && sector == 4096, "Uke layout archives require 4 KiB storage geometry")?;
    need(regions.len() == GPT_REGIONS.len(), "A full layout archive requires both GPT copies and the protective MBR")?;
    let fd = unsafe { libc::memfd_create(c"uke-layout-snapshot".as_ptr(), libc::MFD_CLOEXEC) };
    need(fd >= 0, "Cannot create a disposable GPT snapshot verifier")?;
    let image = unsafe { File::from_raw_fd(fd) };
    image.set_len(capacity).map_err(|_| "Cannot bound the disposable GPT snapshot verifier")?;
    for (expected, region) in GPT_REGIONS.iter().zip(regions) {
        need(*expected == region.name && region.offset <= capacity && region.bytes.len() as u64 <= capacity - region.offset,
            "Snapshot range escapes the admitted GPT geometry")?;
        image.write_all_at(&region.bytes, region.offset).map_err(|_| "Cannot populate the disposable GPT snapshot verifier")?;
    }
    let table = gpt::inspect(&image, capacity, sector)?;
    need(table["healthy"] == true && table["disk_guid"] == live["disk_guid"], "Snapshot requires both healthy GPT copies for the same disk")?;
    let expected = gpt::regions(&image, capacity, sector, &table)?;
    need(expected.iter().zip(regions).all(|(a, b)| a.name == b.name && a.offset == b.offset && a.bytes == b.bytes),
        "Snapshot range descriptions differ from the validated GPT")?;

    let directory = create(path)?;
    let mut sums = String::new();
    let mut descriptions = Vec::new();
    for region in regions {
        let file = region.name.file();
        let digest = sha256(&region.bytes)?;
        save(&directory, file, &region.bytes)?;
        let _ = writeln!(sums, "{digest}  {file}");
        descriptions.push(json!({"name": file.strip_suffix(".bin").expect("fixed GPT range name"),
            "offset": region.offset, "bytes": region.bytes.len(), "sha256": digest}));
    }
    let table = record_json(&table)?;
    let table_digest = sha256(table.as_bytes())?;
    save(&directory, "partition-table.json", table.as_bytes())?;
    let _ = writeln!(sums, "{table_digest}  partition-table.json");
    let mut manifest = json!({"schema": 1, "format": "ure-gpt-backup", "target_identity": live, "firmware_profile": PROFILE,
        "created_utc": collection::utc_now()?,
        "tool": "uke-control/layout-rust-v1", "regions": descriptions, "private_record": true,
        "firmware_identity_validated": false, "physical_test_record": false, "partition_table_sha256": table_digest});
    manifest["manifest_sha256"] = sha256(record_json(&manifest)?.as_bytes())?.into();
    let manifest = record_json(&manifest)?;
    save(&directory, "manifest.json", manifest.as_bytes())?;
    let _ = writeln!(sums, "{}  manifest.json", sha256(manifest.as_bytes())?);
    save(&directory, "SHA256SUMS", sums.as_bytes())?;
    original(path, live)
}

pub(super) fn original(path: &Path, live: &Value) -> Result<Original, String> {
    let directory = private(path)?;
    let manifest_bytes = read(&directory, "manifest.json", LIMIT)?;
    let manifest = sealed(&manifest_bytes, "manifest_sha256")?;
    let identity = &manifest["target_identity"];
    const IDENTITY: [&str; 6] = ["unit_identity_sha256", "lun_address", "device_family", "bytes", "logical_sector_bytes", "disk_guid"];
    need(manifest["schema"] == 1 && manifest["format"] == "ure-gpt-backup" && manifest["firmware_profile"] == PROFILE
        && [identity, live].iter().all(|item| item["kind"] == "live-block" && item["partition"] == false
            && item["unit_identity_available"] == true && hash(&item["unit_identity_sha256"]).is_some())
        && IDENTITY.iter().all(|key| !live[*key].is_null() && identity[*key] == live[*key]),
        "Original GPT archive belongs to another firmware profile, disk, unit or LUN")?;
    let capacity = identity["bytes"].as_u64().filter(|value| *value <= i64::MAX as u64).ok_or(BAD_RECORD)?;
    let sector = identity["logical_sector_bytes"].as_u64().filter(|&value| value == 4096).ok_or(BAD_RECORD)?;
    need(capacity % sector == 0 && capacity / sector >= 6, BAD_RECORD)?;
    let regions = manifest["regions"].as_array().filter(|rows| rows.len() == GPT_REGIONS.len()).ok_or(BAD_RECORD)?;
    let mut bounds = Vec::with_capacity(regions.len());
    let mut sums = String::new();
    let fd = unsafe { libc::memfd_create(c"uke-layout-backup".as_ptr(), libc::MFD_CLOEXEC) };
    need(fd >= 0, "Cannot create a disposable GPT archive verifier")?;
    let image = unsafe { File::from_raw_fd(fd) };
    image.set_len(capacity).map_err(|_| "Cannot bound the disposable GPT archive verifier")?;
    for (&kind, row) in GPT_REGIONS.iter().zip(regions) {
        let file = kind.file();
        let name = file.strip_suffix(".bin").expect("fixed GPT range filename");
        let offset = row["offset"].as_u64().ok_or(BAD_RECORD)?;
        let length = row["bytes"].as_u64().ok_or(BAD_RECORD)?;
        let digest = hash(&row["sha256"]).ok_or(BAD_RECORD)?;
        need(row["name"] == name && offset % sector == 0 && length % sector == 0 && (sector..LIMIT).contains(&length)
            && offset <= capacity && length <= capacity - offset, "A GPT archive range is unaligned or outside the recorded disk")?;
        let fixed = match kind {
            gpt::RegionName::PrimaryHeader => Some(sector),
            gpt::RegionName::BackupHeader => Some(capacity - sector),
            gpt::RegionName::ProtectiveMbr => Some(0),
            _ => None,
        };
        need(fixed.map_or(length >= 16_384 && offset > sector, |location| offset == location && length == sector), BAD_RECORD)?;
        let data = read(&directory, file, length)?;
        need(data.len() as u64 == length && sha256(&data)? == digest, "GPT archive range checksum differs")?;
        image.write_all_at(&data, offset).map_err(|_| "Cannot reconstruct GPT archive geometry")?;
        bounds.push((offset, offset + length));
        sums.push_str(&format!("{digest}  {file}\n"));
    }
    bounds.sort_unstable();
    need(bounds.windows(2).all(|pair| pair[0].1 <= pair[1].0), "GPT archive metadata ranges overlap")?;

    let table_bytes = read(&directory, "partition-table.json", LIMIT)?;
    let table_digest = sha256(&table_bytes)?;
    need(manifest["partition_table_sha256"] == table_digest, "GPT archive table checksum differs")?;
    let mut saved = state::strict_json(&table_bytes, 32).map_err(|_| BAD_RECORD)?;
    let table = gpt::inspect(&image, capacity, sector)?;
    if saved.get("reserved_records").is_none() && table["reserved_records"].as_array().is_some_and(Vec::is_empty) {
        saved["reserved_records"] = Value::Array(Vec::new());
    }
    need(saved == table && table["healthy"] == true && table["disk_guid"] == live["disk_guid"],
        "GPT archive bytes do not encode the recorded healthy layout")?;
    for (range, row) in gpt::regions(&image, capacity, sector, &table)?.iter().zip(regions) {
        need(row["offset"] == range.offset && row["bytes"] == range.bytes.len()
            && row["sha256"] == sha256(&range.bytes)?, "GPT archive metadata geometry differs from its table")?;
    }
    sums.push_str(&format!("{table_digest}  partition-table.json\n{}  manifest.json\n", sha256(&manifest_bytes)?));
    need(read(&directory, "SHA256SUMS", 8192)? == sums.as_bytes(), "GPT archive checksum list differs")?;
    Ok(Original { table, manifest: hash(&manifest["manifest_sha256"]).ok_or(BAD_RECORD)?.to_owned() })
}

pub(super) fn ownership(path: &Path, live: &Value, original: &Original, children: &[Value]) -> Result<Value, String> {
    let directory = private(path.parent().ok_or("Cannot identify the ownership receipt directory")?)?;
    let name = path.file_name().and_then(|name| name.to_str()).ok_or("Invalid layout ownership receipt name")?;
    let receipt = sealed(&read(&directory, name, LIMIT)?, "sha256")?;
    need(receipt["schema"] == "org.uke.control.layout.ownership.v1" && receipt["completed"] == true
        && receipt["original_manifest_sha256"] == original.manifest && receipt["disk_guid"] == original.table["disk_guid"]
        && ["disk_guid", "unit_identity_sha256", "lun_address"].iter()
            .all(|key| !live[*key].is_null() && receipt[*key] == live[*key]),
        "Creation receipt belongs to another disk, unit, LUN or original userdata pool")?;
    let rows = receipt["owned_rows"].as_array().filter(|rows| rows.len() <= 7).ok_or(BAD_RECORD)?;
    const FIELDS: [&str; 7] = ["index", "label", "partuuid", "type_guid", "start_lba", "end_lba", "attributes"];
    for child in children {
        need(child["label"] != "userdata" && FIELDS.iter().all(|key| !child[*key].is_null()) && rows.iter()
            .filter(|row| FIELDS.iter().all(|key| row[*key] == child[*key])).count() == 1,
            "An existing partition has no exact project ownership receipt")?;
    }
    Ok(receipt)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, DirBuilder, Permissions};
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    use std::path::PathBuf;
    use std::process::{Command, Stdio};

    struct Directory(PathBuf);
    impl Drop for Directory {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    fn write(path: &Path, name: &str, bytes: &[u8]) {
        OpenOptions::new().write(true).create_new(true).mode(0o600).open(path.join(name))
            .unwrap().write_all(bytes).unwrap();
    }

    fn json_record(value: &Value) -> String {
        if let Some(writer) = std::env::var_os("UKE_LAYOUT_LEGACY_WRITER") {
            let mut writer = Command::new(writer).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
            serde_json::to_writer(writer.stdin.take().unwrap(), value).unwrap();
            let result = writer.wait_with_output().unwrap();
            assert!(result.status.success());
            return String::from_utf8(result.stdout).unwrap();
        }
        format!("{}\n", serde_json::to_string_pretty(value).unwrap())
    }

    fn seal(mut value: Value, field: &str) -> String {
        let body = json_record(&value);
        value[field] = sha256(body.as_bytes()).unwrap().into();
        json_record(&value)
    }

    #[test]
    fn legacy_seal_preserves_escaping_and_rejects_duplicate_members() {
        let bare = "{\n  \"other\" : \"\\u00f6\"\n}\n";
        let digest = sha256(bare.as_bytes()).unwrap();
        let canonical = format!("{{\n  \"other\" : \"\\u00f6\",\n  \"sha256\" : \"{digest}\"\n}}\n");
        assert_eq!(sealed(canonical.as_bytes(), "sha256").unwrap()["other"], "ö");
        let modified = canonical.replace("\\u00f6", "ö");
        assert!(sealed(modified.as_bytes(), "sha256").is_err());
        let duplicate = canonical.replace("  \"other\"", "  \"other\" : false,\n  \"other\"");
        assert!(sealed(duplicate.as_bytes(), "sha256").is_err());
    }

    #[test]
    fn writes_rollback_compatible_json_with_large_integers_and_utf16_escapes() {
        let value = json!({"z": 1u64 << 60, "nested": {"first": [], "second": [true, [1, 2], {"a": "Ç𐐀"}]},
            "escaped": "a\t\nb\u{000b}", "alpha": false});
        let rust = record_json(&value).unwrap();
        assert_eq!(state::strict_json(rust.as_bytes(), 32).unwrap(), value);
        if std::env::var_os("UKE_LAYOUT_LEGACY_WRITER").is_some() { assert_eq!(rust, json_record(&value)); }
    }

    #[test]
    fn binds_all_gpt_ranges_and_each_owned_child_to_the_same_unit() {
        let Some(source) = std::env::var_os("UKE_LAYOUT_ARCHIVE_FIXTURE") else { return };
        let path = std::env::temp_dir().join(format!("uke-layout-records-{}", std::process::id()));
        DirBuilder::new().mode(0o700).create(&path).unwrap();
        let directory = Directory(path);
        let source = File::open(source).unwrap();
        let size = source.metadata().unwrap().len();
        let table = gpt::inspect(&source, size, 4096).unwrap();
        assert_eq!(table["healthy"], true);
        let live = json!({"kind": "live-block", "partition": false, "unit_identity_available": true,
            "disk_guid": table["disk_guid"], "unit_identity_sha256": "a".repeat(64),
            "lun_address": "0:0:0:0", "bytes": size, "logical_sector_bytes": 4096, "device_family": "Uke fixture"});
        let mut sums = String::new();
        let rows = gpt::regions(&source, size, 4096, &table).unwrap().into_iter().map(|range| {
            let file = range.name.file();
            let digest = sha256(&range.bytes).unwrap();
            write(&directory.0, file, &range.bytes);
            sums.push_str(&format!("{digest}  {file}\n"));
            json!({"name": file.strip_suffix(".bin").unwrap(), "bytes": range.bytes.len(), "offset": range.offset, "sha256": digest})
        }).collect::<Vec<_>>();
        let table_text = json_record(&table);
        let table_sha = sha256(table_text.as_bytes()).unwrap();
        write(&directory.0, "partition-table.json", table_text.as_bytes());
        let manifest = seal(json!({"schema": 1, "format": "ure-gpt-backup", "target_identity": live,
            "firmware_profile": PROFILE, "partition_table_sha256": table_sha, "regions": rows}), "manifest_sha256");
        write(&directory.0, "manifest.json", manifest.as_bytes());
        sums.push_str(&format!("{table_sha}  partition-table.json\n{}  manifest.json\n", sha256(manifest.as_bytes()).unwrap()));
        write(&directory.0, "SHA256SUMS", sums.as_bytes());

        let proof = original(&directory.0, &live).unwrap();
        assert_eq!(proof.table, table);
        let copy_path = directory.0.join("native-copy");
        let native = snapshot(&copy_path, &live, &gpt::regions(&source, size, 4096, &table).unwrap()).unwrap();
        assert_eq!(native.table, table);
        assert!(snapshot(&copy_path, &live, &gpt::regions(&source, size, 4096, &table).unwrap()).is_err());
        if std::env::var_os("UKE_LAYOUT_LEGACY_WRITER").is_some() {
            let raw = fs::read_to_string(copy_path.join("manifest.json")).unwrap();
            let parsed = state::strict_json(raw.as_bytes(), 32).unwrap();
            assert_eq!(raw, json_record(&parsed));
        }
        let mut other = live.clone();
        other["lun_address"] = "0:0:0:1".into();
        assert!(original(&directory.0, &other).is_err());
        let child = table["partitions"][0].clone();
        let receipt = seal(json!({"schema": "org.uke.control.layout.ownership.v1", "completed": true,
            "original_manifest_sha256": proof.manifest, "disk_guid": table["disk_guid"],
            "unit_identity_sha256": live["unit_identity_sha256"], "lun_address": live["lun_address"],
            "owned_rows": [child], "plan_sha256": "b".repeat(64)}), "sha256");
        write(&directory.0, "ownership.json", receipt.as_bytes());
        let receipt = directory.0.join("ownership.json");
        assert!(ownership(&receipt, &live, &proof, std::slice::from_ref(&child)).is_ok());
        let mut changed = child;
        changed["attributes"] = 55.into();
        assert!(ownership(&receipt, &live, &proof, &[changed]).is_err());
        assert!(ownership(&receipt, &other, &proof, &[]).is_err());
        fs::set_permissions(&receipt, Permissions::from_mode(0o640)).unwrap();
        assert!(ownership(&receipt, &live, &proof, &[]).is_err());
        OpenOptions::new().write(true).open(directory.0.join("backup_header.bin")).unwrap().write_all_at(b"BAD!", 0).unwrap();
        assert!(original(&directory.0, &live).is_err());
        println!("PASS: Rust verified a disposable 4 KiB GPT archive and rejected foreign, changed and exposed ownership evidence");
    }
}
