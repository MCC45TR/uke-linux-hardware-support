// SPDX-License-Identifier: MIT

use std::env;

fn main() {
    if env::var_os("CARGO_FEATURE_POGO_AUTH_RUNTIME").is_some() {
        for variable in ["UKE_POGO_MINK_DIR", "UKE_POGO_QCOMTEE_LIBDIR"] {
            println!("cargo:rerun-if-env-changed={variable}");
            let path = env::var(variable)
                .unwrap_or_else(|_| panic!("{variable} is required for pogo-auth-runtime"));
            println!("cargo:rustc-link-search=native={path}");
        }
    }
}
