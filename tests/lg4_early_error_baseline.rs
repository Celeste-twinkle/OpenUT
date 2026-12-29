use std::io::{self, Read};

use openut::early_error::{self, Context, DesktopEnd, DesktopState, Scene};
use openut::failure::Failure as AppFailure;
use openut::language::Language;
use openut::restart::{self, Failure};
use serde_json::{Value, json};

fn old_outputs() -> Value {
    let cleanup = early_error::native_cleanup_with(Err("synthetic private native detail"), |_| {})
        .unwrap_err()
        .message(Language::Ja)
        .into_owned();
    let causes = [
        ("raw", "synthetic library error: 7".to_owned()),
        ("config", "設定を読み込めませんでした。".to_owned()),
        (
            "busy",
            openut::paths::TrackerNamesLoadNotice::Busy
                .message(Language::Ja)
                .to_owned(),
        ),
        ("cleanup", cleanup),
        (
            "usage",
            "openut [--autostart] [--record] [--config FILE] | openut --log-watch\nopenut --help"
                .to_owned(),
        ),
        (
            "removed_try",
            "--tryはなくなりました。\n引数を付けずに起動してください".to_owned(),
        ),
    ];
    let mut messages = Vec::new();
    for scene in [
        Scene::Arguments,
        Scene::RemovedTry,
        Scene::Desktop,
        Scene::Subcommand,
    ] {
        for autostart in [false, true] {
            for window_opened in [false, true] {
                for restarted in [false, true] {
                    for updated in [false, true] {
                        for end in [
                            DesktopEnd::RuntimeFinished,
                            DesktopEnd::UserQuit,
                            DesktopEnd::Restart,
                            DesktopEnd::Update,
                        ] {
                            let context = Context {
                                scene,
                                autostart,
                                desktop: DesktopState { window_opened, end },
                                restarted,
                                updated,
                            };
                            for (cause, line) in &causes {
                                messages.push(json!({
                                    "scene": format!("{scene:?}"),
                                    "autostart": autostart,
                                    "window_opened": window_opened,
                                    "restarted": restarted,
                                    "updated": updated,
                                    "end": format!("{end:?}"),
                                    "cause": cause,
                                    "console": line,
                                    "message": early_error::message(Language::Ja, context, &if *cause == "busy" { AppFailure::AlreadyRunning } else if *cause == "cleanup" { AppFailure::NativeCleanup } else if *cause == "removed_try" { AppFailure::RemovedTry } else { AppFailure::Raw(line.to_owned()) }),
                                }));
                            }
                        }
                    }
                }
            }
        }
    }
    let mut failures = vec![("close_timeout".to_owned(), Failure::CloseTimedOut)];
    for (kind_name, kind) in [
        ("not_found", io::ErrorKind::NotFound),
        ("permission", io::ErrorKind::PermissionDenied),
        ("other", io::ErrorKind::Other),
        ("interrupted", io::ErrorKind::Interrupted),
    ] {
        for code in [None, Some(7), Some(-7)] {
            failures.push((
                format!("spawn_{kind_name}_{code:?}"),
                Failure::Spawn { kind, code },
            ));
            failures.push((
                format!("wait_{kind_name}_{code:?}"),
                Failure::Wait { kind, code },
            ));
        }
    }
    let failures: Vec<_> = failures
        .into_iter()
        .map(|(name, failure)| {
            json!({
                "name": name,
                "restart": failure.message(Language::Ja),
                "update": restart::update::start_failure_message(Language::Ja, failure),
            })
        })
        .collect();
    let relaunch: Vec<_> = causes
        .iter()
        .map(|(name, line)| {
            json!({
                "name": name,
                "restart": restart::early_error_message(Language::Ja, line),
                "update": restart::update::early_error_message(Language::Ja, line),
            })
        })
        .collect();
    json!({ "messages": messages, "failures": failures, "relaunch": relaunch })
}

#[test]
fn japanese_message_box_bytes_match_the_pre_localization_functions() {
    let mut expected = Vec::new();
    flate2::read::GzDecoder::new(
        include_bytes!("fixtures/localization/early-error-ja.json.gz").as_slice(),
    )
    .read_to_end(&mut expected)
    .unwrap();
    // The captured Japanese messages include the package version. Keep the
    // original capture and substitute only that version in the expected title.
    let expected = String::from_utf8(expected).unwrap().replace(
        "OpenUT 0.2.0を起動できませんでした",
        concat!(
            "OpenUT ",
            env!("CARGO_PKG_VERSION"),
            "を起動できませんでした"
        ),
    );
    let actual = serde_json::to_vec_pretty(&old_outputs()).unwrap();
    assert_eq!(actual.as_slice(), expected.as_bytes());
}
