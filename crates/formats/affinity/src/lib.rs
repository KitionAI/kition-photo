//! Maps native Affinity documents (`.af`, and `.afdesign`/`.afphoto`/`.afpub` from Affinity 1 and 2)
//! to the subset of the document model Kition Photo imports. The archive, the tagged object stream in
//! `doc.dat` and the embedded preview are read by kition-sdk's `kition-affinity`.
//!
//! What the objects mean was checked against public documents saved by Affinity 1.x to 3.x
//! (container versions 8 to 12); see the crate README for provenance and the exact supported subset.
//! Nothing here writes Affinity files.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

mod geometry;
pub mod model;
pub mod paint;
mod raster;
mod shapes;
mod text;

pub use model::{Document, read};
