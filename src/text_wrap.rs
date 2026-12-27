//! Language-aware line breaking, with the two original Japanese presentations.
use crate::language::Language;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JapanesePolicy {
    Desktop,
    Notice,
}

pub fn wrap(
    language: Language,
    legacy: JapanesePolicy,
    text: &[&str],
    width: f32,
    measure: impl Fn(&str) -> f32,
) -> Vec<String> {
    // NBSP is a new explicit no-break instruction; all existing Japanese
    // catalog inputs keep their original Desktop/Notice algorithms.
    if language == Language::Ja && !text.iter().any(|part| part.contains('\u{a0}')) {
        return match legacy {
            JapanesePolicy::Desktop => legacy_desktop(&text.join("|"), width, measure)
                .split('\n')
                .map(str::to_owned)
                .collect(),
            JapanesePolicy::Notice => legacy_notice(text, width, measure),
        };
    }
    let cjk = matches!(language, Language::Ja | Language::ZhHans | Language::ZhHant);
    text.join("")
        .split('\n')
        .flat_map(|line| international(line, width, cjk, &measure))
        .collect()
}
const NOTICE_NO_START: &str = "、。，．）」』ー…ぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮ";
const CJK_NO_START: &str = "，。！？：；）》”」』、…%";
const CJK_NO_END: &str = "（《“「『";

fn international(text: &str, width: f32, cjk: bool, measure: &impl Fn(&str) -> f32) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut breaks = vec![0];
    for i in 1..chars.len() {
        let (left, right) = (chars[i - 1], chars[i]);
        let glue =
            left == '\u{a0}' || right == '\u{a0}' || left == '\u{2060}' || right == '\u{2060}';
        let allowed = if cjk {
            !(left.is_ascii_alphanumeric() && right.is_ascii_alphanumeric())
                && !CJK_NO_END.contains(left)
                && !CJK_NO_START.contains(right)
        } else {
            left == ' '
        };
        if allowed && !glue {
            breaks.push(i);
        }
    }
    breaks.push(chars.len());
    let mut rows = Vec::new();
    let mut row = String::new();
    for part in breaks.windows(2) {
        let token: String = chars[part[0]..part[1]].iter().collect();
        if token.is_empty() {
            continue;
        }
        let candidate = format!("{row}{token}");
        if !row.is_empty() && measure(candidate.trim_end_matches(' ')) > width {
            rows.push(row.trim_end_matches(' ').to_owned());
            row.clear();
        }
        // A word longer than the line can split by characters, but NBSP/glue
        // spans and Chinese alphanumeric runs remain indivisible.
        let mut atoms = Vec::<String>::new();
        for c in token.chars() {
            let glued = atoms
                .last()
                .and_then(|s| s.chars().last())
                .is_some_and(|last| {
                    last == '\u{a0}'
                        || c == '\u{a0}'
                        || last == '\u{2060}'
                        || c == '\u{2060}'
                        || (cjk
                            && ((last.is_ascii_alphanumeric() && c.is_ascii_alphanumeric())
                                || CJK_NO_END.contains(last)
                                || CJK_NO_START.contains(c)))
                });
            if glued {
                // The preceding predicate can be true only with a previous atom.
                atoms.last_mut().unwrap().push(c);
            } else {
                atoms.push(c.to_string());
            }
        }
        if !cjk
            && !token.contains(['\u{a0}', '\u{2060}'])
            && measure(token.trim_end_matches(' ')) > width
        {
            for atom in atoms {
                if row.is_empty() && atom == " " {
                    continue;
                }
                if !row.is_empty() && measure(format!("{row}{atom}").trim_end_matches(' ')) > width
                {
                    rows.push(row.trim_end_matches(' ').to_owned());
                    row.clear();
                }
                row.push_str(&atom);
            }
        } else {
            row.push_str(if row.is_empty() {
                token.trim_start_matches(' ')
            } else {
                &token
            });
        }
    }
    if !row.is_empty() || rows.is_empty() {
        rows.push(row.trim_end_matches(' ').to_owned());
    }
    rows
}

fn legacy_desktop(text: &str, width: f32, measure: impl Fn(&str) -> f32) -> String {
    let mut rows = Vec::new();
    for sentence in text.split('\n') {
        let mut row = String::new();
        for phrase in sentence.split('|') {
            let start = row.len();
            row.push_str(phrase);
            if measure(&row) <= width {
                continue;
            }
            row.truncate(start);
            if measure(phrase) <= width {
                if !row.is_empty() {
                    rows.push(std::mem::take(&mut row));
                }
                row.push_str(phrase);
            } else {
                for (index, character) in phrase.char_indices() {
                    let start = row.len();
                    row.push(character);
                    if start > 0 && measure(&row) > width {
                        row.truncate(start);
                        let cut = line_carry(&row, &phrase[index..], width, &measure);
                        let carry = row.split_off(cut);
                        rows.push(std::mem::replace(&mut row, carry));
                        row.push(character);
                    }
                }
            }
        }
        rows.push(row);
    }
    rows.join("\n")
}

fn line_carry(row: &str, next: &str, width: f32, measure: &impl Fn(&str) -> f32) -> usize {
    const NO_START: &str = ".、。，．）」』ー…ぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮ";
    let serial_char = |c: char| c.is_ascii_alphanumeric() || c == '-';
    let run_start = row.trim_end_matches(serial_char).len();
    let run_end = next.len() - next.trim_start_matches(serial_char).len();
    let mut cut = row.len();
    if (1..row.len()).contains(&run_start)
        && run_end > 0
        && measure(&format!("{}{}", &row[run_start..], &next[..run_end])) <= width
    {
        cut = run_start;
    }
    while row[cut..]
        .chars()
        .chain(next.chars())
        .next()
        .is_some_and(|character| NO_START.contains(character))
    {
        let Some((index, _)) = row[..cut].char_indices().next_back() else {
            break;
        };
        if index == 0 {
            break;
        }
        cut = index;
    }
    let first = next.chars().next().unwrap_or_default();
    if measure(&format!("{}{first}", &row[cut..])) <= width {
        cut
    } else {
        row.len()
    }
}

fn legacy_notice(phrases: &[&str], width: f32, measure: impl Fn(&str) -> f32) -> Vec<String> {
    let advance = |c: char| measure(c.encode_utf8(&mut [0; 4]));
    let measure = |text: &str| text.chars().map(&advance).sum::<f32>();
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut used = 0.0;
    for phrase in phrases {
        let phrase_width = measure(phrase);
        if used + phrase_width <= width {
            line.push_str(phrase);
            used += phrase_width;
        } else if phrase_width <= width {
            lines.push(std::mem::take(&mut line));
            line.push_str(phrase);
            used = phrase_width;
        } else {
            for (index, character) in phrase.char_indices() {
                let advance_width = advance(character);
                if !line.is_empty() && used + advance_width > width {
                    let next = &phrase[index..];
                    let split = carry_start(&line, next, width, &measure);
                    let split = if measure(&line[split..]) + advance_width <= width {
                        split
                    } else {
                        line.len()
                    };
                    let carry = line.split_off(split);
                    lines.push(std::mem::replace(&mut line, carry));
                    used = measure(&line);
                }
                line.push(character);
                used += advance_width;
            }
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

fn serial_character(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '-'
}

fn carry_start(line: &str, next: &str, width: f32, measure: &impl Fn(&str) -> f32) -> usize {
    let trailing = line.trim_end_matches(serial_character).len();
    let leading = next.len() - next.trim_start_matches(serial_character).len();
    let mut split = line.len();
    if leading > 0 && trailing > 0 && trailing < line.len() {
        let run_width = measure(&line[trailing..]) + measure(&next[..leading]);
        if run_width <= width {
            split = trailing;
        }
    }
    while line[split..]
        .chars()
        .chain(next.chars())
        .next()
        .is_some_and(|character| NOTICE_NO_START.contains(character))
    {
        let Some((index, _)) = line[..split].char_indices().next_back() else {
            break;
        };
        if index == 0 {
            break;
        }
        split = index;
    }
    split
}

#[cfg(test)]
mod tests {
    use super::*;
    fn width(text: &str) -> f32 {
        text.chars().count() as f32
    }
    fn lines(language: Language, text: &str, limit: f32) -> Vec<String> {
        wrap(language, JapanesePolicy::Desktop, &[text], limit, width)
    }
    #[test]
    fn english_and_korean_wrap_words_trim_break_spaces_and_split_long_words() {
        for language in [Language::En, Language::Ko] {
            assert_eq!(
                lines(language, "  one two three  ", 7.0),
                ["one two", "three"]
            );
            assert_eq!(
                lines(language, "abcdefghijkl", 4.0),
                ["abcd", "efgh", "ijkl"]
            );
            assert_eq!(lines(language, "one\ntwo\n", 8.0), ["one", "two", ""]);
            assert_eq!(lines(language, "", 1.0), [""]);
        }
        assert_eq!(
            lines(Language::Ko, "전원 트래커2（…AB12） 확인", 30.0),
            ["전원 트래커2（…AB12） 확인"]
        );
        assert_eq!(
            lines(Language::Ko, "전원 트래커2（…AB12） 확인", 14.0),
            ["전원 트래커2（…AB12）", "확인"]
        );
    }
    #[test]
    fn nonbreaking_spaces_and_word_joiners_keep_their_whole_token() {
        for language in [Language::En, Language::Ko] {
            for text in ["10\u{a0}cm", "Tracker\u{a0}2", "AB\u{2060}12"] {
                for limit in 1..=20 {
                    assert_eq!(lines(language, text, limit as f32), [text]);
                }
            }
        }
    }
    #[test]
    fn nonbreaking_space_units_remain_whole_in_every_language_and_surface() {
        for language in Language::ALL {
            for policy in [JapanesePolicy::Desktop, JapanesePolicy::Notice] {
                for limit in 1..=20 {
                    assert_eq!(
                        wrap(language, policy, &["10\u{a0}cm"], limit as f32, width),
                        ["10\u{a0}cm"]
                    );
                }
            }
        }
    }
    #[test]
    fn both_chinese_scripts_keep_punctuation_and_ascii_runs_together() {
        for language in [Language::ZhHans, Language::ZhHant] {
            for text in [
                "請看「漢字」和『文字』。",
                "電池（…AB12）剩下20%，請充電！",
                "A123中文B456",
            ] {
                for limit in 1..=text.chars().count() {
                    let rows = lines(language, text, limit as f32);
                    assert_eq!(rows.concat(), text);
                    for row in &rows {
                        assert!(!row.starts_with(|c| CJK_NO_START.contains(c)), "{rows:?}");
                        assert!(!row.ends_with(|c| CJK_NO_END.contains(c)), "{rows:?}");
                    }
                    for pair in rows.windows(2) {
                        assert!(
                            !(pair[0]
                                .chars()
                                .last()
                                .is_some_and(|c| c.is_ascii_alphanumeric())
                                && pair[1]
                                    .chars()
                                    .next()
                                    .is_some_and(|c| c.is_ascii_alphanumeric()))
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn every_language_and_one_character_width_preserves_all_non_space_characters() {
        for language in Language::ALL {
            for text in [
                "日本語、です",
                "word oversized123456 words",
                "트래커2（…AB12） 확인",
                "文字「漢字」20%",
                "10\u{a0}cm unit",
            ] {
                for limit in 1..=30 {
                    for policy in [JapanesePolicy::Desktop, JapanesePolicy::Notice] {
                        let rows = wrap(language, policy, &[text], limit as f32, width);
                        assert_eq!(rows.concat().replace(' ', ""), text.replace(' ', ""));
                        if language != Language::Ja {
                            assert!(
                                rows.iter()
                                    .all(|row| !row.starts_with(' ') && !row.ends_with(' '))
                            );
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn japanese_profiles_retain_their_original_phrase_and_punctuation_decisions() {
        assert_eq!(
            wrap(
                Language::Ja,
                JapanesePolicy::Desktop,
                &["日本語、です"],
                3.0,
                width
            ),
            ["日本", "語、で", "す"]
        );
        assert_eq!(
            wrap(
                Language::Ja,
                JapanesePolicy::Notice,
                &["残りはAB-12です"],
                5.0,
                width
            ),
            ["残りは", "AB-12", "です"]
        );
        assert_eq!(
            wrap(
                Language::Ja,
                JapanesePolicy::Notice,
                &["WXYZ-01234"],
                4.0,
                width
            ),
            ["WXYZ", "-012", "34"]
        );
    }
}
