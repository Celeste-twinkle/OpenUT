//! Width-based line splitting shared by desktop presentation code.

use std::ops::Range;

/// Fill from the suffix so a tracker's identifying tail stays on the final line.
pub(super) fn tail_ranges(
    text: &str,
    width: f32,
    measure: impl Fn(Range<usize>) -> f32,
) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut end = text.len();
    while end > 0 {
        let mut start = end;
        for (index, _) in text[..end].char_indices().rev() {
            if start < end && measure(index..end) > width {
                break;
            }
            start = index;
        }
        ranges.push(start..end);
        end = start;
    }
    ranges.reverse();
    ranges
}

pub(super) fn firmware_lines(text: &str, width: f32, measure: impl Fn(&str) -> f32) -> String {
    wrap_phrases(&text.replace('.', ".|"), width, measure)
}

pub(super) fn wrap_phrases(text: &str, width: f32, measure: impl Fn(&str) -> f32) -> String {
    wrap_for(openut::language::Language::Ja, text, width, measure)
}

pub(super) fn wrap_for(
    language: openut::language::Language,
    text: &str,
    width: f32,
    measure: impl Fn(&str) -> f32,
) -> String {
    let phrases: Vec<_> = text.split('|').collect();
    openut::text_wrap::wrap(
        language,
        openut::text_wrap::JapanesePolicy::Desktop,
        &phrases,
        width,
        measure,
    )
    .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serial_lines_fill_from_the_tail_and_keep_each_character() {
        for width in [4, 7, 12] {
            let text = "SYNTHETIC-1234567890";
            let ranges = tail_ranges(text, width as f32, |range| range.len() as f32);
            let lines: Vec<_> = ranges.iter().map(|range| &text[range.clone()]).collect();
            assert_eq!(lines.concat(), text);
            assert!(lines.iter().all(|line| line.len() <= width));
            assert!(lines.iter().skip(1).all(|line| line.len() == width));
            assert_eq!(lines.last().unwrap().len(), width);
        }
        assert!(tail_ranges("", 10.0, |_| 0.0).is_empty());
    }

    #[test]
    fn serial_tail_measurement_can_use_different_font_weights() {
        let text = "AAAAA1234";
        let ranges = tail_ranges(text, 8.0, |range| {
            text[range]
                .chars()
                .map(|c| if c.is_ascii_digit() { 2.0 } else { 1.0 })
                .sum()
        });
        assert_eq!(ranges, [0..5, 5..9]);
    }

    #[test]
    fn firmware_prefers_the_period_boundary_and_splits_an_oversize_part() {
        let measure = |text: &str| text.chars().count() as f32;
        assert_eq!(firmware_lines("12.345.6789", 7.0, measure), "12.345.\n6789");
        assert_eq!(
            firmware_lines("12345678.90", 5.0, measure),
            "12345\n678.\n90"
        );
    }

    #[test]
    fn firmware_keeps_periods_with_preceding_digits_at_width_boundaries() {
        let measure = |text: &str| text.chars().count() as f32;
        assert_eq!(firmware_lines("1.2.3000.4", 4.0, measure), "1.2.\n300\n0.4");
        for text in ["1.2.3000.4", "1234.5", "12.345678.90", "1.2345."] {
            for width in 2..=10 {
                let wrapped = firmware_lines(text, width as f32, measure);
                assert_eq!(wrapped.replace('\n', ""), text);
                for line in wrapped.lines() {
                    assert!(measure(line) <= width as f32, "{text}: {wrapped:?}");
                    assert!(!line.starts_with('.'), "{text}: {wrapped:?}");
                }
            }
        }

        let weighted = |text: &str| {
            text.chars()
                .map(|character| if character == '.' { 0.5 } else { 2.0 })
                .sum::<f32>()
        };
        for width in [3.0, 4.5, 8.0] {
            let text = "1.2.3000.4";
            let wrapped = firmware_lines(text, width, weighted);
            assert_eq!(wrapped.replace('\n', ""), text);
            for line in wrapped.lines() {
                assert!(weighted(line) <= width, "{width}: {wrapped:?}");
                assert!(!line.starts_with('.'), "{width}: {wrapped:?}");
            }
        }
    }

    #[test]
    fn oversize_phrases_obey_kinsoku_and_keep_short_serial_runs_whole() {
        let measure = |text: &str| text.chars().count() as f32;
        for text in [
            "日本語、です",
            "胸の高さから、|トラッカー1（…AB-12）の|位置を|確認してください",
        ] {
            let wrapped = wrap_phrases(text, 8.0, measure);
            assert_eq!(wrapped.replace('\n', ""), text.replace('|', ""));
            for line in wrapped.lines() {
                assert!(measure(line) <= 8.0);
                assert!(!line.starts_with(['、', '。', '）', 'ー', '…', 'っ']));
            }
        }
        assert_eq!(
            wrap_phrases("日本語、です", 3.0, measure),
            "日本\n語、で\nす"
        );
        assert_eq!(
            wrap_phrases("故障しました、ABCDの", 9.0, measure),
            "故障しました、\nABCDの"
        );
    }
}
