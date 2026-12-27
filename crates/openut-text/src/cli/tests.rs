use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use super::*;

const LANGUAGES: &str = r#"
[ja]
released = true
name = "日本語"
guide = "docs/guide"
installer = "japanese"

[en]
released = true
name = "English"
guide = "docs/guide/en"
installer = "english"

[ko]
released = false
name = "한국어"
guide = "docs/guide/en"
installer = "korean"
"#;

const SCREEN: &str = r#"
[start]
place = "左のボタン"
when = "押すと、始まる"
ja = "始める"
en = "Start"

[later]
place = "右のボタン"
when = "まだ訳していない"
ja = "あとで"
en = "Later"

[wait]
place = "中央の文"
when = "待っているあいだ"
args = ["count"]
ja = "あと|{count}台です。\nお待ちください"
en = "{count} left.\nPlease wait"
ko = "{count} 남음"
"#;

/// A repository in the temporary folder, removed at the end of the test.
struct Repository(PathBuf);

impl Repository {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let root = std::env::temp_dir().join(format!(
            "openut-text-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let repository = Self(root);
        for folder in [TEXT_DIR, "src", "crates/openut-text/src"] {
            fs::create_dir_all(repository.0.join(folder)).unwrap();
        }
        repository.write("languages.toml", LANGUAGES);
        repository.write("screen.toml", SCREEN);
        repository.write_voice_manifest(false);
        repository.write_page(&format!("{}/lock.toml", voice::VOICE_DIR), "");
        repository
    }

    fn write(&self, name: &str, text: &str) {
        fs::write(self.0.join(TEXT_DIR).join(name), text).unwrap();
    }

    fn write_page(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn write_voice_manifest(&self, ready: bool) {
        use std::fmt::Write as _;

        let mut manifest = if ready {
            "[_voice]\nready = [\"ja\"]\n".to_owned()
        } else {
            "[_voice]\nready = []\n".to_owned()
        };
        for line in voice::LINE_IDS {
            let screen = if *line == "identify" {
                "[\"screen.start\"]"
            } else {
                "[]"
            };
            write!(
                manifest,
                "\n[{line}]\nwhen = \"when\"\nmeaning = \"meaning\"\nscreen = {screen}\nmax_s = 1\n"
            )
            .unwrap();
            if ready {
                manifest.push_str("ja = \"試験用の文\"\n");
            }
        }
        self.write_page(&format!("{}/script.toml", voice::VOICE_DIR), &manifest);
    }

    fn lock(&self) -> Option<String> {
        fs::read_to_string(self.0.join(TEXT_DIR).join(LOCK)).ok()
    }

    fn run(&self, args: &str) -> Result<String, String> {
        let args: Vec<_> = args.split_whitespace().map(str::to_owned).collect();
        run(&args, &self.0)
    }
}

impl Drop for Repository {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn unrecorded_voice_assets_fail_check_and_explicit_accept_changes_the_screen_record() {
    let repository = Repository::new();
    repository
        .run("accept --language en screen.start screen.later screen.wait")
        .unwrap();
    repository.run("check").unwrap();
    // With an empty ready list the generator has no WAV references or files.
    let output = repository.0.join("out");
    fs::create_dir(&output).unwrap();
    let catalog = Catalog::read(&repository.0.join(TEXT_DIR)).unwrap();
    let dir = repository.0.join(voice::VOICE_DIR);
    crate::write_voice(&output, &catalog, &voice::check(&dir, &catalog).unwrap()).unwrap();
    assert_eq!(fs::read_dir(&output).unwrap().count(), 1);
    assert!(
        !fs::read_to_string(output.join("voice.rs"))
            .unwrap()
            .contains("include_bytes!")
    );

    repository.write_voice_manifest(true);
    let language_dir = dir.join("ja");
    fs::create_dir(&language_dir).unwrap();
    let wav = test_pcm();
    for line in voice::LINE_IDS {
        fs::write(language_dir.join(format!("{line}.wav")), &wav).unwrap();
    }
    assert!(repository.run("check").unwrap_err().contains("ja"));
    let reference_digest = "a".repeat(64);
    let record = format!(
        "voice record --language ja --model test-model --revision test-revision --reference {reference_digest}"
    );
    repository.run(&record).unwrap();
    repository.run("check").unwrap();

    // Compile sees the validated bytes and the duration from the sample frames.
    crate::write_voice(&output, &catalog, &voice::check(&dir, &catalog).unwrap()).unwrap();
    let generated = fs::read_to_string(output.join("voice.rs")).unwrap();
    assert!(generated.contains("include_bytes!(\"voice-ja-identify.wav\"), duration_ms: 25"));
    assert_eq!(fs::read(output.join("voice-ja-identify.wav")).unwrap(), wav);

    let lock = dir.join("lock.toml");
    let before = fs::read(&lock).unwrap();
    repository.write("screen.toml", &SCREEN.replace("始める", "開始"));
    repository.run("accept --language en screen.start").unwrap();
    assert!(repository.run("check").unwrap_err().contains("identify"));
    assert!(repository.run("voice accept --language ja").is_err());
    assert_eq!(fs::read(&lock).unwrap(), before);
    repository
        .run("voice accept --language ja identify")
        .unwrap();
    assert_ne!(fs::read(&lock).unwrap(), before);
    repository.run("check").unwrap();
}

fn test_pcm() -> Vec<u8> {
    // 600 frames of low-amplitude synthetic PCM: 25 ms at 24 kHz, no audio file in the repo.
    let bytes = 1200_u32;
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + bytes).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16_u32.to_le_bytes());
    wav.extend(1_u16.to_le_bytes());
    wav.extend(1_u16.to_le_bytes());
    wav.extend(24_000_u32.to_le_bytes());
    wav.extend(48_000_u32.to_le_bytes());
    wav.extend(2_u16.to_le_bytes());
    wav.extend(16_u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(bytes.to_le_bytes());
    for _ in 0..600 {
        wav.extend(1000_i16.to_le_bytes());
    }
    wav
}

#[test]
fn guide_lists_only_translations_of_changed_japanese_pages() {
    let repository = Repository::new();
    const SETUP: &str = "<!-- source: docs/guide/setup.md sha256:e7b2aae2805b -->";
    repository.write_page("docs/guide/setup.md", "# 設定\n");
    repository.write_page("docs/guide/en/setup.md", &format!("{SETUP}\n# Setup\n"));
    repository.write_page("docs/guide/ko/setup.md", &format!("{SETUP}\r\n# 설정\r\n"));
    repository.write_page("docs/guide/en/other.md", &format!("# Other\n{SETUP}\n"));
    repository.write_page("docs/guide/en/setup.txt", SETUP);
    repository.write_page("README.md", "# はじめに\n");
    repository.write_page(
        "docs/guide/en/README.md",
        "<!-- source: README.md sha256:228a6c60bf75 -->\n# Introduction\n",
    );
    repository.write_page("docs/guide/daily-use.md", "# 本文\r\n");
    repository.write_page(
        "docs/guide/en/daily-use.md",
        "<!-- source: docs/guide/daily-use.md sha256:00d04a9b667c -->\n# Daily use\n",
    );
    assert_eq!(repository.run("guide").unwrap(), "");

    repository.write_page("docs/guide/setup.md", "# 新しい設定\n");
    assert_eq!(
        repository.run("guide").unwrap(),
        "docs/guide/en/setup.md\ndocs/guide/ko/setup.md\n"
    );
}

#[test]
fn accept_writes_nothing_until_every_named_item_is_right() {
    let repository = Repository::new();
    for args in [
        "accept --language en",
        "accept --language en screen.missing",
        "accept --language en screen.start screen.missing",
        "accept --language en start",
        "accept --language ko screen.start",
        "accept --language ja screen.start",
        "accept --language fr screen.start",
        "accept screen.start",
    ] {
        repository.run(args).unwrap_err();
        assert_eq!(repository.lock(), None, "{args}");
    }
}

#[test]
fn a_changed_japanese_text_fails_until_its_translation_is_accepted() {
    let repository = Repository::new();
    assert!(repository.run("check").unwrap_err().contains("[start] en"));
    repository
        .run("accept --language en screen.start screen.later screen.wait")
        .unwrap();
    repository.run("check").unwrap();
    let before = repository.lock().unwrap();

    repository.write("screen.toml", &SCREEN.replace("始める", "開始"));
    let error = repository.run("check").unwrap_err();
    assert!(error.contains("screen.toml [start] en"), "{error}");
    assert_eq!(error.lines().count(), 1, "{error}");
    assert!(repository.run("accept --language en").is_err());
    assert_eq!(repository.lock().unwrap(), before);

    repository.run("accept --language en screen.start").unwrap();
    repository.run("check").unwrap();
    // Only the accepted item changes, in a stable order.
    let after = repository.lock().unwrap();
    let changed: Vec<_> = before
        .lines()
        .zip(after.lines())
        .filter(|(before, after)| before != after)
        .collect();
    assert_eq!(changed.len(), 1);
    assert!(changed[0].1.starts_with("start = "));

    // A removed item leaves the record with the next accepted one.
    let removed = SCREEN
        .replace("始める", "開始")
        .replace("[later]", "[later_on]");
    repository.write("screen.toml", &removed);
    repository
        .run("accept --language en screen.later_on")
        .unwrap();
    let lock = repository.lock().unwrap();
    assert!(lock.contains("\nlater_on = ") && !lock.contains("\nlater = "));
    repository.run("check").unwrap();
}

#[test]
fn the_blind_table_shows_only_numbers_places_and_translations() {
    let repository = Repository::new();
    let blind = repository.run("table --language en --blind").unwrap();
    assert_eq!(
        blind,
        "| 番号 | 場所 | 訳文 |\n\
         |---|---|---|\n\
         | 1 | 左のボタン | Start |\n\
         | 2 | 右のボタン | Later |\n\
         | 3 | 中央の文 | {count} left.<br>Please wait |\n"
    );
    for original in [
        "始める",
        "あとで",
        "お待ち",
        "start",
        "later",
        "wait]",
        "押すと",
        "まだ",
        "あいだ",
        "screen",
    ] {
        assert!(!blind.contains(original), "{original}");
    }
    assert_eq!(
        repository.run("table --language en").unwrap(),
        "| 番号 | 項目 | 出るとき | 日本語 | 訳文 |\n\
         |---|---|---|---|---|\n\
         | 1 | screen.start | 押すと、始まる | 始める | Start |\n\
         | 2 | screen.later | まだ訳していない | あとで | Later |\n\
         | 3 | screen.wait | 待っているあいだ | あと\\|{count}台です。<br>お待ちください | {count} left.<br>Please wait |\n"
    );
}

#[test]
fn both_tables_keep_the_numbers_when_translations_are_missing() {
    let repository = Repository::new();
    // Nobody translates this file into Korean, and it comes before the others.
    repository.write(
        "report.toml",
        "[_file]\nlanguages = [\"ja\", \"en\"]\n[title]\nplace = \"頭\"\nwhen = \"いつも\"\nja = \"報告\"\nen = \"Report\"\n",
    );
    let blind = repository.run("table --language ko --blind").unwrap();
    assert_eq!(blind.lines().skip(2).count(), 1);
    assert!(blind.contains("| 4 | 中央の文 | {count} 남음 |"));
    let table = repository.run("table --language ko").unwrap();
    assert!(table.contains("| 2 | screen.start | 押すと、始まる | 始める | （訳なし） |"));
    assert!(!table.contains("report.title"));
    assert!(table.contains("| 4 | screen.wait |"));
    for language in ["ja", "fr"] {
        assert!(
            repository
                .run(&format!("table --language {language}"))
                .is_err()
        );
    }
}

#[test]
fn check_lists_the_items_that_no_code_shows_and_still_succeeds() {
    let repository = Repository::new();
    repository
        .run("accept --language en screen.start screen.later screen.wait")
        .unwrap();
    fs::write(
        repository.0.join("src/window.rs"),
        "fn draw() { text::screen::start(language); screen::waiting(); other::later(); }",
    )
    .unwrap();
    // Names in the tests of this crate are not uses.
    fs::write(
        repository.0.join("crates/openut-text/src/tests.rs"),
        "screen::later()",
    )
    .unwrap();
    assert_eq!(
        repository.run("check").unwrap(),
        "問題は見つかりませんでした。\n使っていない項目:\n  screen.later\n  screen.wait\n"
    );
}

#[test]
fn unknown_commands_show_the_usage() {
    let repository = Repository::new();
    for args in ["", "check now", "table", "table --blind", "write"] {
        assert_eq!(repository.run(args).unwrap_err(), USAGE);
    }
}
