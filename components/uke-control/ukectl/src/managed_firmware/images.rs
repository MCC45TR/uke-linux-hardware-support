// SPDX-License-Identifier: MIT
// Stock source format and identities retained from Uke's firmware importer.

use std::ffi::CString;
use std::io;
use std::path::Path;

use crate::sha256::sha256;

use super::fat::Fat;
use super::publish::Family;
use super::storage::{present, read_file, require, Directory, MAXIMUM};

const MAXIMUM_MDT: usize = 1024 * 1024;
const AUTH_SIZE: usize = 147_544;
const AUTH_SHA: &str = "00ac86c1fab57ef36de58816d303d13eb576f2f0a466309cdd73e149ff3d9ef6";
const AUTH_OS4_SHA: &str = "4c643233c403ddee56eb18621f5b1cfadab97715cab6f65afac02e0e0ad8c003";
const MCU_SIZE: usize = 82_740;
const MCU_SHA: &str = "b17fa938cf5613dfa550179d6fc40cfbaa831d534a16a22282e2904e845fa7c4";

fn digest(bytes: &[u8]) -> io::Result<String> {
    sha256(bytes).map_err(|_| io::Error::other("SHA-256 failed"))
}

fn field(bytes: &[u8], position: usize, width: usize, reason: &'static str) -> io::Result<u64> {
    let input = bytes.get(position..).and_then(|input| input.get(..width)).ok_or_else(|| io::Error::other(reason))?;
    let mut word = [0; 8];
    word[..width].copy_from_slice(input);
    Ok(u64::from_le_bytes(word))
}

fn mdt_table(mdt: &[u8]) -> io::Result<(usize, usize)> {
    let word = |position, width| field(mdt, position, width, "Truncated firmware field");
    require((52..=MAXIMUM_MDT).contains(&mdt.len()), "Stock CDSP MDT size is outside bounds")?;
    let count = word(44, 2)? as usize;
    require(mdt[..7] == [0x7f, b'E', b'L', b'F', 1, 1, 1] && word(40, 2)? == 52 && word(42, 2)? == 32
        && (1..=64).contains(&count), "Stock CDSP ELF32 layout differs")?;
    let offset = word(28, 4)? as usize;
    require(offset >= 52 && offset <= mdt.len() && count * 32 <= mdt.len() - offset, "CDSP program table exceeds MDT bounds")?;
    Ok((offset, count))
}

pub(super) fn mdt_summary(mdt: &[u8]) -> io::Result<String> {
    let (offset, count) = mdt_table(mdt)?;
    let end = offset + count * 32;
    Ok(format!("bytes={} sha256={} elf_table_bytes={end} elf_table_sha256={}", mdt.len(), digest(mdt)?, digest(&mdt[..end])?))
}

pub(super) fn admitted_mcu(bytes: &[u8]) -> io::Result<bool> {
    Ok(bytes.len() == MCU_SIZE && digest(bytes)? == MCU_SHA)
}

pub(super) fn factory_mcu(path: &Path) -> io::Result<Option<Vec<u8>>> {
    if !present(path)? { return Ok(None); }
    let bytes = read_file(path, MCU_SIZE)?;
    require(admitted_mcu(&bytes)?, "Packaged MCU identity differs from the exact admitted Uke image")?;
    Ok(Some(bytes))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StockCohort { Retained, Os4 }

impl StockCohort {
    fn from_mdt(main: &str, dtb: &str) -> io::Result<Self> {
        match (main, dtb) {
            ("a09aef39a76724011483fc2450c2cdbf00b7bead7d35aedaa0ff0e91956d27e2", "e2d7230f7850c42e66a04087dd4b94256bc505943e12e86085620c734c177110") => Ok(Self::Retained),
            ("198377bbd28efee934cd162ec4e60a0d31b7a317650acfe017282f5c8d94df55", "5d73051cbd290ad60626dbc59eb2b7630d9c27d2c9360ba768178cdd4d522907") => Ok(Self::Os4),
            _ => Err(io::Error::other("Stock CDSP MDT pair is not admitted")),
        }
    }

    fn auth_sha(self) -> &'static str {
        match self {
            Self::Retained => AUTH_SHA,
            Self::Os4 => AUTH_OS4_SHA,
        }
    }
}

const RETAINED_CDSP: &[(&str, &str)] = &[
    ("cdsp.b01", "9be17ec22ee562eee6ab2890494ec2cbabcb900db05e119a557de99b4d17eece"),
    ("cdsp.b02", "0f56a959e1e797abbbe8ca1bdd30530cb70a1e9f24c9f57de549813293d6a7ae"),
    ("cdsp.b03", "2a0c13bb67d25778ca6b59352fbc331c08f83e103abd7fe65cc7026e20b9029d"),
    ("cdsp.b04", "55f3080eb303a674a34023ab892635eff2e99724aea8c9429291385e9481dc40"),
    ("cdsp.b05", "2a57ac0bc1432292218e3dcd793ba5fb547dd64a3befe1c7ca698247943b2266"),
    ("cdsp.b06", "a92827ed7b6bf106ed88944ced55fbdf4a6a53ac425614b32c9d87ce9e8bbbd3"),
    ("cdsp.b07", "07a4a213fad5600da2886ec82510b36eabd9f086e23092d77a48bf696d01d48f"),
    ("cdsp.b08", "6d9aa426510b3dbae5668a21d45b0830a24da2d408c91221448affdb4fed5fcf"),
    ("cdsp.b09", "1f8784c2c72df9a77f6a06737772edf7c854f2252a4ddd76858655ee460143eb"),
    ("cdsp.b10", "66c65f5ab68cc5ae995571eb68ca1bf02ff0ff15f5e8a4d67e062f6b8205f2e9"),
    ("cdsp.b11", "a95928282829aad98cc1177afb6cca55e590c977f3f5ef4ae1fb7b6c9b85c534"),
    ("cdsp.b12", "f387b986031de07fe34594f370edf72352f435899ab820a99f6df61fac800960"),
    ("cdsp.b13", "62af5c1ecf24e5c4f9ea123f5bceb29e36d12dff99776f9ea4f11bb452eeb2a3"),
    ("cdsp.b15", "b0172e5919e976822b7ee7749373e3953ddfb997263cbbad892d7a860c851238"),
    ("cdsp.mdt", "a09aef39a76724011483fc2450c2cdbf00b7bead7d35aedaa0ff0e91956d27e2"),
    ("cdsp_dtb.b01", "33e44907f85205cf77d9e445394feb00c65f4d446cbd90a8f4991e56c608e629"),
    ("cdsp_dtb.b02", "120050b820d637a0046f12ee7901d36d18455a6eb9e0d6f0efde6f8df948c075"),
    ("cdsp_dtb.mdt", "e2d7230f7850c42e66a04087dd4b94256bc505943e12e86085620c734c177110"),
];

const OS4_CDSP: &[(&str, &str)] = &[
    ("cdsp.b00", "ca7d42461530d1bfcbfa5994d6f701498ee421b81c29a2de305007738baef41f"),
    ("cdsp.b01", "9be17ec22ee562eee6ab2890494ec2cbabcb900db05e119a557de99b4d17eece"),
    ("cdsp.b02", "0f56a959e1e797abbbe8ca1bdd30530cb70a1e9f24c9f57de549813293d6a7ae"),
    ("cdsp.b03", "2a0c13bb67d25778ca6b59352fbc331c08f83e103abd7fe65cc7026e20b9029d"),
    ("cdsp.b04", "55f3080eb303a674a34023ab892635eff2e99724aea8c9429291385e9481dc40"),
    ("cdsp.b05", "d16c3feac057e65b4728e6cb9646634729360225c4711b11433dede6edb285fb"),
    ("cdsp.b06", "2261ba6cdc9abfccae1f1c91f03b544ef48b0df98434e29b6c0e9ef30725401b"),
    ("cdsp.b07", "1789f0d847dc095d7fc77b938e9a518e17ee9e732493905fe465e937b4ceae26"),
    ("cdsp.b08", "6d9aa426510b3dbae5668a21d45b0830a24da2d408c91221448affdb4fed5fcf"),
    ("cdsp.b09", "1f8784c2c72df9a77f6a06737772edf7c854f2252a4ddd76858655ee460143eb"),
    ("cdsp.b10", "7eea08a07d7bbcd911ff897027da3907f19a0ac2992157acfcb90153d36e3d24"),
    ("cdsp.b11", "a95928282829aad98cc1177afb6cca55e590c977f3f5ef4ae1fb7b6c9b85c534"),
    ("cdsp.b12", "f387b986031de07fe34594f370edf72352f435899ab820a99f6df61fac800960"),
    ("cdsp.b13", "62af5c1ecf24e5c4f9ea123f5bceb29e36d12dff99776f9ea4f11bb452eeb2a3"),
    ("cdsp.b15", "10e4c7cc0de8c4f9c5beb94d46f2eb8f89ee83d1688f724fb108fcafd6bb3bb9"),
    ("cdsp.mdt", "198377bbd28efee934cd162ec4e60a0d31b7a317650acfe017282f5c8d94df55"),
    ("cdsp_dtb.b00", "e4396dcd9bb9bc847f8429f8c1be9dfc706bead48262400cc35b8ab89a452288"),
    ("cdsp_dtb.b01", "33e44907f85205cf77d9e445394feb00c65f4d446cbd90a8f4991e56c608e629"),
    ("cdsp_dtb.b02", "16e45a00d9316e89813545369eb0143fba75ee6806fbe6c060783f7a70ff4fba"),
    ("cdsp_dtb.mdt", "5d73051cbd290ad60626dbc59eb2b7630d9c27d2c9360ba768178cdd4d522907"),
];

fn stock_mdts(fat: &Fat<'_>) -> io::Result<(StockCohort, [Vec<u8>; 2])> {
    let main = fat.image_file("CDSP.MDT", MAXIMUM_MDT)?;
    let dtb = fat.image_file("CDSP_DTB.MDT", MAXIMUM_MDT)?;
    let cohort = StockCohort::from_mdt(&digest(&main)?, &digest(&dtb)?)?;
    Ok((cohort, [main, dtb]))
}

/// Reports whether the stock CDSP metadata pair belongs to an admitted cohort.
/// Other stock builds are left unprovisioned rather than refused.
pub(super) fn stock_cohort_admitted(fat: &Fat<'_>) -> io::Result<bool> {
    let main = fat.image_file("CDSP.MDT", MAXIMUM_MDT)?;
    let dtb = fat.image_file("CDSP_DTB.MDT", MAXIMUM_MDT)?;
    Ok(StockCohort::from_mdt(&digest(&main)?, &digest(&dtb)?).is_ok())
}

pub(super) fn cdsp_family(fat: &Fat<'_>) -> io::Result<Family> {
    let (cohort, mdts) = stock_mdts(fat)?;
    let mut out = Family::new();
    let descriptors = [("cdsp", "CDSP", 0x1400000usize), ("cdsp_dtb", "CDSP_DTB", 0x80000usize)];
    for ((name, upper, maximum), mdt) in descriptors.into_iter().zip(mdts) {
        let (offset, count) = mdt_table(&mdt)?;
        let mut total = 0;
        for (index, header) in mdt[offset..offset + 32 * count].chunks_exact(32).enumerate() {
            let word = |position| u32::from_le_bytes(header[position..position + 4].try_into().unwrap());
            let start = word(4) as usize;
            let length = word(16) as usize;
            let flags = word(24);
            if length == 0 || (word(0) != 1 && flags & 0x0700_0000 != 0x0200_0000) { continue; }
            require(length <= maximum, "CDSP split image exceeds its reserved region")?;
            if start <= mdt.len() && length <= mdt.len() - start { continue; }
            total += length;
            require(total <= maximum + MAXIMUM_MDT, "CDSP split family is oversized")?;
            let data = fat.image_file(&format!("{upper}.B{index:02}"), maximum)?;
            require(data.len() == length, "CDSP split image size differs from its authenticated metadata")?;
            out.insert(format!("{name}.b{index:02}"), data);
        }
        out.insert(format!("{name}.mdt"), mdt);
    }
    if cohort == StockCohort::Os4 {
        for (name, bytes) in &out {
            let expected = OS4_CDSP.iter().find(|row| row.0 == name.as_str()).map(|row| row.1);
            require(expected == Some(digest(bytes)?.as_str()), "OS4 stock CDSP split digest differs")?;
        }
    }
    Ok(out)
}

fn check_cdsp(read: impl Fn(&str) -> io::Result<Vec<u8>>, cohort: StockCohort, full_archive: bool) -> io::Result<()> {
    let pins = match cohort {
        StockCohort::Retained => RETAINED_CDSP,
        StockCohort::Os4 => OS4_CDSP,
    };
    for &(name, expected) in pins {
        // Devices retain only the native loader's referenced pieces; a
        // staged OTA override contains the complete split files.
        if cohort == StockCohort::Os4 && !full_archive && name.ends_with(".b00") { continue; }
        require(digest(&read(name)?)? == expected, "Managed CDSP split digest differs")?;
    }
    Ok(())
}

pub(super) fn validate_cdsp_override(directory: &Directory) -> io::Result<()> {
    check_cdsp(|name| directory.read(&CString::new(name).unwrap(), MAXIMUM), StockCohort::Os4, true)
}

pub(super) fn verify_retained_family(directory: &Directory, kind: &std::ffi::CStr) -> io::Result<()> {
    match kind.to_bytes() {
        b"cdsp" => {
            let identity = digest(&directory.read(c"cdsp.mdt", MAXIMUM_MDT)?)?;
            let dtb = digest(&directory.read(c"cdsp_dtb.mdt", MAXIMUM_MDT)?)?;
            let cohort = StockCohort::from_mdt(&identity, &dtb)?;
            check_cdsp(|name| directory.read(&CString::new(name).unwrap(), MAXIMUM), cohort, false)
        }
        b"pogo-auth" => require(admitted_auth(&directory.read(c"devauth.mbn", AUTH_SIZE)?)?,
                                "Retained Uke authentication image is unknown"),
        _ => Err(io::Error::other("Managed firmware cannot be retained across stock cohorts")),
    }
}

fn join(mdt: &[u8], mut read: impl FnMut(&str, usize) -> io::Result<Vec<u8>>) -> io::Result<Vec<u8>> {
    let word = |position, width| field(mdt, position, width, "Truncated authentication ELF field");
    require((64..=MAXIMUM_MDT).contains(&mdt.len()) && mdt.starts_with(b"\x7fELF")
        && matches!(mdt[4], 1 | 2) && mdt[5..7] == [1, 1] && word(18, 2)? == 183,
        "Authentication metadata is not the retained little-endian AArch64 ELF")?;
    let elf64 = mdt[4] == 2;
    let (header, length, field_width) = if elf64 { (64, 56, 8) } else { (52, 32, 4) };
    let offset = word(if elf64 { 32 } else { 28 }, field_width)?;
    let count = word(if elf64 { 56 } else { 44 }, 2)? as usize;
    require(word(if elf64 { 52 } else { 40 }, 2)? == header && word(if elf64 { 54 } else { 42 }, 2)? == length as u64
        && count == 9 && (header..=mdt.len() as u64).contains(&offset)
        && count * length <= mdt.len() - offset as usize, "Authentication program table differs from the retained nine-part image")?;
    let mut bytes = vec![0; AUTH_SIZE];
    let mut written = vec![false; AUTH_SIZE];
    for index in 0..count {
        let cursor = offset as usize + index * length;
        let start = word(cursor + if elf64 { 8 } else { 4 }, field_width)?;
        let size = word(cursor + if elf64 { 32 } else { 16 }, field_width)?;
        require(start <= AUTH_SIZE as u64 && size <= AUTH_SIZE as u64 - start, "Authentication segment exceeds the fixed image")?;
        if size == 0 { continue; }
        let part = read(&format!("DEVAUTH.B{index:02}"), AUTH_SIZE)?;
        require(part.len() as u64 == size, "Authentication split size differs from its metadata")?;
        for (index, value) in (start as usize..).zip(part) {
            require(!written[index] || bytes[index] == value, "Authentication split overlaps disagree")?;
            written[index] = true;
            bytes[index] = value;
        }
    }
    Ok(bytes)
}

pub(super) fn admitted_auth(bytes: &[u8]) -> io::Result<bool> {
    Ok(bytes.len() == AUTH_SIZE && matches!(digest(bytes)?.as_str(), AUTH_SHA | AUTH_OS4_SHA))
}

pub(super) fn inspect_auth(fat: &Fat<'_>) -> io::Result<Vec<u8>> {
    let mdt = fat.image_file("DEVAUTH.MDT", MAXIMUM_MDT)?;
    join(&mdt, |name, maximum| fat.image_file(name, maximum))
}

pub(super) fn auth_image(fat: &Fat<'_>) -> io::Result<Vec<u8>> {
    let (cohort, _) = stock_mdts(fat)?;
    let bytes = inspect_auth(fat)?;
    require(digest(&bytes)? == cohort.auth_sha(), "Uke authentication image does not match the stock CDSP cohort")?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stock_cdsp_admission_requires_a_complete_matched_pair() {
        let mdt = |pins: &[(&str, &'static str)], name| {
            pins.iter().find(|entry| entry.0 == name).unwrap().1
        };
        let old = (mdt(RETAINED_CDSP, "cdsp.mdt"), mdt(RETAINED_CDSP, "cdsp_dtb.mdt"));
        let new = (mdt(OS4_CDSP, "cdsp.mdt"), mdt(OS4_CDSP, "cdsp_dtb.mdt"));
        assert_eq!(StockCohort::from_mdt(old.0, old.1).unwrap(), StockCohort::Retained);
        assert_eq!(StockCohort::from_mdt(new.0, new.1).unwrap(), StockCohort::Os4);
        assert!(StockCohort::from_mdt(old.0, new.1).is_err());
        assert!(StockCohort::from_mdt(new.0, old.1).is_err());
        assert_ne!(StockCohort::Retained.auth_sha(), StockCohort::Os4.auth_sha());
        assert!(check_cdsp(|_| Ok(vec![1, 2, 3]), StockCohort::Os4, true).is_err());
    }

    #[test]
    fn assembles_only_checked_elf_class_and_consistent_synthetic_parts() {
        let mut mdt = vec![0; 52 + 9 * 32];
        mdt[..7].copy_from_slice(b"\x7fELF\x01\x01\x01");
        mdt[18..20].copy_from_slice(&183u16.to_le_bytes());
        mdt[28..32].copy_from_slice(&52u32.to_le_bytes());
        for (position, value) in [(40, 52u16), (42, 32), (44, 9)] {
            mdt[position..position + 2].copy_from_slice(&value.to_le_bytes());
        }
        for index in 0..9 {
            let offset = 52 + index * 32;
            mdt[offset + 4..offset + 8].copy_from_slice(&(index as u32 * 32).to_le_bytes());
            mdt[offset + 16..offset + 20].copy_from_slice(&8u32.to_le_bytes());
        }
        let payload = |name: &str, maximum| {
            assert_eq!(maximum, AUTH_SIZE);
            Ok(vec![name.as_bytes()[10]; 8])
        };
        let bytes = join(&mdt, payload).unwrap();
        assert_eq!(&bytes[32..40], b"11111111");
        assert!(!admitted_auth(&bytes).unwrap());
        mdt[88..92].fill(0);
        assert!(join(&mdt, payload).unwrap_err().to_string().contains("overlaps"));
        mdt[44] = 8;
        assert!(join(&mdt, payload).unwrap_err().to_string().contains("nine-part"));
    }
}
