//! Process-wide display language. Text functions still take an explicit language.

use crate::config::{UiLanguage, UiLanguageWarning};

include!(concat!(env!("OUT_DIR"), "/language.rs"));

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DisplayLanguage {
    pub language: Language,
    pub preference: UiLanguage,
    pub warning: Option<UiLanguageWarning>,
}

impl Default for DisplayLanguage {
    fn default() -> Self {
        DEFAULT
    }
}

impl DisplayLanguage {
    pub fn log_line(self) -> String {
        let mode = match self.preference {
            UiLanguage::Auto => "自動",
            UiLanguage::Manual(_) => "手動",
        };
        let warning = self
            .warning
            .map(|warning| format!("　{}", warning.message()))
            .unwrap_or_default();
        format!("表示言語　{}（{mode}）{warning}", self.language.tag())
    }
}

const DEFAULT: DisplayLanguage = DisplayLanguage {
    language: Language::Ja,
    preference: UiLanguage::Auto,
    warning: None,
};

/// Publishes the display language and its matching resources together.
#[cfg(any(windows, test))]
pub(crate) struct DisplayState<F>(std::sync::RwLock<Option<(DisplayLanguage, F)>>);

#[cfg(any(windows, test))]
impl<F> DisplayState<F> {
    pub(crate) const fn new() -> Self {
        Self(std::sync::RwLock::new(None))
    }

    pub(crate) fn publish(&self, display: DisplayLanguage, fonts: F) {
        let mut active = self.0.write().unwrap_or_else(|error| error.into_inner());
        *active = Some((display, fonts));
    }

    pub(crate) fn language(&self) -> DisplayLanguage {
        let active = self.0.read().unwrap_or_else(|error| error.into_inner());
        active.as_ref().map_or(DEFAULT, |(display, _)| *display)
    }

    pub(crate) fn fonts(&self) -> Option<(Language, F)>
    where
        F: Clone,
    {
        let active = self.0.read().unwrap_or_else(|error| error.into_inner());
        active
            .as_ref()
            .map(|(display, fonts)| (display.language, fonts.clone()))
    }
}

#[cfg(windows)]
mod display {
    use super::{DisplayLanguage, DisplayState, Language};
    use crate::notify::steamvr::NoticeFont;
    use crate::steamvr::board::DashboardFont;
    use std::sync::Arc;

    /// Both overlay fonts belong to one language and are loaded off the pose
    /// worker before publishing a change. Readers can finish an in-flight draw.
    #[derive(Clone)]
    pub struct DisplayFonts {
        pub(crate) board: Arc<DashboardFont>,
        pub(crate) notice: Arc<NoticeFont>,
    }

    impl DisplayFonts {
        pub fn load(language: Language) -> Option<Self> {
            Some(Self {
                board: Arc::new(crate::steamvr::board::load_font(language)?),
                notice: Arc::new(crate::notify::steamvr::load_font(language)?),
            })
        }
    }

    static ACTIVE: DisplayState<DisplayFonts> = DisplayState::new();

    pub fn display_language() -> DisplayLanguage {
        ACTIVE.language()
    }

    pub fn publish_display(display: DisplayLanguage, fonts: DisplayFonts) {
        ACTIVE.publish(display, fonts);
    }

    pub fn display_fonts() -> Option<(Language, DisplayFonts)> {
        ACTIVE.fonts()
    }
}

#[cfg(windows)]
pub use display::{DisplayFonts, display_fonts, display_language, publish_display};

#[cfg(not(windows))]
pub const fn display_language() -> DisplayLanguage {
    DEFAULT
}

/// Snapshot at the start of a frame or notice. Logs and the console use Japanese.
pub fn current() -> Language {
    display_language().language
}

pub fn released() -> &'static [Language] {
    // The generated order is also the order of the choices in settings.
    static RELEASED: std::sync::OnceLock<Vec<Language>> = std::sync::OnceLock::new();
    RELEASED.get_or_init(|| {
        Language::ALL
            .into_iter()
            .filter(|lang| lang.released())
            .collect()
    })
}
