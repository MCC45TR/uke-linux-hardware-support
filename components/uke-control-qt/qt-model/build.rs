// SPDX-License-Identifier: MIT

use cxx_qt_build::CxxQtBuilder;

fn main() {
    CxxQtBuilder::new()
        .crate_include_root(Some("include".into()))
        .qt_module("Gui")
        .qt_module("Quick")
        .file("src/theme_icons.rs")
        .file("src/time_plot.rs")
        .build();
}
