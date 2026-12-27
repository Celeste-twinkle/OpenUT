use crate::Catalog;
use std::collections::BTreeMap;

const LANGUAGES: &str = "[ja]\nreleased=true\nname='日本語'\nguide='docs/guide'\ninstaller='japanese'\n[en]\nreleased=true\nname='English'\nguide='docs/guide/en'\ninstaller='english'\n[zh-Hans]\nreleased=false\nname='简体中文'\nguide='docs/guide/en'\ninstaller='chinesesimplified'\n[zh-Hant]\nreleased=false\nname='繁體中文'\nguide='docs/guide/en'\ninstaller='chinesetraditional'\n[ko]\nreleased=false\nname='한국어'\nguide='docs/guide/en'\ninstaller='korean'\n";

fn parse(glossary: &str, ja: &str, en: &str, extra: &str) -> Result<Catalog, crate::Problems> {
    let escaped = |text: &str| {
        format!(
            "\"{}\"",
            text.replace('\\', "\\\\")
                .replace('\"', "\\\"")
                .replace('\n', "\\n")
                .replace('\r', "\\r")
                .replace('\t', "\\t")
        )
    };
    let item = format!(
        "[label]\nplace='画面'\nwhen='いつも'\nja={}\nen={}\n{extra}",
        escaped(ja),
        escaped(en)
    );
    Catalog::parse(&BTreeMap::from([
        ("languages.toml".into(), LANGUAGES.into()),
        ("glossary.toml".into(), glossary.into()),
        ("screen.toml".into(), item),
    ]))
}

#[test]
fn longest_japanese_terms_win_after_removing_break_markers_and_newlines() {
    let words = "[tracker]\nja=['トラッカー']\nen='tracker'\n[map]\nja=['トラッカーマップ']\nen='tracking map'\n";
    assert!(parse(words, "トラッカー|マッ\nプ", "Tracking Map", "").is_ok());
    let errors = parse(words, "トラッカーマップ", "tracker", "").unwrap_err();
    assert_eq!(errors.0.len(), 1);
    assert!(errors.to_string().contains("`map`"));
    assert!(parse(words, "トラッカーマップとトラッカー", "tracking map", "").is_err());
}

#[test]
fn also_test_false_and_explicit_exceptions_do_not_disable_avoid() {
    let words = "[setup]\nja=['セットアップ']\nen='setup'\nalso={en=['set up']}\navoid={en=['installation']}\n[log]\nja=['ログ']\nen='log'\ntest=false\navoid={en=['journal']}\n";
    assert!(parse(words, "セットアップとログ", "SET\u{a0}UP complete", "").is_ok());
    assert!(
        parse(
            words,
            "セットアップ",
            "done",
            "glossary_skip='状態の短い表示'"
        )
        .is_ok()
    );
    for (ja, en, extra) in [
        ("関係のない文", "installation", ""),
        ("ログ", "journal", ""),
        (
            "セットアップ",
            "installation",
            "glossary_skip='状態の短い表示'",
        ),
    ] {
        assert!(parse(words, ja, en, extra).is_err());
    }
}

#[test]
fn each_language_only_applies_its_own_avoid_list() {
    let words = "[settings]\nja=['設定']\nen='settings'\nzh-Hans='设置'\nzh-Hant='設定'\nko='설정'\navoid={zh-Hans=['設定'],zh-Hant=['设置'],ko=['BADKO']}\n";
    assert!(
        parse(
            words,
            "設定",
            "Settings",
            "zh-Hans='设置'\nzh-Hant='設定'\nko='설정'"
        )
        .is_ok()
    );
    for (field, value) in [("zh-Hans", "設定"), ("zh-Hant", "设置"), ("ko", "BADKO")] {
        let errors = parse(words, "別の文", "text", &format!("{field}='{value}'")).unwrap_err();
        assert_eq!(errors.0.len(), 1);
        assert_eq!(errors.0[0].field.as_deref(), Some(field));
    }
}

#[test]
fn malformed_lists_and_empty_exception_reasons_are_rejected() {
    for words in [
        "[term]\nja=[]\nen='word'",
        "[term]\nja=['用語']\nen='word'\navoid={en='bad'}",
    ] {
        assert!(parse(words, "用語", "word", "").is_err());
    }
    assert!(
        parse(
            "[term]\nja=['用語']\nen='word'",
            "用語",
            "word",
            "glossary_skip=''"
        )
        .is_err()
    );
}

#[test]
fn a_prescribed_compound_alias_keeps_disallowed_number_spellings_disallowed() {
    let words = "[figure_eight]\nja=['八の字']\nen='figure eight'\nalso={en=['figure-eight']}\navoid={en=['figure-8','figure 8','figure8']}\n";
    assert!(
        parse(
            words,
            "八の字の見本",
            "Insufficient figure-eight samples",
            ""
        )
        .is_ok()
    );
    for spelling in ["figure-8", "figure 8", "figure8"] {
        assert!(parse(words, "八の字", spelling, "").is_err());
    }
}
