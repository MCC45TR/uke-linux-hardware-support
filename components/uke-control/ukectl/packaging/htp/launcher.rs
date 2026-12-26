// SPDX-License-Identifier: MIT
use super::*;
use std::os::unix::fs::symlink;

#[test]
fn require_backend_and_nonempty_model_before_preparing_hardware() {
    let rt = env::temp_dir().join(format!("uke-htp-test-{}", std::process::id()));
    fs::create_dir(&rt).unwrap();
    fs::create_dir(rt.join("bin")).unwrap();
    fs::create_dir(rt.join("lib")).unwrap();
    symlink("/usr/bin/true", rt.join("bin/llama-cli")).unwrap();
    let model = rt.join("a model.gguf");
    fs::write(&model, b"").unwrap();
    let make = || llama("cli", rt.clone(), model.clone());
    assert!(make().is_err());
    fs::write(rt.join("lib/libggml-htp-v73.so"), b"test").unwrap();
    assert!(make().is_err());
    fs::write(&model, b"GGUF").unwrap();
    let cmd = make().unwrap();
    assert_eq!(cmd.get_program(), rt.join("bin/llama-cli"));
    assert_eq!(
        cmd.get_current_dir(),
        Some(std::path::Path::new("/run/uke-htp/cdsp"))
    );
    let args = cmd.get_args().collect::<Vec<_>>();
    assert_eq!(args[1], model);
    assert_eq!(args[3], "HTP0");
    let paths = format!("/run/uke-htp;/run/uke-htp/cdsp;{}/lib", rt.display());
    assert!(cmd
        .get_envs()
        .any(|(k, v)| k == "ADSP_LIBRARY_PATH" && v == Some(paths.as_ref())));
    assert!(llama("server", rt.clone(), model.clone()).is_err());
    fs::remove_dir_all(&rt).unwrap();
}

#[test]
fn device_identity_must_match() {
    let dir = env::temp_dir().join(format!("uke-dev-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("dev");
    let name = path.to_str().unwrap();
    fs::write(&path, "1:3\n").unwrap();
    assert!(endpoint("/dev/null", name));
    assert!(!endpoint("/dev/zero", name));
    fs::remove_dir_all(dir).unwrap();
    assert!(!endpoint("/dev/null", name));
}

#[test]
fn relative_model_is_resolved_before_shell_lookup() {
    let root = env::current_dir().unwrap();
    let rel = PathBuf::from(format!("test htp {}.gguf", std::process::id()));
    let guard = fs::File::create_new(&rel).unwrap();
    let model = absolute_file(&rel);
    drop(guard);
    fs::remove_file(&rel).unwrap();
    assert_eq!(model.unwrap(), root.canonicalize().unwrap().join(rel));
    assert!(absolute_file(&root).is_err());
}

#[test]
fn explicit_math_selection_is_bounded() {
    assert_eq!(matrix(None).unwrap(), "3");
    assert_eq!(matrix(Some("auto")).unwrap(), "3");
    assert_eq!(matrix(Some("hvx")).unwrap(), "1");
    assert!(matrix(Some("2")).is_err());
}

#[test]
fn only_the_first_complete_label_is_returned() {
    let prefix = "<doctag><text><loc_13><loc_7><loc_444><loc_461>";
    let text = format!("{prefix}Kod 42</text>\n{prefix}Kod 42</text>");
    assert_eq!(first_label(&text), Some("Kod 42"));
    assert_eq!(
        first_label(&text.replace("text>", "section_header_level_1>")),
        Some("Kod 42")
    );
    assert!(first_label("<doctag></doctag>").is_none());
    assert!(first_label(&format!("{prefix}partial")).is_none());
    assert!(first_label(&format!("{prefix}abc</section_header_level_1>")).is_none());
    assert!(first_label(&format!("{prefix}\x1b[2J</text>")).is_none());
    assert!(first_label(&text.replace("<loc_7>", "")).is_none());
}

#[test]
fn verify_model_checks_length_and_digest() {
    let path = env::temp_dir().join(format!("uke-ocr-{}", std::process::id()));
    fs::write(&path, b"abc").unwrap();
    let sha = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    assert!(verify_weights(&path, 3, sha).is_ok());
    assert!(verify_weights(&path, 2, sha).is_err());
    fs::write(&path, b"def").unwrap();
    assert!(verify_weights(&path, 3, sha).is_err());
    fs::remove_file(path).unwrap();
}

#[test]
fn reject_wrong_session_partial_layers_and_failed_capabilities() {
    let report = "ggml-hex: HTP0 allocating new session : domain 1000\nggml-hex: HTP0 new session : session-id 0 domain-id 100000 uri file\nload_tensors: offloaded 31/31 layers to GPU\nmtmd_backends: using CPU backend";
    assert!(label_backend(report));
    assert!(label_backend(&report.replace("100000", "3")));
    for (from, to) in [
        ("100000", "1"),
        ("HTP0", "HTP1"),
        ("31/31", "30/31"),
        ("CPU", "HTP0"),
    ] {
        assert!(!label_backend(&report.replace(from, to)));
    }
    assert!(!label_backend(&format!("{report}\n{report}")));
    assert!(!label_backend(&format!(
        "FastRPC capability query failed\n{report}"
    )));
}
