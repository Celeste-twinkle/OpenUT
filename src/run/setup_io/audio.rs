//! Send setup effects and optional voice commands through the same bounded queue.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc::SyncSender};
use std::{io, path::Path};

use openut_runtime::setup::{SetupView, Stage};

use super::super::setup_cue::{SetupAudioCue, SetupCues};
use super::super::setup_voice::{SetupVoice, VoiceCue};
use crate::config::SetupVoiceSettings;
use crate::voice::{VoiceClip, VoiceLine};

/// A live switch shared by the settings screen and the setup runtime.
#[derive(Clone)]
pub struct SetupVoiceControl(Arc<Switches>);

struct Switches {
    enabled: AtomicBool,
    closed: AtomicBool,
}

impl SetupVoiceControl {
    pub fn open(config_path: Option<&Path>) -> Self {
        let paths = crate::paths::AppPaths::resolve(config_path, None);
        Self::new(SetupVoiceSettings::read(paths.config.as_deref()).voice_guide)
    }

    pub(in crate::run) fn new(enabled: bool) -> Self {
        Self(Arc::new(Switches {
            enabled: AtomicBool::new(enabled),
            closed: AtomicBool::new(false),
        }))
    }

    pub fn snapshot(&self) -> bool {
        self.0.enabled.load(Ordering::Relaxed)
    }

    /// Apply a settings choice to the running setup only once it is saved.
    pub fn select(&self, config: Option<&Path>, enabled: bool) -> io::Result<()> {
        let path = config.ok_or(io::ErrorKind::NotFound)?;
        SetupVoiceSettings::set_voice_guide(path, enabled)?;
        self.set(enabled);
        Ok(())
    }

    /// Update the running switch after a setting has been saved.
    pub fn set(&self, enabled: bool) {
        self.0.enabled.store(enabled, Ordering::Relaxed);
    }

    /// Silence the closed setup screen until a new attempt starts.
    pub fn close_attempt(&self) {
        self.0.closed.store(true, Ordering::Relaxed);
    }
}

pub(super) struct Audio {
    sender: SyncSender<SetupAudioCue>,
    cues: SetupCues,
    voice: SetupVoice,
    control: SetupVoiceControl,
    quitting: Arc<AtomicBool>,
}

impl Audio {
    pub(super) fn new(
        sender: SyncSender<SetupAudioCue>,
        control: SetupVoiceControl,
        quitting: Arc<AtomicBool>,
    ) -> Self {
        Self {
            sender,
            cues: SetupCues::default(),
            voice: SetupVoice::default(),
            control,
            quitting,
        }
    }

    pub(super) fn emit(
        &mut self,
        at_ms: u64,
        before: SetupView,
        after: SetupView,
        clip: impl Fn(VoiceLine) -> Option<VoiceClip>,
    ) {
        self.cues.emit(at_ms, before, after, |cue| {
            let _ = self.sender.try_send(SetupAudioCue::Effect(cue));
        });
        // A failed attempt can keep the Identify stage until a fresh start.
        if after.stage == Stage::Identify
            && after.failure.is_none()
            && !after.cancelled
            && (before.stage != Stage::Identify || before.failure.is_some() || before.cancelled)
        {
            self.control.0.closed.store(false, Ordering::Relaxed);
        }
        // A language enters the generated lookup only after all lines are ready.
        let enabled = self.control.snapshot()
            && !self.control.0.closed.load(Ordering::Relaxed)
            && !self.quitting.load(Ordering::Relaxed)
            && clip(VoiceLine::Identify).is_some();
        let command = self
            .voice
            .update(at_ms, before, after, enabled, |line| {
                clip(line).map(|value| u64::from(value.duration_ms))
            })
            .and_then(|cue| match cue {
                VoiceCue::Say { line, wait } => clip(line).map(|value| SetupAudioCue::Say {
                    wav: value.wav,
                    wait,
                }),
                VoiceCue::Hush => Some(SetupAudioCue::Hush),
            });
        if let Some(command) = command {
            let _ = self.sender.try_send(command);
        }
    }

    pub(super) fn hush_on_quit(&mut self, at_ms: u64, view: SetupView) {
        if self.quitting.load(Ordering::Relaxed)
            && matches!(
                self.voice.update(at_ms, view, view, false, |_| None),
                Some(VoiceCue::Hush)
            )
        {
            let _ = self.sender.try_send(SetupAudioCue::Hush);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::setup_cue::SetupCue;
    use openut_core::event::PoseStatus;
    use openut_dongle::record::TrackerLabel;
    use openut_runtime::setup::scan::ScanHeight;
    use openut_runtime::setup::{
        Failure, Saving, Setup, SetupArea, SetupConfig, SetupConnection, SetupGate, SetupInput,
    };
    use openut_runtime::{ConnId, Slot, Target};
    use openut_space::Quat;
    use std::sync::mpsc;
    use std::time::Duration;

    fn start_area() -> (SetupView, SetupView) {
        let before = SetupView {
            stage: Stage::LowIntro,
            ..Setup::new(SetupConfig::default()).view()
        };
        let after = SetupView {
            stage: Stage::LowScan,
            area: Some(SetupArea {
                index: 0,
                height: ScanHeight::Low,
                wall: 0,
            }),
            next_area_started: true,
            ..before
        };
        (before, after)
    }

    const TEST_CLIP: VoiceClip = VoiceClip {
        wav: b"test-reference",
        duration_ms: 2_000,
    };

    #[test]
    fn a_language_without_audio_only_queues_the_existing_effect() {
        let (tx, rx) = mpsc::sync_channel(4);
        let mut audio = Audio::new(tx, SetupVoiceControl::new(true), Arc::default());
        let (before, after) = start_area();
        // The availability gate is based on actual data, not on localized UI text.
        audio.emit(1_000, before, after, |_| None);
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            [SetupAudioCue::Effect(SetupCue::AreaStarted)]
        );
    }

    #[test]
    fn saved_voice_selection_updates_live_speech_without_disabling_effects() -> io::Result<()> {
        let directory = crate::paths::TestDirectory::new()?;
        let path = directory.0.join("config.toml");
        std::fs::write(&path, "[setup]\nintro_s = 5\n")?;
        let control = SetupVoiceControl::open(Some(&path));
        let (tx, rx) = mpsc::sync_channel(4);
        let mut audio = Audio::new(tx, control.clone(), Arc::default());
        let (before, after) = start_area();
        let stable = SetupView {
            next_area_started: false,
            ..after
        };
        let clip = |_| Some(TEST_CLIP);
        audio.emit(1_000, before, after, clip);
        assert!(matches!(
            rx.try_iter().collect::<Vec<_>>().as_slice(),
            [
                SetupAudioCue::Effect(SetupCue::AreaStarted),
                SetupAudioCue::Say { .. }
            ]
        ));

        assert!(control.select(Some(&directory.0), false).is_err());
        assert!(control.snapshot());
        audio.emit(1_001, stable, stable, clip);
        assert!(rx.try_recv().is_err());
        assert!(SetupVoiceSettings::read(Some(&path)).voice_guide);

        control.select(Some(&path), false)?;
        assert!(!control.snapshot());
        assert!(!SetupVoiceSettings::read(Some(&path)).voice_guide);
        let saved = toml::from_str::<toml::Table>(&std::fs::read_to_string(&path)?).unwrap();
        assert_eq!(saved["setup"]["intro_s"].as_integer(), Some(5));
        audio.emit(1_002, stable, after, clip);
        audio.emit(1_003, stable, stable, clip);
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            [
                SetupAudioCue::Effect(SetupCue::AreaStarted),
                SetupAudioCue::Hush
            ]
        );

        control.select(Some(&path), true)?;
        assert!(SetupVoiceSettings::read(Some(&path)).voice_guide);
        audio.emit(1_004, stable, before, clip);
        assert!(matches!(rx.try_recv(), Ok(SetupAudioCue::Say { .. })));
        Ok(())
    }

    #[test]
    fn the_effect_precedes_speech_and_switching_off_or_closing_hushes_once() {
        for close in [false, true] {
            let (tx, rx) = mpsc::sync_channel(4);
            let control = SetupVoiceControl::new(true);
            let quitting = Arc::new(AtomicBool::new(false));
            let mut audio = Audio::new(tx, control.clone(), Arc::clone(&quitting));
            let (before, after) = start_area();
            let lookup = |line| {
                matches!(line, VoiceLine::Identify | VoiceLine::ScanFirst).then_some(TEST_CLIP)
            };
            audio.emit(1_000, before, after, lookup);
            assert_eq!(
                rx.try_iter().collect::<Vec<_>>(),
                [
                    SetupAudioCue::Effect(SetupCue::AreaStarted),
                    SetupAudioCue::Say {
                        wav: TEST_CLIP.wav,
                        wait: Duration::from_millis(600)
                    },
                ]
            );
            let stable = SetupView {
                next_area_started: false,
                ..after
            };
            if close {
                quitting.store(true, Ordering::Relaxed);
                audio.hush_on_quit(2_000, stable);
                assert!(control.snapshot(), "closing does not change the choice");
            } else {
                control.set(false);
                audio.emit(2_000, stable, stable, lookup);
            }
            audio.emit(2_001, stable, stable, lookup);
            assert_eq!(rx.try_iter().collect::<Vec<_>>(), [SetupAudioCue::Hush]);
        }
    }

    #[test]
    fn closing_the_setup_screen_hushes_the_attempt_without_disabling_the_next_one() {
        let (tx, rx) = mpsc::sync_channel(4);
        let control = SetupVoiceControl::new(true);
        let mut audio = Audio::new(tx, control.clone(), Arc::default());
        let idle = Setup::new(SetupConfig::default()).view();
        let waiting = SetupView {
            stage: Stage::Refining,
            ..idle
        };
        let unconfirmed = SetupView {
            stage: Stage::SaveUnconfirmed,
            saving: Some(Saving::Unconfirmed),
            ..idle
        };
        let saved = SetupView {
            stage: Stage::Done,
            ..idle
        };
        let identify = SetupView {
            stage: Stage::Identify,
            ..idle
        };
        let lookup = |_| Some(TEST_CLIP);
        audio.emit(1_000, idle, waiting, lookup);
        audio.emit(1_100, waiting, unconfirmed, lookup);
        assert!(matches!(rx.try_recv(), Ok(SetupAudioCue::Say { .. })));
        control.close_attempt();
        audio.emit(2_000, unconfirmed, unconfirmed, lookup);
        audio.emit(2_001, unconfirmed, saved, lookup);
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [SetupAudioCue::Hush]);
        assert!(control.snapshot());
        audio.emit(2_002, saved, identify, lookup);
        assert!(matches!(rx.try_recv(), Ok(SetupAudioCue::Say { .. })));
    }

    #[test]
    fn restarting_after_a_stop_during_tracker_selection_restores_voice() {
        let (tx, rx) = mpsc::sync_channel(4);
        let control = SetupVoiceControl::new(true);
        let mut audio = Audio::new(tx, control.clone(), Arc::default());
        let mut setup = Setup::new(SetupConfig::default());
        let allowed = SetupGate {
            feature_enabled: true,
            dongle_present: true,
            hub_running: false,
        };
        let connection = SetupConnection {
            target: Target {
                slot: Slot::new(0).unwrap(),
                label: TrackerLabel('A'),
            },
            conn: ConnId(1),
        };
        setup.apply(0, SetupInput::Gate(allowed));
        setup.apply(0, SetupInput::Connected(connection));
        setup.apply(
            0,
            SetupInput::Pose {
                connection,
                status: PoseStatus::Ok,
                orientation: Some(Quat::IDENTITY),
            },
        );
        let lookup = |line| match line {
            VoiceLine::Identify => Some(TEST_CLIP),
            VoiceLine::Stopped => Some(VoiceClip {
                wav: b"stopped",
                ..TEST_CLIP
            }),
            _ => None,
        };
        let mut apply = |at_ms, input| {
            let before = setup.view();
            setup.apply(at_ms, input);
            let after = setup.view();
            audio.emit(at_ms, before, after, lookup);
            after
        };
        let view = apply(1_000, SetupInput::Start);
        assert_eq!((view.stage, view.failure), (Stage::Identify, None));
        assert!(matches!(
            rx.try_recv(),
            Ok(SetupAudioCue::Say { wav, .. }) if wav == TEST_CLIP.wav
        ));

        let blocked = SetupGate {
            hub_running: true,
            ..allowed
        };
        let view = apply(2_000, SetupInput::Gate(blocked));
        assert_eq!(
            (view.stage, view.failure),
            (Stage::Identify, Some(Failure::HubRunning))
        );
        assert!(matches!(
            rx.try_recv(),
            Ok(SetupAudioCue::Say { wav, .. }) if wav == b"stopped"
        ));

        control.close_attempt();
        apply(2_001, SetupInput::Tick);
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [SetupAudioCue::Hush]);
        assert!(control.snapshot());

        apply(2_002, SetupInput::Start);
        apply(2_003, SetupInput::Gate(allowed));
        let view = apply(32_003, SetupInput::Tick);
        assert_eq!(
            (view.stage, view.failure),
            (Stage::Identify, Some(Failure::HubRunning))
        );
        assert!(rx.try_iter().next().is_none());

        let view = apply(32_004, SetupInput::Start);
        assert_eq!((view.stage, view.failure), (Stage::Identify, None));
        assert!(matches!(
            rx.try_recv(),
            Ok(SetupAudioCue::Say { wav, .. }) if wav == TEST_CLIP.wav
        ));
    }
}
