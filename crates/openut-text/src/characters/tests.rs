use std::collections::BTreeMap;

use super::*;

fn catalog() -> Catalog {
    Catalog::parse(&BTreeMap::from([
        ("languages.toml".to_owned(), include_str!("../../tests/fixtures/text/languages.toml").replace("released = true", "released = false").replacen("released = false", "released = true", 1)),
        ("common.toml".to_owned(), "[name]\nplace='共通'\nwhen='いつも'\nja=\"★日本語\\n共通\"\nen=\"Common\u{a0}name\"\n".to_owned()),
        ("screen.toml".to_owned(), "[button]\nplace='右'\nwhen='いつも'\nja='日本語のボタン'\nen='Button'\n".to_owned()),
        ("report.toml".to_owned(), "[_file]\nlanguages=['ja','en']\n[title]\nplace='先頭'\nwhen='いつも'\nja='報告'\nen='Report'\n".to_owned()),
    ])).unwrap()
}

#[test]
fn every_file_includes_common_and_printable_ascii_but_not_controls() {
    let catalog = catalog();
    let ja = &catalog.languages[0];
    for text in &catalog.files {
        let set = file(&catalog, text, ja);
        assert!(set.contains('★'));
        assert!(set.contains('共'));
        assert!(!set.chars().any(char::is_control));
        assert!((' '..='~').all(|letter| set.contains(letter)));
        assert_eq!(
            set.chars().collect::<BTreeSet<_>>().len(),
            set.chars().count()
        );
    }
}

#[test]
fn unpublished_missing_japanese_is_excluded_but_authored_common_and_nbsp_remain() {
    let catalog = catalog();
    let en = catalog.languages.iter().find(|l| l.tag == "en").unwrap();
    let ko = catalog.languages.iter().find(|l| l.tag == "ko").unwrap();
    assert!(!en.released);
    let en_set = all(&catalog, en);
    assert!(en_set.contains('\u{a0}'));
    assert!(!en_set.contains('★'));
    let ko_set = all(&catalog, ko);
    assert!(ko_set.is_ascii());
    assert_eq!(ko_set.len(), 95);
    assert_eq!(counts(&catalog, en), (3, 3));
    assert_eq!(counts(&catalog, ko), (0, 2));
    let report = catalog.files.iter().find(|f| f.name == "report").unwrap();
    assert_eq!(report.text(&report.items[0], "ko"), "Report");
    assert_eq!(fallbacks(report, ko), 1);
}

#[test]
fn released_language_uses_effective_fallbacks_and_each_set_is_deterministic() {
    let catalog = catalog();
    let mut ko = catalog
        .languages
        .iter()
        .find(|l| l.tag == "ko")
        .unwrap()
        .clone();
    ko.released = true;
    let result = all(&catalog, &ko);
    assert!(result.contains('★'));
    assert!(result.contains('本'));
    assert_eq!(result, all(&catalog, &ko));
}
