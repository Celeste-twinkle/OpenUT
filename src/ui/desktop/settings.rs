//! Settings shared by the existing tracking windows; no watcher worker is started.

use std::path::{Path, PathBuf};

use eframe::egui;
use openut::autostart::{AutostartSettings, DesktopLaunch};
use openut::config::{NotifyConfig, WatchConfig};
use openut::language::Language;
use openut::paths::AppPaths;
use openut::run::battery_notice::NotifyControl;
use openut::run::estimate_io::EstimateControl;
use openut::run::frequency::{FrequencySettings, FrequencySnapshot};
use openut::run::setup_io::SetupVoiceControl;

use super::{release::ReleaseDesktop, render};
use crate::ui::release::{Busy, ReleaseState};
use crate::ui::view::settings::{self, FrequencyView, SettingRow, SettingsState};

pub(super) struct SettingsWindow {
    open: bool,
    state: SettingsState,
    config: Option<PathBuf>,
    notify: NotifyConfig,
    notify_control: NotifyControl,
    setup_voice: SetupVoiceControl,
    autostart: AutostartSettings,
    frequency: FrequencySettings,
    estimate: EstimateControl,
    snapshot: FrequencySnapshot,
    previous_openings: Option<u32>,
    version: String,
    release: ReleaseDesktop,
    features: openut_command::FeatureSet,
    steamvr_connected: Option<bool>,
}

impl SettingsWindow {
    pub(super) fn new(
        config: Option<&Path>,
        frequency: FrequencySettings,
        estimate: EstimateControl,
        notify_control: NotifyControl,
        setup_voice: SetupVoiceControl,
        launch: DesktopLaunch,
        features: openut_command::FeatureSet,
    ) -> Self {
        let config = AppPaths::resolve(config, None).config;
        let (watch, _) = WatchConfig::read(config.as_deref());
        let snapshot = frequency.snapshot();
        let preferences = openut::config::ReleaseSettings::read(config.as_deref());
        let mut release_state = ReleaseState::new(
            true,
            openut::build_info::current().kind == openut::build_info::BuildKind::Development,
            preferences,
        );
        release_state.installed = openut::installer_io::is_installed();
        if openut::restart::update::is_updated() {
            release_state.cards.updated_version = Some(openut::VERSION.to_owned());
        }
        let release = ReleaseDesktop::new(config.clone(), true, &release_state);
        let state = SettingsState {
            release: release_state,
            ..SettingsState::default()
        };
        Self {
            open: false,
            state,
            config,
            notify: watch.notify,
            notify_control,
            setup_voice,
            autostart: AutostartSettings::start(launch),
            frequency,
            estimate,
            snapshot,
            previous_openings: None,
            version: settings::version_text(openut::build_info::current()),
            release,
            features,
            steamvr_connected: None,
        }
    }

    pub(super) fn observe_openings(&mut self, openings: u32) {
        if self.previous_openings != Some(openings) {
            self.state.hidden();
            self.previous_openings = Some(openings);
        }
    }

    pub(super) fn poll_changed(&mut self) -> bool {
        let next = self.frequency.snapshot();
        let changed = self.snapshot != next;
        let release_changed = self.release.poll(&mut self.state.release);
        self.snapshot = next;
        changed || release_changed
    }

    pub(super) fn open(&mut self) {
        self.autostart.refresh();
        self.notify = WatchConfig::read(self.config.as_deref()).0.notify;
        // The running loop follows the switches this screen shows.
        self.notify_control.set(self.notify);
        self.poll_changed();
        self.open = true;
    }

    pub(super) fn close(&mut self) {
        self.open = false;
        self.state.closed();
    }

    pub(super) fn observe_display(&mut self, display: &openut_core::display::DisplayModel) {
        self.release.observe_display(display);
    }

    pub(super) fn merge_known_values(&mut self, values: &openut::report::KnownValues) {
        self.release.merge_known_values(values);
    }

    pub(super) fn set_busy(&mut self, busy: Busy) {
        self.release.set_busy(busy);
    }

    pub(super) fn take_ready_update(&mut self) -> Option<openut::update::install_io::ReadyUpdate> {
        self.release.take_ready_update()
    }

    pub(super) fn open_version(&mut self) {
        self.open();
        self.state.change_page(settings::SettingsPage::Version);
    }

    pub(super) fn publish_frame(&mut self, context: &egui::Context, modal: bool) {
        let modal = modal || self.state.release.hub_question.visible;
        super::frame::release_banner(context, self.state.release.banner(), modal);
        if super::frame::take_release_open(context) && !modal {
            self.open_version();
        }
    }

    pub(super) fn observe_steamvr_connection(&mut self, connected: Option<bool>) -> bool {
        self.steamvr_connected = connected;
        self.state.release.cards.observe_connection(connected)
    }

    pub(super) fn cards(&mut self, language: Language) -> Vec<crate::ui::release::Card> {
        let now = self.release.elapsed();
        self.state
            .release
            .cards
            .visible(language, now, self.steamvr_connected)
    }

    pub(super) fn defer_hub(&mut self) {
        self.state.release.hub_question.defer();
    }

    pub(super) fn hub_dialog(
        &mut self,
        ui: &mut egui::Ui,
        language: Language,
        another_modal: bool,
    ) -> bool {
        if !another_modal && self.state.release.hub_question.needs_recheck() {
            let should_ask = self.release.should_ask_hub();
            self.state.release.hub_question.rechecked(should_ask);
        }
        self.state
            .release
            .hub_question
            .show_when_available(true, another_modal);
        if !self.state.release.hub_question.visible || another_modal {
            return false;
        }
        if let Some(choice) =
            super::render::release::hub_question(ui, language, &self.state.release.hub_question)
            && self.state.release.hub_question.choose(choice)
        {
            match choice {
                crate::ui::release::HubChoice::Later => {}
                crate::ui::release::HubChoice::NeverAsk => {
                    self.release.never_ask(&mut self.state.release)
                }
                crate::ui::release::HubChoice::Disable => self.release.action(
                    language,
                    crate::ui::release::Action::DisableHub,
                    &mut self.state,
                ),
            }
        }
        true
    }

    pub(super) fn modal_visible(&self) -> bool {
        self.state.release.hub_question.visible
    }

    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    /// Returns true when this frame belongs to the settings, including its closing frame.
    pub(super) fn draw_if_open(&mut self, ui: &mut egui::Ui, language: Language) -> bool {
        if !self.open {
            return false;
        }
        self.poll_changed();
        self.state.estimate_mode = self.estimate.snapshot();
        let mut selected_notify = self.notify;
        let mut selected_autostart = self.autostart.enabled();
        let response = render::settings(
            ui,
            render::settings::SettingsView {
                language,
                selected_language: openut::language::display_language().preference,
                released_languages: openut::language::released(),
                version: &self.version,
                rows: settings::general_rows(
                    true,
                    self.features.contains(openut_command::Operation::Tracking),
                    self.features.contains(openut_command::Operation::Tracking),
                ),
                frequency: Some(FrequencyView {
                    hz: self.snapshot.rate.fps(),
                    pending: self.snapshot.pending,
                }),
                voice_guide: settings::setup_voice_switch(
                    self.state.release.integrated,
                    self.features.contains(openut_command::Operation::Setup),
                    language,
                    self.setup_voice.snapshot(),
                    openut::voice::audio,
                ),
            },
            &mut self.state,
            &mut selected_notify,
            &mut selected_autostart,
        );
        for (row, previous, selected) in [
            (
                SettingRow::SteamVrNotification,
                self.notify.steamvr,
                selected_notify.steamvr,
            ),
            (
                SettingRow::DesktopNotification,
                self.notify.desktop,
                selected_notify.desktop,
            ),
        ] {
            if previous != selected {
                let result = persist_notify(language, self.config.as_deref(), row, selected);
                self.state.save_result(row, result.is_ok());
                if let Ok(saved) = result {
                    self.notify = saved;
                    self.notify_control.set(saved);
                }
                ui.ctx().request_repaint();
            }
        }
        if selected_autostart != self.autostart.enabled() {
            self.autostart.set(selected_autostart);
            self.state
                .save_result(SettingRow::Startup, self.autostart.error().is_none());
            ui.ctx().request_repaint();
        }
        if let Some(enabled) = response.voice_guide {
            let result = self.setup_voice.select(self.config.as_deref(), enabled);
            if let Err(error) = &result {
                openut::watcher::log_ui_failure("音声案内の設定の保存", error.kind());
            }
            self.state
                .save_result(SettingRow::SetupVoiceGuide, result.is_ok());
            ui.ctx().request_repaint();
        }
        if let Some(mode) = response.estimate_mode {
            let result = self.estimate.select(mode);
            self.state.estimate_mode = self.estimate.snapshot();
            self.state
                .save_result(SettingRow::EstimateMode, result.is_ok());
            ui.ctx().request_repaint();
        }
        if let Some(hz) = response.frequency {
            self.state.save_result(
                SettingRow::PowerFrequency,
                self.frequency.select(hz).is_ok(),
            );
            self.poll_changed();
            ui.ctx().request_repaint();
        }
        if let Some(preference) = response.display_language {
            super::display_language::select(
                ui.ctx(),
                self.config.as_deref(),
                preference,
                &mut self.state,
            );
        }
        if let Some(action) = response.action {
            self.release.action(language, action, &mut self.state);
            ui.ctx().request_repaint();
        }
        if response.closed {
            self.close();
            ui.ctx().request_repaint();
        }
        true
    }
}

fn persist_notify(
    language: Language,
    config: Option<&Path>,
    row: SettingRow,
    enabled: bool,
) -> std::io::Result<NotifyConfig> {
    let save = || {
        let config = config.ok_or(std::io::ErrorKind::NotFound)?;
        // Read the current file so choosing a notification does not replace its latest log folder.
        let (watch, _) = WatchConfig::read(Some(config));
        let mut notify = watch.notify;
        match row {
            SettingRow::SteamVrNotification => notify.steamvr = enabled,
            SettingRow::DesktopNotification => notify.desktop = enabled,
            SettingRow::Language
            | SettingRow::Startup
            | SettingRow::SetupVoiceGuide
            | SettingRow::EstimateMode
            | SettingRow::PowerFrequency
            | SettingRow::UpdateCheck
            | SettingRow::UpdateBeta => {
                return Err(std::io::ErrorKind::InvalidInput.into());
            }
        }
        WatchConfig::save_selections(language, config, watch.log_dir.as_deref(), notify)?;
        Ok(notify)
    };
    save().inspect_err(|error: &std::io::Error| {
        openut::watcher::log_ui_failure("通知の設定の保存", error.kind());
    })
}
