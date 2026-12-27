//! Compiles and calls the functions generated from `fixtures/text`. A test in
//! `src/generate.rs` keeps them the same as what the generator writes today.

mod language {
    include!("fixtures/generated/language.rs");
}
mod text {
    use super::language::Language;
    include!("fixtures/generated/text.rs");
}

use language::Language;

#[test]
fn values_go_where_each_language_puts_them() {
    let moved = |language| text::screen::moved(language, "T1", 2);
    assert_eq!(moved(Language::Ja), "T1は、|棚2に\n\"移りました\"\u{2060}");
    assert_eq!(moved(Language::En), "Shelf 2 now has T1");
    assert_eq!(moved(Language::ZhHans), "T1已移到2");
}

#[test]
fn a_missing_translation_shows_japanese_and_an_excluded_language_shows_english() {
    const CLOSE: &str = text::screen::close(Language::En);
    assert_eq!(CLOSE, "Close");
    assert_eq!(text::screen::close(Language::Ko), "閉じる");
    assert_eq!(text::report::title(Language::Ja), "報告");
    assert_eq!(text::report::title(Language::ZhHans), "Report");
    assert_eq!(text::report::title(Language::Ko), "Report");
}

#[test]
fn the_language_type_carries_the_list() {
    assert_eq!(
        Language::ALL.map(Language::tag),
        ["ja", "en", "zh-Hans", "ko"]
    );
    assert_eq!(
        Language::ALL.map(Language::released),
        [true, true, true, false]
    );
    assert_eq!(Language::Ko.name(), "한국어");
    assert_eq!(Language::ZhHans.guide(), "docs/guide/en");
    assert_eq!(Language::ZhHans.installer(), "chinesesimplified");
}

#[test]
fn generated_glyph_tables_and_translation_counts_match_each_language() {
    assert_eq!(Language::ALL.map(Language::index), [0, 1, 2, 3]);
    for language in Language::ALL {
        let all = text::font_characters(language);
        assert!((' '..='~').all(|letter| all.contains(letter)));
        assert!(!all.chars().any(char::is_control));
        for table in [text::report::FONT_CHARACTERS, text::screen::FONT_CHARACTERS] {
            assert!(
                table[language.index()]
                    .chars()
                    .all(|letter| all.contains(letter))
            );
        }
    }
    assert_eq!(text::translation_counts(Language::Ja), (3, 3));
    assert_eq!(text::translation_counts(Language::En), (3, 3));
    assert_eq!(text::translation_counts(Language::ZhHans), (2, 2));
    assert_eq!(text::translation_counts(Language::Ko), (0, 2));
    assert_eq!(text::fallback_count(Language::Ja), 0);
    assert_eq!(text::fallback_count(Language::Ko), 3);
    assert!(text::font_characters(Language::Ko).is_ascii());
    assert!(text::screen::FONT_CHARACTERS[Language::Ja.index()].contains('棚'));
}
