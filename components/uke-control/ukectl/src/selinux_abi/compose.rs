// SPDX-License-Identifier: GPL-2.0-or-later

use std::collections::BTreeMap;
use std::io::{self, BufRead, Write};

pub(super) const MARKER: &str = "; uke-control managed kernel ABI compatibility v1";
const SYSTEM: &[&str] = &[
    "firmware_load", "kexec_image_load", "kexec_initramfs_load",
    "policy_load", "x509_certificate_load",
];

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn identifier(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn declaration<'a>(line: &'a str, prefix: &str) -> Option<(&'a str, &'a str)> {
    let (name, permissions) = line.strip_prefix(prefix)?.strip_suffix("))")?.split_once(" (")?;
    (identifier(name) && !permissions.contains(['(', ')'])).then_some((name, permissions))
}

#[derive(Default)]
struct Base {
    classes: BTreeMap<String, String>,
    combinations: BTreeMap<String, String>,
    commons: BTreeMap<String, String>,
}

impl Base {
    fn read(input: impl BufRead) -> io::Result<Self> {
        let mut base = Self::default();
        for line in input.split(b'\n') {
            let raw = line?;
            let text = String::from_utf8_lossy(&raw);
            let line = text.trim_matches([' ', '\t']);
            if let Some((class, permissions)) = declaration(line, "(class ") {
                base.classes.insert(class.into(), permissions.into());
            }
            if let Some((name, permissions)) = declaration(line, "(common ") {
                base.commons.insert(name.into(), permissions.into());
            }
            if let Some((class, common)) = line.strip_prefix("(classcommon ")
                .and_then(|line| line.strip_suffix(')')).and_then(|line| line.split_once(' '))
                .filter(|(class, common)| identifier(class) && identifier(common))
            {
                base.combinations.insert(class.into(), common.into());
            }
        }
        if !["system", "bpf", "io_uring"].iter().all(|class| base.classes.contains_key(*class))
            || base.commons.get("file").is_none_or(|value| value.is_empty())
        {
            return Err(invalid("Required Fedora SELinux class or file common is missing"));
        }
        Ok(base)
    }

    fn extend<'a>(&self, class: &str, names: &'a [&'a str], definitions: &mut Vec<String>) -> io::Result<Vec<&'a str>> {
        let own = self.classes.get(class).map_or("", String::as_str);
        let common = self.combinations.get(class);
        let inherited = common.and_then(|name| self.commons.get(name)).map_or("", String::as_str);
        let missing: Vec<&str> = names.iter().copied().filter(|name| {
            !own.split(' ').chain(inherited.split(' ')).any(|value| value == *name)
        }).collect();
        if !missing.is_empty() {
            if common.is_some() {
                return Err(invalid(format!("Cannot extend a class already associated with a common: {class}")));
            }
            definitions.push(format!(
                "(common uke_{class}_compat ({}))\n(classcommon {class} uke_{class}_compat)",
                missing.join(" "),
            ));
        }
        Ok(missing)
    }
}

struct Rule {
    kind: RuleKind,
    predicate: Option<(String, &'static str)>,
}

enum RuleKind {
    Io(String),
    System(String, String),
}

fn allow(line: &str) -> Option<RuleKind> {
    let (domains, permissions) = line.strip_prefix("(allow ")?.strip_suffix(")))")?.split_once(" (")?;
    let (source, target) = domains.split_once(' ')?;
    let (class, permissions) = permissions.split_once(" (")?;
    if ![source, target, class].into_iter().all(identifier) || permissions.contains(['(', ')']) {
        return None;
    }
    let has = |needed| permissions.split(' ').any(|permission| permission == needed);
    if target == "io_uring_t" && class == "anon_inode" && has("create") {
        return Some(RuleKind::Io(source.into()));
    }
    let original_system_role = match source {
        "init_t" | "staff_t" | "sysadm_t" | "user_t" => target == "self",
        "kern_unconfined" => target == "kernel_t",
        "unconfined_domain_type" => target == "domain",
        _ => false,
    };
    (class == "system" && original_system_role && has("module_load"))
        .then(|| RuleKind::System(source.into(), target.into()))
}

fn nesting(line: &str, depth: &mut i32) -> io::Result<()> {
    let (mut quoted, mut escaped) = (false, false);
    for byte in line.bytes() {
        if escaped {
            escaped = false;
        } else if quoted && byte == b'\\' {
            escaped = true;
        } else if byte == b'"' {
            quoted = !quoted;
        } else if !quoted {
            match byte {
                b'(' => *depth += 1,
                b')' => *depth -= 1,
                _ => (),
            }
        }
    }
    if *depth < 0 {
        return Err(invalid("Unexpected closing SELinux policy expression"));
    }
    Ok(())
}

fn linked_rules(input: impl BufRead) -> io::Result<Vec<Rule>> {
    let mut depth = 0;
    let mut condition = None;
    let mut branch = None;
    let (mut kernel, mut firmware) = (false, false);
    let mut rules = Vec::new();
    for line in input.split(b'\n') {
        let raw = line?;
        let text = String::from_utf8_lossy(&raw);
        let line = text.trim_matches([' ', '\t']);
        kernel |= line == "(type kernel_t)";
        firmware |= line == "(type lib_t)";
        if line.starts_with("(booleanif ") {
            if depth != 0 {
                return Err(invalid("Nested SELinux policy condition"));
            }
            condition = Some(line.to_owned());
        }
        if condition.is_some() {
            match line {
                "(true" => branch = Some("true"),
                "(false" => branch = Some("false"),
                _ => (),
            }
        }
        if let Some(kind) = allow(line) {
            let predicate = if let Some(condition) = condition.as_ref() {
                Some((condition.clone(), branch.ok_or_else(|| invalid("Missing SELinux conditional branch"))?))
            } else {
                None
            };
            rules.push(Rule { kind, predicate });
        }
        nesting(line, &mut depth)?;
        if depth == 0 {
            condition = None;
            branch = None;
        }
    }
    if depth != 0 || !kernel || !firmware {
        return Err(invalid("Incomplete linked Fedora SELinux policy"));
    }
    Ok(rules)
}

pub(super) fn compose(base: impl BufRead, linked: impl BufRead, mut output: impl Write) -> io::Result<()> {
    let base = Base::read(base)?;
    let rules = linked_rules(linked)?;
    let mut definitions = Vec::new();
    let system = base.extend("system", SYSTEM, &mut definitions)?;
    base.extend("bpf", &["map_create_as", "prog_load_as"], &mut definitions)?;
    let io_uring = base.extend("io_uring", &["allowed"], &mut definitions)?;
    if !base.classes.contains_key("memfd_file") {
        definitions.push("(class memfd_file (execute_no_trans entrypoint))\n(classcommon memfd_file file)\n(classorder (unordered memfd_file))".into());
    }

    let system_permissions = system.join(" ");
    writeln!(output, "{MARKER}")?;
    for definition in definitions {
        writeln!(output, "{definition}")?;
    }
    for (index, rule) in rules.into_iter().enumerate() {
        let text = match rule.kind {
            RuleKind::Io(source) if !io_uring.is_empty() => format!("(allow {source} self (io_uring (allowed)))"),
            RuleKind::System(source, target) if !system.is_empty() => format!("(allow {source} {target} (system ({system_permissions})))"),
            _ => continue,
        };
        writeln!(output, "(optional uke_kernel_abi_rule_{}", index + 1)?;
        if let Some((condition, branch)) = rule.predicate {
            writeln!(output, "    {condition}\n    ({branch}\n        {text}\n    )\n)\n)")?;
        } else {
            writeln!(output, "    {text}\n)")?;
        }
    }
    if system.contains(&"firmware_load") {
        writeln!(output, "(optional uke_kernel_abi_firmware (allow kernel_t lib_t (system (firmware_load))))")?;
        writeln!(output, "(optional uke_kernel_abi_module_firmware (booleanif secure_mode_insmod (false (allow can_load_kernmodule lib_t (system (firmware_load))))))")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &[u8] = b"(class system (module_load))\n(class bpf (map_create))\n(class io_uring (sqpoll))\n(common file (read write))\n";

    #[test]
    fn copies_only_admitted_existing_grants_and_preserves_the_boolean_branch() {
        let linked = b"(type kernel_t)\n(type lib_t)\n(allow unrelated self (system (module_load)))\n(booleanif switch\n(false\n(allow init_t self (system (module_load)))\n)\n)\n(allow reader io_uring_t (anon_inode (create)))\n(allow observer io_uring_t (anon_inode (read)))\n";
        let mut output = Vec::new();
        compose(BASE, linked.as_slice(), &mut output).unwrap();
        let output = String::from_utf8(output).unwrap();
        assert!(output.starts_with(MARKER));
        assert!(output.contains("(optional uke_kernel_abi_rule_1\n    (booleanif switch\n    (false\n        (allow init_t self (system (firmware_load"));
        assert!(output.contains("(optional uke_kernel_abi_rule_2\n    (allow reader self (io_uring (allowed)))"));
        assert!(!output.contains("unrelated"));
        assert!(!output.contains("observer"));
    }

    #[test]
    fn refuses_unknown_shapes_before_writing_and_ignores_quoted_parentheses() {
        let mut output = Vec::new();
        let incomplete = b"(type kernel_t)\n(allow init_t self (system (module_load)))\n";
        assert!(compose(BASE, incomplete.as_slice(), &mut output).is_err());
        assert!(output.is_empty());

        let conflict = [BASE, b"(common other (read))\n(classcommon system other)\n"].concat();
        let linked = b"(type kernel_t)\n(type lib_t)\n(typetransition init_t lib_t file \"left(\\\"double\" kernel_t)\n";
        assert!(compose(conflict.as_slice(), linked.as_slice(), &mut output).is_err());
        assert!(output.is_empty());
        assert!(compose(BASE, linked.as_slice(), &mut output).is_ok());
    }
}
