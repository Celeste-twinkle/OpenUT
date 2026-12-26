/// `report.toml`
pub mod report {
    use super::Language;

    #[doc = " ファイルの頭: いつも"]
    pub const fn title(language: Language) -> &'static str {
        match language {
            Language::Ja => "報告",
            Language::En | Language::ZhHans | Language::Ko => "Report",
        }
    }

    /// Glyphs of this file, common texts and printable ASCII, by Language::index().
    pub const FONT_CHARACTERS: [&str; 4] = [" !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~告報", " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~", " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~", " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~"];
    /// Items of this file whose effective text is in another language.
    pub const FALLBACK_ITEMS: [usize; 4] = [0, 0, 1, 1];
}
/// `screen.toml`
pub mod screen {
    use super::Language;

    #[doc = " 右のボタン: 押すと、閉じる"]
    pub const fn close(language: Language) -> &'static str {
        match language {
            Language::Ja | Language::Ko => "閉じる",
            Language::En => "Close",
            Language::ZhHans => "关闭",
        }
    }

    #[doc = " 一覧の下: トラッカーが別の棚に移ったとき"]
    pub fn moved(language: Language, tracker: impl ::std::fmt::Display, shelf: impl ::std::fmt::Display) -> String {
        match language {
            Language::Ja | Language::Ko => format!("{tracker}は、|棚{shelf}に\n\"移りました\"\u{2060}"),
            Language::En => format!("Shelf {shelf} now has {tracker}"),
            Language::ZhHans => format!("{tracker}已移到{shelf}"),
        }
    }

    /// Glyphs of this file, common texts and printable ASCII, by Language::index().
    pub const FONT_CHARACTERS: [&str; 4] = [" !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~\u{2060}、しじたにはまりる棚移閉", " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~", " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~关到已移闭", " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~"];
    /// Items of this file whose effective text is in another language.
    pub const FALLBACK_ITEMS: [usize; 4] = [0, 0, 0, 2];
}

const ALL_FONT_CHARACTERS: [&str; 4] = [" !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~\u{2060}、しじたにはまりる告報棚移閉", " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~", " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~关到已移闭", " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~"];

/// Glyphs used by the one font pair of a language.
pub const fn font_characters(language: Language) -> &'static str {
    ALL_FONT_CHARACTERS[language.index()]
}

/// Number of items whose effective text is in another language.
pub const fn fallback_count(language: Language) -> usize {
    report::FALLBACK_ITEMS[language.index()] + screen::FALLBACK_ITEMS[language.index()]
}

const TRANSLATION_COUNTS: [(usize, usize); 4] = [(3, 3), (3, 3), (2, 2), (0, 2)];

/// Own translations / applicable items, excluding deliberately omitted languages.
pub const fn translation_counts(language: Language) -> (usize, usize) {
    TRANSLATION_COUNTS[language.index()]
}
