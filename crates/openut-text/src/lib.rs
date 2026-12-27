//! Reads the wording of the screens and notices from `docs/design/ui/text/`
//! (docs/design/localization.md, chapter 3).
//!
//! `build.rs` of the application turns the files into one Rust function per
//! text. The command of this crate checks the files, lists translations for a
//! review and records which Japanese text a translation is based on.
//! Only the generated functions go into the distributed executable.

mod catalog;
mod characters;
pub mod cli;
mod generate;
mod glossary;
mod guide;
mod lock;
mod problem;
mod table;
mod usage;
pub mod voice;
mod voice_codegen;

pub use catalog::{Catalog, Item, Language, TextFile};
pub use generate::{Generated, generate};
pub use problem::{Problem, Problems};
pub use voice_codegen::write_voice;

/// Where the wording files are, from the root of the repository.
pub const TEXT_DIR: &str = "docs/design/ui/text";
