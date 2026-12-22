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
