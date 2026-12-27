//! Prepare fonts and save preferences before changing any visible language.

use std::path::Path;

use eframe::egui::{self, FontDefinitions, Id};
use openut::config::UiLanguage;
use openut::failure::Failure;
use openut::language::{self, DisplayFonts, DisplayLanguage, Language};

use crate::ui::view::settings::{SettingRow, SettingsState};

use super::fonts;

fn load(language: Language) -> Result<(FontDefinitions, DisplayFonts), Failure> {
    let desktop = fonts::load_for(language)?;
    let overlays = DisplayFonts::load(language).ok_or(Failure::WindowsFontMissing)?;
    Ok((desktop, overlays))
}

fn choose_fonts<T, E>(
    requested: Language,
    released: &[Language],
    mut load: impl FnMut(Language) -> Result<T, E>,
) -> Result<(Language, T), E> {
    let first_error = match load(requested) {
        Ok(fonts) => return Ok((requested, fonts)),
        Err(error) => error,
    };
    if requested != Language::En
        && released.contains(&Language::En)
        && let Ok(fonts) = load(Language::En)
    {
        return Ok((Language::En, fonts));
    }
    if requested == Language::Ja {
        return Err(first_error);
    }
    load(Language::Ja).map(|fonts| (Language::Ja, fonts))
}

pub(super) fn start(path: Option<&Path>) -> Result<FontDefinitions, Failure> {
    let (preference, warning) = UiLanguage::read(path);
    let (language, (desktop, overlays)) =
        choose_fonts(preference.resolve_system(), language::released(), load)?;
    language::publish_display(
        DisplayLanguage {
            language,
            preference,
            warning,
        },
        overlays,
    );
    Ok(desktop)
}

#[derive(Clone)]
struct Pending {
    display: DisplayLanguage,
    overlays: DisplayFonts,
}

fn pending_id() -> Id {
    Id::unique("pending-display-language")
}

enum ChangeError {
    Font,
    Save,
}

fn prepare_change<F>(
    prepare: impl FnOnce() -> Result<F, Failure>,
    save: impl FnOnce() -> std::io::Result<()>,
) -> Result<F, ChangeError> {
    let fonts = prepare().map_err(|_| ChangeError::Font)?;
    save().map_err(|_| ChangeError::Save)?;
    Ok(fonts)
}

pub(super) fn select(
    ctx: &egui::Context,
    path: Option<&Path>,
    preference: UiLanguage,
    state: &mut SettingsState,
) {
    let language = preference.resolve_system();
    let previous = language::display_language();
    state.language_font_failed = false;
    state.save_result(SettingRow::Language, true);
    if (previous.language, previous.preference) == (language, preference) {
        return;
    }
    let result = prepare_change(
        || match language::display_fonts() {
            Some((previous, overlays)) if previous == language => Ok((None, overlays)),
            _ => load(language).map(|(desktop, overlays)| (Some(desktop), overlays)),
        },
        || {
            let path = path.ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))?;
            preference.save(path)
        },
    );
    match result {
        Ok((desktop, overlays)) => {
            if let Some(desktop) = desktop {
                ctx.set_fonts(desktop);
            }
            // egui installs the atlas at the start of its next pass. Keep the
            // current frame in the old language and publish at that boundary.
            ctx.data_mut(|data| {
                data.insert_temp(
                    pending_id(),
                    Pending {
                        display: DisplayLanguage {
                            language,
                            preference,
                            warning: None,
                        },
                        overlays,
                    },
                );
            });
        }
        Err(ChangeError::Font) => state.language_font_failed = true,
        Err(ChangeError::Save) => state.save_result(SettingRow::Language, false),
    }
    ctx.request_repaint();
}

pub(super) fn begin_frame(ctx: &egui::Context) {
    if let Some(pending) = ctx.data_mut(|data| {
        let pending = data.get_temp::<Pending>(pending_id());
        data.remove::<Pending>(pending_id());
        pending
    }) {
        language::publish_display(pending.display, pending.overlays);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn startup_font_failure_uses_released_english_then_japanese() {
        let mut attempts = Vec::new();
        let mut try_font = |language| {
            attempts.push(language);
            if language == Language::Ja {
                Ok(())
            } else {
                Err("missing")
            }
        };
        assert_eq!(
            choose_fonts(Language::Ko, &[Language::Ja, Language::En], &mut try_font),
            Ok((Language::Ja, ()))
        );
        assert_eq!(attempts, [Language::Ko, Language::En, Language::Ja]);
        attempts.clear();
        let chosen = choose_fonts(Language::Ko, &[Language::Ja], |language| {
            attempts.push(language);
            (language == Language::Ja).then_some(()).ok_or("missing")
        });
        assert_eq!(chosen, Ok((Language::Ja, ())));
        assert_eq!(attempts, [Language::Ko, Language::Ja]);
        assert_eq!(
            choose_fonts::<(), _>(Language::En, &[Language::Ja, Language::En], |_| Err(
                "missing"
            )),
            Err("missing")
        );
    }

    #[test]
    fn preflight_runs_before_save_and_failure_leaves_display_untouched() {
        let steps = RefCell::new(Vec::new());
        let prepare = || {
            steps.borrow_mut().push("fonts");
            Ok("prepared fonts")
        };
        assert!(matches!(
            prepare_change::<()>(
                || Err(Failure::WindowsFontMissing),
                || panic!("must not save")
            ),
            Err(ChangeError::Font)
        ));
        assert!(matches!(
            prepare_change(prepare, || {
                steps.borrow_mut().push("save");
                Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
            }),
            Err(ChangeError::Save)
        ));
        assert_eq!(*steps.borrow(), ["fonts", "save"]);
        assert!(matches!(
            prepare_change(prepare, || Ok(())),
            Ok("prepared fonts")
        ));
    }
}
