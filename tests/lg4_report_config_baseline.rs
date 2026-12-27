use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use openut::calib_attempt::AttemptEnd;
use openut::calib_flow::CalibrationFailure;
use openut::config::{NotifyConfig, WatchConfig};
use openut::language::Language;
use openut::report::{
    AttemptOmission, AttemptSummary, Entry, Omission, PreparedBundle, RecordingSummary, utc_stamp,
};
use openut::text::report;
use serde_json::{Value, json};

const NOW: i64 = 1_796_515_200_123;

fn empty_bundle() -> PreparedBundle {
    PreparedBundle {
        entries: Vec::new(),
        omissions: Vec::new(),
        omitted_record_lines: 0,
        omitted_log_lines: 0,
        includes_recording: false,
        created_ms: NOW,
        recordings: Vec::new(),
        attempts: Vec::new(),
        attempt_omissions: BTreeMap::new(),
    }
}

fn readmes(language: Language) -> Vec<Value> {
    let omissions = [
        Omission::EnvironmentPrivacy,
        Omission::LogsPrivacy,
        Omission::RecordingPrivacy,
        Omission::RecordingSize,
        Omission::LogsSize,
        Omission::UnreadableLog,
    ];
    let mut cases = vec![json!({"case": "empty", "text": empty_bundle().readme(language)})];
    for (index, omission) in omissions.iter().enumerate() {
        let mut bundle = empty_bundle();
        bundle.omissions.push(*omission);
        cases.push(json!({"case": format!("omission-{index}"), "text": bundle.readme(language)}));
    }
    let mut bundle = empty_bundle();
    bundle.entries = [
        "environment.txt",
        "config-summary.toml",
        "logs/20261226.log",
    ]
    .map(|name| Entry {
        name: name.to_owned(),
        bytes: Vec::new(),
    })
    .into();
    bundle.omissions = omissions.into();
    bundle.omitted_log_lines = 19;
    for (index, (first, last, footer)) in [
        (None, None, false),
        (None, None, true),
        (Some(NOW - 1_000), None, false),
        (Some(NOW - 1_000), None, true),
        (None, Some(NOW), false),
        (None, Some(NOW), true),
        (Some(NOW - 1_000), Some(NOW), false),
        (Some(NOW - 1_000), Some(NOW), true),
    ]
    .into_iter()
    .enumerate()
    {
        bundle.recordings.push(RecordingSummary {
            name: format!("dongle/20261226-12000{index}.jsonl"),
            first_wall_ms: first,
            last_wall_ms: last,
            omitted_lines: index,
            has_footer: footer,
        });
    }
    let ends = [
        AttemptEnd::Completed,
        AttemptEnd::Cancelled,
        AttemptEnd::Incomplete,
        AttemptEnd::Failed(CalibrationFailure::NoMotion),
        AttemptEnd::Failed(CalibrationFailure::Small),
        AttemptEnd::Failed(CalibrationFailure::Uncorrelated),
        AttemptEnd::Failed(CalibrationFailure::GripSlipped),
        AttemptEnd::Failed(CalibrationFailure::AxisMismatch),
        AttemptEnd::Failed(CalibrationFailure::AxisConflict),
        AttemptEnd::Failed(CalibrationFailure::ScaleOutOfRange),
        AttemptEnd::Failed(CalibrationFailure::SpaceUnavailable),
        AttemptEnd::Failed(CalibrationFailure::SpaceChanged),
        AttemptEnd::Failed(CalibrationFailure::SaveFailed),
    ];
    for (index, end) in ends.into_iter().enumerate() {
        for has_after in [false, true] {
            bundle.attempts.push(AttemptSummary {
                name: format!(
                    "calibration-attempts/20261226-120000-{index}-{}.json",
                    u8::from(has_after)
                ),
                started_ms: NOW + index as i64 * 1_000,
                end,
                has_after,
            });
        }
    }
    for (index, omission) in [
        AttemptOmission::Name,
        AttemptOmission::Age,
        AttemptOmission::Unreadable,
        AttemptOmission::Version,
        AttemptOmission::Privacy,
        AttemptOmission::Count,
        AttemptOmission::Size,
    ]
    .into_iter()
    .enumerate()
    {
        bundle.attempt_omissions.insert(omission, index + 1);
    }
    cases.push(json!({"case": "all-branches", "text": bundle.readme(language)}));
    cases
}

struct Directory(PathBuf);

impl Directory {
    fn new() -> io::Result<Self> {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "openut-lg4-report-config-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn config_outputs(language: Language) -> io::Result<Vec<Value>> {
    let directory = Directory::new()?;
    let mut cases = Vec::new();
    for existing in [false, true] {
        for selected in [None, Some(Path::new("synthetic-hub-logs"))] {
            for steamvr in [false, true] {
                for desktop in [false, true] {
                    let path = directory.0.join("settings.toml");
                    if path.exists() {
                        fs::remove_file(&path)?;
                    }
                    if existing {
                        fs::write(
                            &path,
                            "# synthetic old comment\nlog_dir = 'old-synthetic'\n[unrelated]\nretained = 7\n[notify]\nother = 'preserved'\n",
                        )?;
                    }
                    WatchConfig::save_selections(
                        language,
                        &path,
                        selected,
                        NotifyConfig { steamvr, desktop },
                    )?;
                    cases.push(json!({
                        "existing": existing,
                        "selected": selected.is_some(),
                        "steamvr": steamvr,
                        "desktop": desktop,
                        "text": fs::read_to_string(&path)?,
                    }));
                }
            }
        }
    }
    Ok(cases)
}

#[test]
fn japanese_report_and_config_bytes_match_the_pre_localization_functions() -> io::Result<()> {
    let actual = serde_json::to_vec(
        &json!({"readmes": readmes(Language::Ja), "configs": config_outputs(Language::Ja)?}),
    )?;
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/lg4/report-config-ja.json.gz");
    let mut expected = Vec::new();
    flate2::read::GzDecoder::new(fs::File::open(fixture)?).read_to_end(&mut expected)?;
    assert_eq!(actual, expected, "Japanese report/config bytes changed");
    Ok(())
}

#[test]
fn every_non_japanese_report_and_config_comment_uses_english() -> io::Result<()> {
    let japanese_configs = config_outputs(Language::Ja)?;
    let english_readmes = readmes(Language::En);
    let english_configs = config_outputs(Language::En)?;
    let header = report::header(Language::En, utc_stamp(NOW, true));
    for case in &english_readmes {
        let text = case["text"].as_str().unwrap();
        assert!(text.starts_with(&header));
        assert!(
            !text
                .chars()
                .any(|c| matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}'))
        );
    }
    for (japanese, english) in japanese_configs.iter().zip(&english_configs) {
        let japanese = japanese["text"].as_str().unwrap();
        let english = english["text"].as_str().unwrap();
        assert!(english.starts_with(&format!("{}\n\n", report::config_comment(Language::En))));
        assert_eq!(
            japanese.split_once('\n').unwrap().1,
            english.split_once('\n').unwrap().1
        );
    }
    for language in Language::ALL
        .into_iter()
        .filter(|language| *language != Language::Ja)
    {
        assert_eq!(readmes(language), english_readmes);
        assert_eq!(config_outputs(language)?, english_configs);
    }
    Ok(())
}

#[test]
fn english_report_counts_use_singular_only_for_one() {
    for count in [0, 1, 2] {
        let mut bundle = empty_bundle();
        bundle.omitted_log_lines = count;
        bundle.recordings.push(RecordingSummary {
            name: "dongle/synthetic.jsonl".to_owned(),
            first_wall_ms: None,
            last_wall_ms: None,
            omitted_lines: count,
            has_footer: false,
        });
        bundle
            .attempt_omissions
            .insert(AttemptOmission::Size, count);
        let text = bundle.readme(Language::En);
        let has_line = |expected: &str| text.lines().any(|line| line == expected);
        match count {
            0 => {
                assert!(!has_line(&report::omitted_log_lines_one(Language::En, 0)));
                assert!(!has_line(&report::omitted_log_lines_many(Language::En, 0)));
            }
            1 => assert!(has_line(&report::omitted_log_lines_one(Language::En, 1))),
            _ => assert!(has_line(&report::omitted_log_lines_many(
                Language::En,
                count
            ))),
        }
        let recording_line = if count == 1 {
            report::recording_omitted_one(Language::En, "dongle/synthetic.jsonl", count)
        } else {
            report::recording_omitted_many(Language::En, "dongle/synthetic.jsonl", count)
        };
        let reason = report::omit_size(Language::En);
        let attempt_line = if count == 1 {
            report::attempt_omitted_one(Language::En, count, reason)
        } else {
            report::attempt_omitted_many(Language::En, count, reason)
        };
        assert!(has_line(&recording_line));
        assert!(has_line(&attempt_line));
    }
}
