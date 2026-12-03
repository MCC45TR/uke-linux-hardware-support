// SPDX-License-Identifier: MIT

mod entry;
mod fat;
mod idle;
mod images;
pub(crate) mod logical;
mod profiles;
mod publish;
mod storage;
mod stock;
pub(crate) mod video;

pub use entry::run_cli;
pub(crate) use profiles::{source_versioned_normal, unstable_release};
pub(crate) use stock::read_fitted_odm;

#[cfg(feature = "pogo-auth-runtime")]
pub(crate) fn read_pogo_auth_image(release: &str) -> std::io::Result<Vec<u8>> {
    use std::path::Path;

    use images::admitted_auth;
    use storage::{component, read_file, require, MAXIMUM};

    require(component(release), "Invalid kernel release")?;
    let path = Path::new("/usr/lib/firmware").join(release).join("qcom/uke/pogo-auth/devauth.mbn");
    let image = read_file(&path, MAXIMUM)?;
    require(admitted_auth(&image)?, "Authentication image is not the exact reconstructed Uke TA")?;
    Ok(image)
}
