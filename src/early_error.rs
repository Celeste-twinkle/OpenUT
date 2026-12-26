//! Visible failures for desktop launches, independent of the native dialog and exit.

use crate::failure::Failure;
use crate::language::Language;
use crate::text::message_box;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DesktopEnd {
    #[default]
    RuntimeFinished,
    UserQuit,
    Restart,
    Update,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DesktopState {
    pub window_opened: bool,
    pub end: DesktopEnd,
}

pub struct DesktopOutcome {
    pub result: Result<i32, Failure>,
    pub state: DesktopState,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Scene {
    Arguments,
    RemovedTry,
    Desktop,
    Subcommand,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Context {
    pub scene: Scene,
    pub autostart: bool,
    pub desktop: DesktopState,
    pub restarted: bool,
    pub updated: bool,
}

/// Apply release.md 1.9 in one place. A current explicit exit choice belongs to
/// its existing close/restart/update notification, even in a relaunched process.
pub fn message(language: Language, context: Context, failure: &Failure) -> Option<String> {
    if context.desktop.end != DesktopEnd::RuntimeFinished {
        return None;
    }
    let reason = failure.message(language);
    if !context.desktop.window_opened {
        if context.updated {
            return Some(crate::restart::update::early_error_message(
                language, &reason,
            ));
        }
        if context.restarted {
            return Some(crate::restart::early_error_message(language, &reason));
        }
    }
    match context.scene {
        Scene::RemovedTry => Some(reason.into_owned()),
        Scene::Arguments => Some(message_box::arguments(language, reason)),
        Scene::Desktop if failure.is_already_running() => Some(reason.into_owned()),
        Scene::Desktop => Some(message_box::desktop_exit(language, reason)),
        Scene::Subcommand => None,
    }
}

/// Native dialogs are synchronous. Keep the exit behind their return boundary;
/// tests supply a fake exit instead of terminating the test process.
pub fn finish_with<T>(
    language: Language,
    context: Context,
    failure: &Failure,
    mut show: impl FnMut(&str),
    exit: impl FnOnce() -> T,
) -> T {
    if let Some(message) = message(language, context, failure) {
        show(&message);
    }
    exit()
}

/// Native cleanup errors are fixed text. Never forward OS error details to the
/// application log, including after a user choice suppresses the dialog.
pub fn native_cleanup_with<E>(
    result: Result<(), E>,
    record: impl FnOnce(&str),
) -> Result<(), Failure> {
    result.map_err(|_| {
        let failure = Failure::NativeCleanup;
        record(&failure.message(Language::Ja));
        failure
    })
}

#[cfg(windows)]
pub fn native_cleanup<E>(result: Result<(), E>) -> Result<(), Failure> {
    native_cleanup_with(result, |line| {
        crate::run::AppLog::open().write(format_args!("{line}"))
    })
}

#[cfg(windows)]
pub fn show(message: &str) {
    crate::restart::show_dialog(message);
}

#[cfg(test)]
mod tests;
