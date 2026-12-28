//! Keep the installer overrides in sync with the approved catalog (LG-7).

use std::collections::BTreeMap;
use std::path::Path;

use openut_text::{Catalog, TEXT_DIR};

const SCRIPT: &str = include_str!("../../../installer/openut.iss");
const OVERRIDES: [(&str, &str, &str); 10] = [
    ("Messages", "SelectTasksLabel2", "select_tasks"),
    (
        "CustomMessages",
        "PrepareOpenUtRunning",
        "prepare_openut_running",
    ),
    (
        "CustomMessages",
        "PrepareSteamVrRunning",
        "prepare_steamvr_running",
    ),
    (
        "CustomMessages",
        "UninstallOpenUtRunning",
        "uninstall_openut_running",
    ),
    (
        "CustomMessages",
        "UninstallSteamVrRunning",
        "uninstall_steamvr_running",
    ),
    ("CustomMessages", "UninstallUnknown", "uninstall_unknown"),
    ("CustomMessages", "UnregisterFailed", "unregister_failed"),
    ("CustomMessages", "RestoreHubFailed", "restore_hub_failed"),
    ("CustomMessages", "CleanupUnknown", "cleanup_unknown"),
    ("CustomMessages", "LaunchOpenUt", "launch_openut"),
];

fn section(name: &str) -> impl Iterator<Item = &'static str> {
    let header = format!("[{name}]");
    SCRIPT
        .lines()
        .skip_while(move |line| line.trim() != header)
        .skip(1)
        .map(str::trim_start)
        .take_while(|line| !line.starts_with('['))
        .filter(|line| !line.is_empty() && !line.starts_with(';'))
}

fn catalog() -> Catalog {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    Catalog::read(&root.join(TEXT_DIR)).expect("read compiled text catalog")
}

#[test]
fn installer_uses_exactly_the_released_languages_and_the_official_message_files() {
    let catalog = catalog();
    let mut expected = Vec::new();
    for lang in catalog.languages.iter().filter(|lang| lang.released) {
        let file = match lang.tag.as_str() {
            "ja" => r"Languages\Japanese.isl",
            "en" => "Default.isl",
            "zh-Hans" => r"Languages\ChineseSimplified.isl",
            "zh-Hant" => r"Languages\ChineseTraditional.isl",
            "ko" => r"Languages\Korean.isl",
            tag => panic!("no official Inno Setup messages file selected for {tag}"),
        };
        if lang.tag == "ja" {
            assert_eq!(
                lang.installer, "japanese",
                "preserve the installed language ID"
            );
        }
        let row = format!(
            "Name: \"{}\"; MessagesFile: \"compiler:{file}\"",
            lang.installer
        );
        // Inno uses the first language when there is no Windows language match.
        if lang.tag == "en" {
            expected.insert(0, row);
        } else {
            expected.push(row);
        }
    }
    assert_eq!(section("Languages").collect::<Vec<_>>(), expected);
}

#[test]
fn released_installer_messages_and_guide_paths_match_the_catalog() {
    let catalog = catalog();
    let installer = catalog
        .files
        .iter()
        .find(|file| file.name == "installer")
        .expect("installer.toml in the checked text catalog");
    assert_eq!(
        installer.items.len(),
        OVERRIDES.len(),
        "map every installer text"
    );
    let mut expected = BTreeMap::new();
    for lang in catalog.languages.iter().filter(|lang| lang.released) {
        for (name, key, item) in OVERRIDES {
            let item = installer
                .items
                .iter()
                .find(|candidate| candidate.name == item)
                .unwrap_or_else(|| panic!("missing installer.toml item {item}"));
            let value = item
                .texts
                .get(&lang.tag)
                .unwrap_or_else(|| panic!("missing {} text for {}", lang.tag, item.name));
            if key == "SelectTasksLabel2" {
                assert_eq!(
                    value.matches("[name]").count(),
                    1,
                    "preserve the Inno placeholder"
                );
            }
            assert!(
                expected
                    .insert((name, format!("{}.{key}", lang.installer)), value.as_str())
                    .is_none()
            );
        }
        // A guide directory is metadata, not translatable wording.
        assert!(
            expected
                .insert(
                    (
                        "CustomMessages",
                        format!("{}.UpdateGuideDir", lang.installer)
                    ),
                    lang.guide.as_str()
                )
                .is_none()
        );
    }
    let mut actual = BTreeMap::new();
    for name in ["Messages", "CustomMessages"] {
        for line in section(name) {
            let (key, value) = line.split_once('=').expect("Inno message key and value");
            assert!(
                actual.insert((name, key.to_owned()), value).is_none(),
                "duplicate {name} key {key}"
            );
        }
    }
    assert_eq!(actual, expected);
}
