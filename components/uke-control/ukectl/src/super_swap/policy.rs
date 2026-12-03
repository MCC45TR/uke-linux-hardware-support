// SPDX-License-Identifier: MIT
// Pure role and legacy singleboot artifact-name contracts.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BootRole {
    Ordinary,
    Userdata,
    Rescue,
}

impl BootRole {
    pub fn name(self) -> &'static str {
        match self {
            Self::Ordinary => "none",
            Self::Userdata => "userdata",
            Self::Rescue => "rescue",
        }
    }
}

pub fn early_role(line: &str) -> Result<BootRole, &'static str> {
    if line.len() > 8192 {
        return Err("command line exceeds bounds");
    }
    if line.contains(['\n', '\r', '\0']) {
        return Err("multiline command line");
    }
    let mut seed = 0;
    let mut rescue = 0;
    let mut root = "";
    let mut roots = 0;
    let mut filesystem = "";
    let mut filesystems = 0;
    let mut readonly = 0;
    let mut writable = 0;
    let mut no_resume = 0;
    let mut resume = false;
    for token in line.split([' ', '\t']) {
        match token {
            "senemos.super=seed4-v1" => seed += 1,
            "senemos.role=rescue" => rescue += 1,
            "ro" => readonly += 1,
            "rw" => writable += 1,
            "noresume" => no_resume += 1,
            _ if token.starts_with("senemos.super=") || token.starts_with("senemos.role=") => {
                return Err("unknown role or seed contract");
            }
            _ if token.starts_with("root=") => {
                roots += 1;
                root = token;
            }
            _ if token.starts_with("rootfstype=") => {
                filesystems += 1;
                filesystem = token;
            }
            _ if token.starts_with("resume=") || token.starts_with("resume_offset=") => resume = true,
            _ => {}
        }
    }
    if seed == 0 && rescue == 0 {
        return Ok(BootRole::Ordinary);
    }
    if seed != 1 || rescue > 1 || roots != 1 || filesystems != 1 {
        return Err("duplicate or incomplete role selectors");
    }
    if rescue == 1 {
        if root == "root=/dev/mapper/uke-rescue" && filesystem == "rootfstype=ext4"
            && readonly == 1 && writable == 0 && no_resume == 1 && !resume
        {
            Ok(BootRole::Rescue)
        } else {
            Err("rescue requires the exact read-only EXT4 root and no resume")
        }
    } else if root == "root=PARTLABEL=userdata" && filesystem == "rootfstype=ext4,f2fs,xfs,btrfs"
        && writable == 1 && readonly == 0
    {
        Ok(BootRole::Userdata)
    } else {
        Err("super provisioning requires the selected userdata root")
    }
}

pub fn install_name(date: &str) -> Option<String> {
    if date.len() != 6 || !date.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let day: u32 = date[..2].parse().ok()?;
    let month: u32 = date[2..4].parse().ok()?;
    let year: u32 = date[4..].parse().ok()?;
    let maximum = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 => 29,
        2 => 28,
        _ => return None,
    };
    (1..=maximum).contains(&day).then(|| format!("fedora-rawhide-linux-kde-plasma-uke-senemos-sbfb-{date}.zip"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_flags_preserve_rescue_and_userdata_gates() {
        let rescue = "senemos.super=seed4-v1 senemos.role=rescue root=/dev/mapper/uke-rescue rootfstype=ext4 ro noresume";
        let userdata = "senemos.super=seed4-v1 root=PARTLABEL=userdata rootfstype=ext4,f2fs,xfs,btrfs rw";
        assert_eq!(early_role(rescue), Ok(BootRole::Rescue));
        assert_eq!(early_role(userdata), Ok(BootRole::Userdata));
        assert_eq!(early_role("root=PARTLABEL=linux quiet"), Ok(BootRole::Ordinary));
        for token in ["resume=/dev/missing", "resume_offset=8", "rw", "noresume", "senemos.role=unknown"] {
            assert!(early_role(&format!("{rescue} {token}")).is_err());
        }
        for token in ["root=PARTLABEL=userdata", "rootfstype=ext4", "senemos.super=seed4-v1", "ro"] {
            assert!(early_role(&format!("{userdata} {token}")).is_err());
        }
        assert!(early_role(&format!("{userdata}\nquiet")).is_err());
    }

    #[test]
    fn legacy_artifact_dates_keep_the_exact_existing_century() {
        assert!(install_name("290200").unwrap().ends_with("290200.zip"));
        assert!(install_name("290224").is_some());
        assert!(install_name("290223").is_none());
        assert!(install_name("310426").is_none());
        assert!(install_name("001226").is_none());
    }
}
