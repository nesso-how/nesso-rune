use std::{env, path::Path};

use rune_update::win_install::resources::{Resources, embed};

fn main() -> Result<(), String> {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        // The resource already contains the application manifest.
        println!("cargo:rustc-link-arg=/MANIFEST:NO");
        embed(
            &Resources::new(
                Path::new("icon.ico"),
                Path::new("windows.manifest"),
                "nesso.exe",
                env!("CARGO_PKG_VERSION"),
            )
            .names("Nesso Next (Windows 11 x64 24H2+)", "Nesso Next", "Nesso"),
        )?;
    }
    Ok(())
}
