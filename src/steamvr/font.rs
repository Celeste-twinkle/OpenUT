//! Font selection shared by SteamVR overlays.

use std::fs;
use std::path::{Path, PathBuf};

use crate::language::Language;

use fontdue::{Font, FontSettings};

pub(crate) fn system_fonts_dir() -> Option<PathBuf> {
    crate::fonts::system_fonts_dir()
}

// Unreleased languages may have an ASCII-only requirement set. Still select
// their own named language face, rather than inferring CJK coverage from ASCII.
#[cfg(windows)]
pub(crate) fn read_font_for(path: &Path, language: Language) -> Option<Font> {
    read_required(path, language, crate::text::font_characters(language))
}

#[cfg(test)]
pub(crate) fn read_font(path: &Path, required: &str) -> Option<Font> {
    read_required(path, Language::Ja, required)
}

fn read_required(path: &Path, language: Language, required: &str) -> Option<Font> {
    crate::fonts::candidates(language)
        .iter()
        .find_map(|candidate| {
            let bytes = fs::read(path.join(candidate.regular)).ok()?;
            if language == Language::Ja {
                // Preserve the old Japanese collection fallback as well as its
                // renderer-specific Meiryo family name.
                load_font(&bytes, candidate.overlay_family, required)
            } else {
                load_named_font(&bytes, candidate.overlay_family, required)
            }
        })
}

pub(crate) fn load_named_font(bytes: &[u8], family: &str, required: &str) -> Option<Font> {
    load_collection(bytes, family, required, false)
}

pub(crate) fn load_font(bytes: &[u8], family: &str, required: &str) -> Option<Font> {
    load_collection(bytes, family, required, true)
}

fn load_collection(
    bytes: &[u8],
    family: &str,
    required: &str,
    allow_fallback: bool,
) -> Option<Font> {
    let count = if let [b't', b't', b'c', b'f', _, _, _, _, a, b, c, d, ..] = bytes {
        u32::from_be_bytes([*a, *b, *c, *d]).min(32)
    } else {
        1
    };
    let mut fallback = None;
    for collection_index in 0..count {
        let settings = FontSettings {
            collection_index,
            load_substitutions: false,
            ..FontSettings::default()
        };
        let Ok(font) = Font::from_bytes(bytes, settings) else {
            continue;
        };
        if !required.chars().all(|character| font.has_glyph(character)) {
            continue;
        }
        if font.name().is_some_and(|name| {
            name.strip_suffix(" Regular")
                .unwrap_or(name)
                .eq_ignore_ascii_case(family)
        }) {
            return Some(font);
        }
        fallback.get_or_insert(font);
    }
    allow_fallback.then_some(fallback).flatten()
}
