//! Stable causes that can be rendered independently for the log and the UI.

use std::borrow::Cow;
use std::fmt;

use crate::language::Language;
use crate::text::message_box;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Failure {
    /// An unclassified library or command diagnostic, preserved without normalization.
    Raw(String),
    /// Usage is a command identifier rather than translated prose.
    Usage(String),
    AlreadyRunning,
    NamesRecreated,
    NamesCorruptPreserved,
    NamesUnreadable,
    RemovedTry,
    WindowsRun,
    WindowsAutostart,
    NativeCleanup,
    WindowsFontFolder,
    WindowsFontMissing,
    RuntimeStart,
    RuntimeFinish,
    RuntimeInterrupted,
    RestartTime,
    DongleClose,
    DongleRemoved,
    DongleReadStart,
    DongleReadInterrupted,
    FirmwareList,
    HubProcess,
    DongleConnect,
    HubWatchStart,
    HubRunning,
    PairingClose,
    ConsoleWrite,
    ConsoleQuit,
    ConsoleRestart,
    WatchStart,
    WatchMissingLogs,
    ConfigLocation,
    ConfigSave,
    WatchInputPath,
    WatchOutputPath,
    WatchOwnData,
    WatchQuit,
    DongleMissing,
    DongleAmbiguous,
    DongleBackendUnknown,
    DongleRead {
        code: i32,
    },
    DongleBackend {
        code: i32,
    },
    WindowDisplay {
        reason: String,
    },
    BridgePrepare {
        kind: std::io::ErrorKind,
    },
    ConsoleStop {
        kind: std::io::ErrorKind,
    },
}

impl Failure {
    pub fn message(&self, language: Language) -> Cow<'_, str> {
        match self {
            Self::Raw(line) | Self::Usage(line) => Cow::Borrowed(line),
            Self::AlreadyRunning => message_box::already_running(language).into(),
            Self::NamesRecreated => message_box::names_recreated(language).into(),
            Self::NamesCorruptPreserved => message_box::names_corrupt_preserved(language).into(),
            Self::NamesUnreadable => message_box::names_unreadable(language).into(),
            Self::RemovedTry => message_box::removed_try(language).into(),
            Self::WindowsRun => message_box::windows_run(language).into(),
            Self::WindowsAutostart => message_box::windows_autostart(language).into(),
            Self::NativeCleanup => message_box::native_cleanup(language).into(),
            Self::WindowsFontFolder => message_box::windows_font_folder(language).into(),
            Self::WindowsFontMissing => message_box::windows_font_missing(language).into(),
            Self::RuntimeStart => message_box::runtime_start(language).into(),
            Self::RuntimeFinish => message_box::runtime_finish(language).into(),
            Self::RuntimeInterrupted => message_box::runtime_interrupted(language).into(),
            Self::RestartTime => message_box::restart_time(language).into(),
            Self::DongleClose => message_box::dongle_close(language).into(),
            Self::DongleRemoved => message_box::dongle_removed(language).into(),
            Self::DongleReadStart => message_box::dongle_read_start(language).into(),
            Self::DongleReadInterrupted => message_box::dongle_read_interrupted(language).into(),
            Self::FirmwareList => message_box::firmware_list(language).into(),
            Self::HubProcess => message_box::hub_process(language).into(),
            Self::DongleConnect => message_box::dongle_connect(language).into(),
            Self::HubWatchStart => message_box::hub_watch_start(language).into(),
            Self::HubRunning => message_box::hub_running(language).into(),
            Self::PairingClose => message_box::pairing_close(language).into(),
            Self::ConsoleWrite => message_box::console_write(language).into(),
            Self::ConsoleQuit => message_box::console_quit(language).into(),
            Self::ConsoleRestart => message_box::console_restart(language).into(),
            Self::WatchStart => message_box::watch_start(language).into(),
            Self::WatchMissingLogs => message_box::watch_missing_logs(language).into(),
            Self::ConfigLocation => message_box::config_location(language).into(),
            Self::ConfigSave => message_box::config_save(language).into(),
            Self::WatchInputPath => message_box::watch_input_path(language).into(),
            Self::WatchOutputPath => message_box::watch_output_path(language).into(),
            Self::WatchOwnData => message_box::watch_own_data(language).into(),
            Self::WatchQuit => message_box::watch_quit(language).into(),
            Self::DongleMissing => message_box::dongle_missing(language).into(),
            Self::DongleAmbiguous => message_box::dongle_ambiguous(language).into(),
            Self::DongleBackendUnknown => message_box::dongle_backend_unknown(language).into(),
            Self::DongleRead { code } => message_box::dongle_read(language, code).into(),
            Self::DongleBackend { code } => message_box::dongle_backend(language, code).into(),
            Self::WindowDisplay { reason } => message_box::window_display(language, reason).into(),
            Self::BridgePrepare { kind } => message_box::bridge_prepare(language, kind).into(),
            Self::ConsoleStop { kind } => message_box::console_stop(language, kind).into(),
        }
    }

    /// Keep the historical no-heading policy for the same unclassified line.
    /// This tests presentation only; it never converts raw text into a known cause.
    pub(crate) fn is_already_running(&self) -> bool {
        matches!(self, Self::AlreadyRunning)
            || matches!(self, Self::Raw(line) if line == message_box::already_running(Language::Ja))
    }
}

impl From<String> for Failure {
    fn from(line: String) -> Self {
        Self::Raw(line)
    }
}

impl From<&str> for Failure {
    fn from(line: &str) -> Self {
        Self::Raw(line.to_owned())
    }
}

impl From<&Failure> for Failure {
    fn from(failure: &Failure) -> Self {
        failure.clone()
    }
}

// Error integration uses the same stable Japanese diagnostic. Production log
// and console call sites explicitly pass Language::Ja to message instead.
impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message(Language::Ja))
    }
}
impl std::error::Error for Failure {}

impl From<crate::paths::TrackerNamesLoadNotice> for Failure {
    fn from(notice: crate::paths::TrackerNamesLoadNotice) -> Self {
        use crate::paths::TrackerNamesLoadNotice;
        match notice {
            TrackerNamesLoadNotice::Busy => Self::AlreadyRunning,
            TrackerNamesLoadNotice::Recreated => Self::NamesRecreated,
            TrackerNamesLoadNotice::CorruptPreserved => Self::NamesCorruptPreserved,
            TrackerNamesLoadNotice::ReadUnavailable => Self::NamesUnreadable,
        }
    }
}

#[cfg(windows)]
impl From<openut_dongle::source_windows::OpenError> for Failure {
    fn from(error: openut_dongle::source_windows::OpenError) -> Self {
        use openut_dongle::source_windows::OpenError;
        match error {
            OpenError::Missing => Self::DongleMissing,
            OpenError::Ambiguous => Self::DongleAmbiguous,
            OpenError::Backend(0) => Self::DongleBackendUnknown,
            OpenError::Backend(code) => Self::DongleBackend { code },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::early_error::{self, Context, DesktopState, Scene};

    fn desktop() -> Context {
        Context {
            scene: Scene::Desktop,
            autostart: false,
            desktop: DesktopState::default(),
            restarted: false,
            updated: false,
        }
    }

    #[test]
    fn selected_display_language_does_not_change_the_console_or_log_line() {
        let failure = Failure::NativeCleanup;
        let japanese_log = failure.message(Language::Ja).into_owned();
        let english = early_error::message(Language::En, desktop(), &failure).unwrap();
        let english_reason = message_box::native_cleanup(Language::En);
        assert_eq!(
            english,
            message_box::desktop_exit(Language::En, english_reason)
        );
        assert_eq!(failure.message(Language::Ja), japanese_log);
        assert_eq!(japanese_log, "ウィンドウの処理が途中で終了しました。");
        assert!(
            early_error::message(Language::Ja, desktop(), &failure)
                .unwrap()
                .ends_with(&japanese_log)
        );
    }

    #[test]
    fn unclassified_diagnostics_are_verbatim_in_every_language() {
        let line = "  synthetic library diagnostic: E7\t\u{2060}";
        let raw = Failure::Raw(line.to_owned());
        for language in Language::ALL {
            assert_eq!(raw.message(language).as_bytes(), line.as_bytes());
        }
    }

    #[test]
    fn dongle_read_uses_the_selected_translation_and_keeps_the_japanese_diagnostic() {
        let known = Failure::DongleRead { code: -7 };
        assert!(!Language::En.released());
        assert_eq!(
            known.message(Language::En),
            message_box::dongle_read(Language::En, -7)
        );
        assert_ne!(known.message(Language::En), known.message(Language::Ja));
        assert_eq!(
            known.message(Language::Ja),
            "ドングルの読み取りに失敗しました（エラーコード -7）。"
        );
    }

    #[test]
    fn known_and_raw_busy_lines_keep_the_old_show_suppress_precedence() {
        let known = Failure::AlreadyRunning;
        let raw = Failure::Raw(known.message(Language::Ja).into_owned());
        for opened in [false, true] {
            for restarted in [false, true] {
                for updated in [false, true] {
                    let mut context = desktop();
                    context.desktop.window_opened = opened;
                    context.restarted = restarted;
                    context.updated = updated;
                    assert_eq!(
                        early_error::message(Language::Ja, context, &known),
                        early_error::message(Language::Ja, context, &raw)
                    );
                    if opened || (!restarted && !updated) {
                        assert_eq!(
                            early_error::message(Language::Ja, context, &raw).as_deref(),
                            Some(raw.message(Language::Ja).as_ref())
                        );
                    }
                    context.desktop.end = early_error::DesktopEnd::UserQuit;
                    assert_eq!(early_error::message(Language::Ja, context, &known), None);
                    assert_eq!(early_error::message(Language::Ja, context, &raw), None);
                }
            }
        }
        assert_eq!(
            early_error::message(Language::En, desktop(), &known).as_deref(),
            Some(message_box::already_running(Language::En))
        );
        assert_eq!(
            early_error::message(Language::En, desktop(), &raw).as_deref(),
            Some("OpenUTはすでに起動しています")
        );
    }

    #[test]
    fn tracker_name_notices_keep_their_cause_until_rendering() {
        use crate::paths::TrackerNamesLoadNotice as Notice;
        for notice in [
            Notice::Busy,
            Notice::Recreated,
            Notice::CorruptPreserved,
            Notice::ReadUnavailable,
        ] {
            let failure = Failure::from(notice);
            assert!(!matches!(failure, Failure::Raw(_)));
            for language in Language::ALL {
                assert_eq!(failure.message(language), notice.message(language));
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn dongle_adapter_errors_keep_their_known_cause_and_code() {
        use openut_dongle::source_windows::OpenError;
        for (error, expected) in [
            (OpenError::Missing, Failure::DongleMissing),
            (OpenError::Ambiguous, Failure::DongleAmbiguous),
            (OpenError::Backend(0), Failure::DongleBackendUnknown),
            (OpenError::Backend(-7), Failure::DongleBackend { code: -7 }),
        ] {
            assert_eq!(Failure::from(error), expected);
            assert_eq!(expected.message(Language::Ja), error.to_string());
        }
    }
}
