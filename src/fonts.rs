//! One system-font candidate table for the desktop and SteamVR renderers.

use std::path::PathBuf;

use crate::language::Language;

/// A regular/bold pair from one language. Family aliases retain the existing
/// Japanese face choices of the two independent font parsers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub regular: &'static str,
    pub bold: Option<&'static str>,
    pub desktop_family: &'static str,
    pub overlay_family: &'static str,
    pub overlay_bold_family: Option<&'static str>,
}

const JAPANESE: [Candidate; 3] = [
    Candidate {
        regular: "yugothm.ttc",
        bold: Some("yugothb.ttc"),
        desktop_family: "Yu Gothic UI",
        overlay_family: "Yu Gothic UI",
        overlay_bold_family: Some("Yu Gothic UI Bold"),
    },
    Candidate {
        regular: "meiryo.ttc",
        bold: Some("meiryob.ttc"),
        desktop_family: "Meiryo UI",
        overlay_family: "Meiryo",
        overlay_bold_family: Some("Meiryo Bold"),
    },
    Candidate {
        regular: "msgothic.ttc",
        bold: None,
        desktop_family: "MS Gothic",
        overlay_family: "MS Gothic",
        overlay_bold_family: None,
    },
];
const ENGLISH: [Candidate; 2] = [
    Candidate {
        regular: "segoeui.ttf",
        bold: Some("segoeuib.ttf"),
        desktop_family: "Segoe UI",
        overlay_family: "Segoe UI",
        overlay_bold_family: Some("Segoe UI Bold"),
    },
    Candidate {
        regular: "tahoma.ttf",
        bold: Some("tahomabd.ttf"),
        desktop_family: "Tahoma",
        overlay_family: "Tahoma",
        overlay_bold_family: Some("Tahoma Bold"),
    },
];
const SIMPLIFIED: [Candidate; 2] = [
    Candidate {
        regular: "msyh.ttc",
        bold: Some("msyhbd.ttc"),
        desktop_family: "Microsoft YaHei UI",
        overlay_family: "Microsoft YaHei UI",
        overlay_bold_family: Some("Microsoft YaHei UI Bold"),
    },
    Candidate {
        regular: "simsun.ttc",
        bold: None,
        desktop_family: "SimSun",
        overlay_family: "SimSun",
        overlay_bold_family: None,
    },
];
const TRADITIONAL: [Candidate; 1] = [Candidate {
    regular: "msjh.ttc",
    bold: Some("msjhbd.ttc"),
    desktop_family: "Microsoft JhengHei UI",
    overlay_family: "Microsoft JhengHei UI",
    overlay_bold_family: Some("Microsoft JhengHei UI Bold"),
}];
const KOREAN: [Candidate; 1] = [Candidate {
    regular: "malgun.ttf",
    bold: Some("malgunbd.ttf"),
    desktop_family: "Malgun Gothic",
    overlay_family: "Malgun Gothic",
    overlay_bold_family: Some("Malgun Gothic Bold"),
}];

pub const fn candidates(language: Language) -> &'static [Candidate] {
    match language {
        Language::Ja => &JAPANESE,
        Language::En => &ENGLISH,
        Language::ZhHans => &SIMPLIFIED,
        Language::ZhHant => &TRADITIONAL,
        Language::Ko => &KOREAN,
    }
}

pub fn system_fonts_dir() -> Option<PathBuf> {
    let windows = std::env::var_os("WINDIR")
        .filter(|path| !path.is_empty())
        .or_else(|| std::env::var_os("SystemRoot").filter(|path| !path.is_empty()))?;
    Some(PathBuf::from(windows).join("Fonts"))
}

#[cfg(test)]
fn font_inventory_sha256(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_inventory_records_fixed_width_lowercase_sha256() {
        assert_eq!(
            font_inventory_sha256(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            font_inventory_sha256(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn every_registered_language_has_only_its_own_ordered_candidates() {
        assert_eq!(Language::ALL.len(), 5);
        for language in Language::ALL {
            assert!(!candidates(language).is_empty());
            for candidate in candidates(language) {
                assert!(!candidate.regular.is_empty());
                assert!(!candidate.desktop_family.is_empty());
                assert!(!candidate.overlay_family.is_empty());
                assert_eq!(
                    candidate.bold.is_some(),
                    candidate.overlay_bold_family.is_some()
                );
            }
        }
        assert_eq!(candidates(Language::Ja)[0].regular, "yugothm.ttc");
        assert_eq!(candidates(Language::Ja)[1].desktop_family, "Meiryo UI");
        assert_eq!(candidates(Language::Ja)[1].overlay_family, "Meiryo");
        assert_eq!(candidates(Language::ZhHans)[0].regular, "msyh.ttc");
        assert_eq!(candidates(Language::ZhHant)[0].regular, "msjh.ttc");
        assert_eq!(candidates(Language::Ko)[0].regular, "malgun.ttf");
    }
}

#[cfg(all(test, windows))]
mod windows_evidence {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn lg5_windows_font_inventory_and_required_glyph_coverage() {
        let folder = system_fonts_dir().expect("Windows system fonts folder");
        let mut files = BTreeSet::new();
        for language in Language::ALL {
            for candidate in candidates(language) {
                files.insert(candidate.regular);
                files.extend(candidate.bold);
            }
        }
        let inventory: Vec<_> = files
            .into_iter()
            .map(|file| match std::fs::read(folder.join(file)) {
                Ok(bytes) => serde_json::json!({
                    "file": file, "present": true, "bytes": bytes.len(),
                    "sha256": font_inventory_sha256(&bytes),
                }),
                Err(error) => serde_json::json!({
                    "file": file, "present": false, "error_kind": format!("{:?}", error.kind()),
                }),
            })
            .collect();
        let mut rows = Vec::new();
        for language in Language::ALL {
            let required = crate::text::font_characters(language);
            let counts = crate::text::translation_counts(language);
            let scope = if required.is_ascii() {
                "ASCII-only"
            } else {
                "generated-text-only"
            };
            let font = crate::steamvr::font::read_font_for(&folder, language);
            if language.released() {
                assert!(
                    font.is_some(),
                    "a released language must have a usable system font"
                );
            }
            if let Some(font) = &font {
                assert!(required.chars().all(|character| font.has_glyph(character)));
                if language != Language::Ja {
                    assert!(candidates(language).iter().any(|candidate| {
                        font.name().is_some_and(|name| {
                            name.strip_suffix(" Regular")
                                .unwrap_or(name)
                                .eq_ignore_ascii_case(candidate.overlay_family)
                        })
                    }));
                }
            }
            let row = serde_json::json!({
                "language": language.tag(), "released": language.released(),
                "authored_items": counts.0, "total_items": counts.1,
                "fallback_items": crate::text::fallback_count(language),
                "required_characters": required.chars().count(), "coverage_scope": scope,
                "font_available": font.is_some(),
                "selected_overlay_family": font.as_ref().and_then(|font| font.name()),
                "status": if font.is_some() { "covered" } else { "SKIPPED: language system font unavailable" },
            });
            println!("LG5_FONT {}", row);
            rows.push(row);
        }
        let evidence = serde_json::json!({
            "scope": "Actual windows-latest files and generated required characters; ASCII-only is not CJK glyph coverage.",
            "files": inventory, "languages": rows,
        });
        println!("LG5_FONT_FILES {}", evidence["files"]);
        if let Some(directory) = std::env::var_os("OPENUT_FONT_EVIDENCE_DIR") {
            let directory = PathBuf::from(directory);
            std::fs::create_dir_all(&directory).unwrap();
            std::fs::write(
                directory.join("font-inventory.json"),
                serde_json::to_vec_pretty(&evidence).unwrap(),
            )
            .unwrap();
        }
    }
}
