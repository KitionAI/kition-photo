//! Compiles in the fonts the headless kit draws Chinese, Japanese and Korean type with: the two
//! files the editor gives its engine for them (`web/src/engine.ts`), from the kition-fonts
//! checkout, so an agent's pictures show such type as the person's editor does. No host gives this
//! process fonts.
//!
//! The checkout is the folder `KITION_FONTS_DIR` names, else `kition-fonts` beside this repository.
//! Without one the kit builds with a warning and draws those characters as missing-glyph boxes;
//! with `KITION_FONTS_REQUIRED` set that is a build error. Nothing is downloaded.
//!
//! Only this executable makes them its Chinese, Japanese and Korean fallback
//! (`kition_photo_kit::add_font`); the engine's crates and their tests keep the fonts they had.

use std::fmt::Write as _;
use std::path::PathBuf;

/// The editor's Chinese and Korean fonts, in its order, so what the Chinese face draws stays in it.
const FONTS: [&str; 2] = ["droid-sans-fallback/DroidSansFallbackFull.ttf", "nanum-gothic/NanumGothic-Regular.ttf"];

fn main() {
    println!("cargo::rerun-if-env-changed=KITION_FONTS_DIR");
    println!("cargo::rerun-if-env-changed=KITION_FONTS_REQUIRED");
    // As for crates/support/text/build.rs, give an absolute path: a relative one is taken from this crate.
    let here = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    let given = std::env::var_os("KITION_FONTS_DIR").filter(|dir| !dir.is_empty()).map(PathBuf::from);
    let checkout = given.unwrap_or_else(|| here.join("../../../kition-fonts"));
    let mut entries = String::new();
    for font in FONTS {
        match checkout.join("fonts").join(font).canonicalize() {
            Ok(path) => {
                // Only a file that is there is watched: cargo rebuilds each time for one that is not.
                println!("cargo::rerun-if-changed={}", path.display());
                let _ = writeln!(entries, "    include_bytes!({:?}),", path.display().to_string());
            }
            Err(error) => {
                let kind = if std::env::var_os("KITION_FONTS_REQUIRED").is_some() { "error" } else { "warning" };
                println!("cargo::{kind}=the headless kit draws the characters of {font} as boxes: {}: {error}", checkout.display());
            }
        }
    }
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap_or_default()).join("fonts.rs");
    if let Err(error) = std::fs::write(&out, format!("static FONTS: &[&[u8]] = &[\n{entries}];\n")) {
        println!("cargo::error=writing {}: {error}", out.display());
    }
}
