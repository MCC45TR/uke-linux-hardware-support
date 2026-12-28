fn main() {
    #[cfg(feature = "qt-panel")]
    qt::build();
}

#[cfg(feature = "qt-panel")]
mod qt {
    use std::path::PathBuf;
    use std::process::Command;

    use cxx_qt_build::{CxxQtBuilder, QmlModule};

    pub fn build() {
        println!("cargo:rustc-link-lib=EGL");
        println!("cargo:rerun-if-env-changed=UKE_QT_PRIVATE_INCLUDE");
        println!("cargo:rerun-if-changed=src/qt_screen.h");
        println!("cargo:rerun-if-changed=src/qt_clipboard.h");
        println!("cargo:rerun-if-changed=src/qt_key_boundary.h");
        println!("cargo:rerun-if-changed=src/qt_grip.h");
        println!("cargo:rerun-if-changed=src/qt_input_scale.h");
        println!("cargo:rerun-if-changed=src/qt_key_contact.h");
        println!("cargo:rerun-if-changed=src/qt_lease.h");
        let include = std::env::var_os("UKE_QT_PRIVATE_INCLUDE")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(qtpaths(&["--query", "QT_INSTALL_HEADERS"]))
                    .join("QtGui")
                    .join(qtpaths(&["--qt-version"]))
                    .join("QtGui")
            });
        assert!(
            include.join("qpa/qplatformnativeinterface.h").is_file(),
            "Qt GUI private headers are required at {}",
            include.display()
        );
        CxxQtBuilder::new_qml_module(QmlModule::new("Uke.Keyboard.Native").depend("QtQuick"))
            .file("src/qt_panel.rs")
            .qt_module("Quick")
            .qt_module("Sql")
            .qt_module("OpenGL")
            .include_dir(include)
            .include_dir("src")
            .build();
    }

    fn qtpaths(args: &[&str]) -> String {
        let result = Command::new("qtpaths6")
            .args(args)
            .output()
            .expect("Cannot execute qtpaths6");
        assert!(result.status.success(), "qtpaths6 query failed");
        String::from_utf8(result.stdout)
            .expect("Invalid Qt SDK location")
            .trim()
            .to_owned()
    }
}
