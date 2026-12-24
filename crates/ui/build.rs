//! Turns the texts in `languages` into Rust.

use std::{env, io, path::Path};

fn main() -> io::Result<()> {
    let out = env::var_os("OUT_DIR").expect("Cargo sets it");
    rune_i18n::codegen::generate(Path::new("languages"), Path::new(&out))
}
