use openut::failure::Failure as AppFailure;
use openut::language::Language;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use eframe::egui::{FontData, FontDefinitions, FontFamily};
use ttf_parser::{Face, fonts_in_collection, name_id};

const REGULAR: &str = "OpenUT Regular";
const BOLD: &str = "OpenUT Bold";

pub(in crate::ui) fn bold_family() -> FontFamily {
    FontFamily::Name(BOLD.into())
}

#[cfg(test)]
pub(super) fn load() -> Result<FontDefinitions, AppFailure> {
    load_for(Language::Ja)
}

pub(super) fn load_for(language: Language) -> Result<FontDefinitions, AppFailure> {
    let folder = openut::fonts::system_fonts_dir().ok_or(AppFailure::WindowsFontFolder)?;
    load_in(language, &folder).map(|(fonts, _)| fonts)
}

#[derive(Debug, serde::Serialize)]
pub(super) struct SelectedFace {
    pub file: &'static str,
    pub family: &'static str,
    pub index: u32,
    pub bytes: usize,
}

#[derive(Debug, serde::Serialize)]
pub(super) struct Selection {
    pub regular: SelectedFace,
    pub bold: SelectedFace,
}

#[cfg(test)]
pub(super) fn load_with_selection(
    language: Language,
) -> Result<(FontDefinitions, Selection), AppFailure> {
    let folder = openut::fonts::system_fonts_dir().ok_or(AppFailure::WindowsFontFolder)?;
    load_in(language, &folder)
}

fn load_in(language: Language, folder: &Path) -> Result<(FontDefinitions, Selection), AppFailure> {
    let required = openut::text::font_characters(language);
    let (regular, bold, selection) = openut::fonts::candidates(language)
        .iter()
        .find_map(|candidate| {
            let regular = load_face(
                folder,
                candidate.regular,
                candidate.desktop_family,
                400,
                required,
            )?;
            let bold = match candidate.bold {
                Some(file) => load_face(folder, file, candidate.desktop_family, 700, required)?,
                None => regular.clone(),
            };
            let selected = |file, font: &FontData| SelectedFace {
                file,
                family: candidate.desktop_family,
                index: font.index,
                bytes: font.bytes().len(),
            };
            let selection = Selection {
                regular: selected(candidate.regular, &regular),
                bold: selected(candidate.bold.unwrap_or(candidate.regular), &bold),
            };
            Some((regular, bold, selection))
        })
        .ok_or(AppFailure::WindowsFontMissing)?;

    let mut fonts = FontDefinitions::empty();
    fonts.font_data.insert(REGULAR.into(), Arc::new(regular));
    fonts.font_data.insert(BOLD.into(), Arc::new(bold));
    fonts
        .families
        .insert(FontFamily::Proportional, vec![REGULAR.into()]);
    fonts
        .families
        .insert(FontFamily::Monospace, vec![REGULAR.into()]);
    fonts.families.insert(bold_family(), vec![BOLD.into()]);
    Ok((fonts, selection))
}

fn load_face(
    folder: &Path,
    file: &str,
    family: &str,
    weight: u16,
    required: &str,
) -> Option<FontData> {
    let bytes = fs::read(folder.join(file)).ok()?;
    let index = find_face_for(&bytes, family, weight, required)?;
    let mut font = FontData::from_owned(bytes);
    font.index = index;
    Some(font)
}

#[cfg(test)]
fn find_face(bytes: &[u8], family: &str, weight: u16) -> Option<u32> {
    find_face_for(
        bytes,
        family,
        weight,
        openut::text::font_characters(Language::Ja),
    )
}

fn find_face_for(bytes: &[u8], family: &str, weight: u16, required: &str) -> Option<u32> {
    (0..fonts_in_collection(bytes).unwrap_or(1)).find(|&index| {
        let Ok(face) = Face::parse(bytes, index) else {
            return false;
        };
        face.weight().to_number() == weight
            && face.names().into_iter().any(|name| {
                matches!(
                    name.name_id,
                    name_id::FULL_NAME | name_id::FAMILY | name_id::TYPOGRAPHIC_FAMILY
                ) && name.to_string().is_some_and(|name| {
                    let base = name
                        .strip_suffix(" Regular")
                        .or_else(|| name.strip_suffix(" Bold"))
                        .unwrap_or(&name);
                    base.eq_ignore_ascii_case(family)
                })
            })
            && required.chars().all(|c| face.glyph_index(c).is_some())
    })
}

#[cfg(test)]
mod tests {
    use super::{BOLD, REGULAR, find_face, load};

    #[test]
    fn malformed_font_data_is_rejected() {
        assert_eq!(find_face(b"not a font", "Yu Gothic UI", 400), None);
    }

    #[test]
    #[ignore = "requires local Windows Japanese font collections"]
    fn system_font_collections_include_japanese_faces() {
        let fonts = load().expect("Windows Japanese UI fonts");
        assert!(fonts.font_data.contains_key(REGULAR));
        assert!(fonts.font_data.contains_key(BOLD));
    }
}
