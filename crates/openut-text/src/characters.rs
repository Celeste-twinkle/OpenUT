//! The one glyph set used for loading and checking a language's fonts.
use std::collections::BTreeSet;

use crate::catalog::{Catalog, Language, TextFile};

/// Include the effective text, except a missing unpublished translation whose
/// fallback is Japanese. An explicitly excluded file still supplies English.
fn texts<'a>(file: &'a TextFile, language: &'a Language) -> impl Iterator<Item = &'a str> {
    file.items
        .iter()
        .filter(move |item| {
            language.released || !file.has(&language.tag) || item.texts.contains_key(&language.tag)
        })
        .map(move |item| file.text(item, &language.tag))
}

fn add(set: &mut BTreeSet<char>, text: &str) {
    set.extend(text.chars().filter(|letter| !letter.is_control()));
}

pub(crate) fn file(catalog: &Catalog, file: &TextFile, language: &Language) -> String {
    let mut set: BTreeSet<char> = (' '..='~').collect();
    for text in texts(file, language) {
        add(&mut set, text);
    }
    if let Some(common) = catalog.files.iter().find(|file| file.name == "common") {
        for text in texts(common, language) {
            add(&mut set, text);
        }
    }
    set.into_iter().collect()
}

pub(crate) fn all(catalog: &Catalog, language: &Language) -> String {
    let mut set: BTreeSet<char> = (' '..='~').collect();
    for file in &catalog.files {
        for text in texts(file, language) {
            add(&mut set, text);
        }
    }
    set.into_iter().collect()
}

/// Own translations / applicable items; deliberately excluded files do not
/// inflate either side (owner answer #1264).
pub(crate) fn counts(catalog: &Catalog, language: &Language) -> (usize, usize) {
    let mut authored = 0;
    let mut total = 0;
    for file in catalog.files.iter().filter(|file| file.has(&language.tag)) {
        total += file.items.len();
        authored += file
            .items
            .iter()
            .filter(|item| item.texts.contains_key(&language.tag))
            .count();
    }
    (authored, total)
}

pub(crate) fn fallbacks(file: &TextFile, language: &Language) -> usize {
    file.items
        .iter()
        .filter(|item| file.translation(item, &language.tag).is_none())
        .count()
}

#[cfg(test)]
mod tests;
