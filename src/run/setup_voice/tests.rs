use openut_runtime::operations::Conflict;
use openut_runtime::setup::scan::ScanHeight;
use openut_runtime::setup::{Failure, Setup, SetupArea, SetupConfig, SetupLost};

use super::*;
use VoiceLine as Line;

fn stage(stage: Stage) -> SetupView {
    SetupView {
        stage,
        ..Setup::new(SetupConfig::default()).view()
    }
}

fn scan(index: u8, area_done: bool) -> SetupView {
    let height = if index < 4 {
        ScanHeight::Low
    } else {
        ScanHeight::High
    };
    SetupView {
        area: Some(SetupArea {
            index,
            height,
            wall: index % 4,
        }),
        area_done,
        ..stage(if index < 4 {
            Stage::LowScan
        } else {
            Stage::HighScan
        })
    }
}

fn lost(view: SetupView) -> SetupView {
    SetupView {
        lost: Some(SetupLost {
            elapsed_s: 0,
            remaining_s: 20,
        }),
        ..view
    }
}

fn says(line: Line, wait_ms: u64) -> Option<VoiceCue> {
    Some(VoiceCue::Say {
        line,
        wait: Duration::from_millis(wait_ms),
    })
}

struct Guide {
    voice: SetupVoice,
    view: SetupView,
    enabled: bool,
}

impl Guide {
    fn new() -> Self {
        Self {
            voice: SetupVoice::default(),
            view: stage(Stage::Idle),
            enabled: true,
        }
    }

    fn change(&mut self, at: u64, view: SetupView) -> Option<VoiceCue> {
        let before = std::mem::replace(&mut self.view, view);
        self.voice
            .update(at, before, view, self.enabled, |_| Some(1_000))
    }

    fn tick(&mut self, at: u64) -> Option<VoiceCue> {
        self.change(
            at,
            SetupView {
                center_rejected: false,
                next_area_started: false,
                ..self.view
            },
        )
    }
}

#[test]
fn each_scene_selects_its_line_and_wait() {
    let idle = stage(Stage::Idle);
    let unknown = SetupView {
        saving: Some(Saving::Unknown),
        ..stage(Stage::SaveUnconfirmed)
    };
    for (view, line, wait) in [
        (
            SetupView {
                failure: Some(Failure::TimedOut),
                ..lost(stage(Stage::LowIntro))
            },
            Line::Stopped,
            150,
        ),
        (lost(scan(0, false)), Line::TrackingLost, 500),
        (stage(Stage::Identify), Line::Identify, 150),
        (stage(Stage::Starting), Line::HoldStill, 150),
        (stage(Stage::Center), Line::Center, 150),
        (stage(Stage::LowIntro), Line::Crouch, 150),
        (stage(Stage::HighIntro), Line::StandUp, 800),
        (scan(1, true), Line::TurnRight, 800),
        (scan(0, false), Line::ScanFirst, 600),
        (scan(4, false), Line::ScanNext, 600),
        (stage(Stage::Refining), Line::ScanFinished, 800),
        (stage(Stage::Done), Line::Saved, 150),
        (unknown, Line::SaveUnknown, 150),
    ] {
        let mut guide = Guide::new();
        assert_eq!(guide.change(20, view), says(line, wait), "{view:?}");
        assert_eq!(guide.tick(21), None, "{view:?}");
    }
    let mut guide = Guide::new();
    assert_eq!(guide.change(0, idle), None);
    assert_eq!(guide.change(1, scan(3, true)), None);
    assert_eq!(guide.change(2, scan(7, true)), None);
    for waiting in [
        stage(Stage::Result),
        stage(Stage::Saving),
        SetupView {
            saving: Some(Saving::Unconfirmed),
            ..stage(Stage::SaveUnconfirmed)
        },
    ] {
        let mut guide = Guide::new();
        assert_eq!(guide.change(0, waiting), None, "{waiting:?}");
    }
}

#[test]
fn waiting_between_refining_and_storage_preserves_the_announcement() {
    let mut guide = Guide::new();
    assert_eq!(
        guide.change(0, stage(Stage::Refining)),
        says(Line::ScanFinished, 800)
    );
    assert_eq!(guide.change(100, stage(Stage::Result)), None);
    assert_eq!(guide.change(200, stage(Stage::Saving)), None);
    let unconfirmed = SetupView {
        saving: Some(Saving::Unconfirmed),
        ..stage(Stage::SaveUnconfirmed)
    };
    assert_eq!(guide.change(300, unconfirmed), None);
    assert_eq!(guide.tick(50_000), None);
    assert_eq!(
        guide.change(60_000, stage(Stage::Done)),
        says(Line::Saved, 150)
    );
}

#[test]
fn recovery_uses_area_specific_instructions_and_survives_a_combined_area_start() {
    for area in [1, 2, 3, 5, 6, 7] {
        let mut guide = Guide::new();
        let scanning = scan(area, false);
        assert_eq!(
            guide.change(0, lost(scanning)),
            says(Line::TrackingLost, 500)
        );
        assert_eq!(
            guide.change(
                2_000,
                SetupView {
                    next_area_started: true,
                    ..scanning
                }
            ),
            says(Line::Resume, 900),
        );
        assert_eq!(guide.tick(2_001), None);
    }

    let scanning = scan(0, false);
    for (loss_begins, expected) in [
        (599, Line::ScanFirst),
        (1_599, Line::ScanFirst),
        (1_600, Line::Resume),
    ] {
        let mut guide = Guide::new();
        assert_eq!(guide.change(0, scanning), says(Line::ScanFirst, 600));
        assert_eq!(
            guide.change(loss_begins, lost(scanning)),
            says(Line::TrackingLost, 500)
        );
        assert_eq!(guide.change(3_000, scanning), says(expected, 900));
    }
    let mut guide = Guide::new();
    let center = stage(Stage::Center);
    guide.change(0, lost(center));
    assert_eq!(guide.change(2_000, center), says(Line::Center, 900));
}

#[test]
fn relative_turns_are_not_repeated_and_reminders_use_the_computer_position() {
    let areas = [0, 1, 2, 4, 5, 6];
    for direction in [None, Some(TurnDirection::Right), Some(TurnDirection::Left)] {
        let left = direction == Some(TurnDirection::Left);
        let expected = if left {
            [
                Line::TurnComputerRight,
                Line::TurnComputerBehind,
                Line::TurnComputerLeft,
                Line::TurnComputerRight,
                Line::TurnComputerBehind,
                Line::TurnComputerLeft,
            ]
        } else {
            [
                Line::TurnComputerLeft,
                Line::TurnComputerBehind,
                Line::TurnComputerRight,
                Line::TurnComputerLeft,
                Line::TurnComputerBehind,
                Line::TurnComputerRight,
            ]
        };
        for (area, computer) in areas.into_iter().zip(expected) {
            let mut guide = Guide::new();
            let turning = SetupView {
                turn: direction,
                ..scan(area, true)
            };
            assert_eq!(
                guide.change(0, turning),
                says(
                    if left {
                        Line::TurnLeft
                    } else {
                        Line::TurnRight
                    },
                    800
                )
            );
            assert_eq!(guide.tick(16_799), None);
            assert_eq!(guide.tick(16_800), says(computer, 0));
            assert_eq!(guide.tick(32_800), says(computer, 0));
            assert_eq!(guide.tick(90_000), None);
            assert_eq!(
                guide.change(90_001, lost(turning)),
                says(Line::TrackingLost, 500)
            );
            assert_eq!(guide.change(92_000, turning), says(computer, 900));
        }
    }
}

#[test]
fn single_action_reminders_start_after_the_clip_ends_and_reset_on_a_new_action() {
    for (view, line, wait) in [
        (stage(Stage::Identify), Line::Identify, 150),
        (stage(Stage::Starting), Line::HoldStill, 150),
        (stage(Stage::Center), Line::Center, 150),
        (stage(Stage::LowIntro), Line::Crouch, 150),
        (stage(Stage::HighIntro), Line::StandUp, 800),
    ] {
        let mut guide = Guide::new();
        guide.change(0, view);
        let first = 15_000 + 1_000 + wait;
        assert_eq!(guide.tick(first - 1), None);
        assert_eq!(guide.tick(first), says(line, 0));
        assert_eq!(guide.tick(first + 16_000), says(line, 0));
        assert_eq!(guide.tick(first + 60_000), None);
        guide.change(first + 60_001, scan(0, false));
        assert_eq!(guide.change(first + 60_002, view), says(line, wait));
        assert_eq!(guide.tick(first + 60_002 + first), says(line, 0));
    }
}

#[test]
fn swing_reminders_begin_after_the_latest_mark_or_clip_and_skip_complete_directions() {
    let scanning = scan(0, false);
    let mut guide = Guide::new();
    guide.change(0, scanning);
    assert_eq!(guide.tick(9_599), None);
    assert_eq!(guide.tick(9_600), says(Line::SwingUp, 0));
    assert_eq!(guide.tick(18_600), says(Line::SwingDown, 0));
    assert_eq!(guide.tick(27_600), says(Line::SwingLeft, 0));
    assert_eq!(guide.tick(36_600), says(Line::SwingRight, 0));
    assert_eq!(guide.tick(45_600), says(Line::SwingUp, 0));

    let almost = SetupView {
        marks: [2, 2, 1, 2],
        ..scanning
    };
    assert_eq!(guide.change(50_000, almost), None);
    assert_eq!(guide.tick(57_999), None);
    assert_eq!(guide.tick(58_000), says(Line::SwingLeft, 0));
    assert_eq!(guide.tick(67_000), says(Line::SwingLeft, 0));

    let mut guide = Guide::new();
    guide.change(0, scanning);
    let down = SetupView {
        marks: [0, 1, 0, 0],
        ..scanning
    };
    guide.change(1_000, down); // This mark precedes the end of scan_first.
    assert_eq!(guide.tick(9_599), None);
    assert_eq!(guide.tick(9_600), says(Line::SwingLeft, 0));
    let up = SetupView {
        marks: [1, 1, 0, 0],
        ..scanning
    };
    guide.change(12_000, up); // The new mark is later than the previous voice.
    assert_eq!(guide.tick(19_999), None);
    assert_eq!(guide.tick(20_000), says(Line::SwingDown, 0));
}

#[test]
fn only_rejected_center_presses_trigger_center_level() {
    let mut guide = Guide::new();
    let center = SetupView {
        level_ok: false,
        hint: Some(SetupHint::HoldLevel),
        ..stage(Stage::Center)
    };
    assert_eq!(guide.change(0, center), says(Line::Center, 150));
    assert_eq!(guide.tick(100), None);
    let rejected = SetupView {
        center_rejected: true,
        ..center
    };
    assert_eq!(guide.change(200, rejected), says(Line::CenterLevel, 150));
    assert_eq!(guide.tick(201), None);
    let recovered = SetupView {
        level_ok: true,
        ..center
    };
    assert_eq!(guide.change(500, recovered), None);
    assert_eq!(
        guide.change(550, stage(Stage::LowIntro)),
        says(Line::Crouch, 150)
    );

    let mut guide = Guide::new();
    guide.change(0, center);
    assert_eq!(
        guide.change(10, lost(rejected)),
        says(Line::TrackingLost, 500)
    );
    assert_eq!(guide.tick(600), None);
}

#[test]
fn short_tracking_flaps_never_start_a_waiting_clip() {
    let mut guide = Guide::new();
    let scanning = scan(0, false);
    assert_eq!(guide.change(0, scanning), says(Line::ScanFirst, 600));
    // The snapshot exposes the loss after 500 ms. In a 600 ms loss each
    // tracking-lost clip has only 100 ms to wait before the next scene.
    let mut scheduled_at = 600;
    for cycle in 0..6 {
        let raw_loss = 700 + cycle * 1_000;
        let visible_loss = raw_loss + 500;
        let restored = raw_loss + 600;
        let hint = SetupView {
            hint: Some(SetupHint::TrackingLost),
            ..scanning
        };
        if cycle > 0 {
            assert_eq!(visible_loss, scheduled_at);
            assert!(raw_loss < scheduled_at);
            assert_eq!(guide.change(raw_loss, hint), Some(VoiceCue::Hush));
        } else {
            // The initial explanation is already playing when the first raw hint arrives.
            assert!(raw_loss >= scheduled_at);
            assert_eq!(guide.change(raw_loss, hint), None);
        }
        assert_eq!(
            guide.change(visible_loss, lost(scanning)),
            says(Line::TrackingLost, 500)
        );
        assert!(restored < visible_loss + 500);
        assert_eq!(guide.change(restored, scanning), says(Line::ScanFirst, 900));
        scheduled_at = restored + 900;
    }
    assert_eq!(guide.tick(scheduled_at - 1), None);
    assert_eq!(guide.tick(scheduled_at + 1_000), None);
    assert!(guide.voice.heard_first_scan);
}

#[test]
fn a_sub_debounce_loss_restarts_the_wait_for_pending_recovery_speech() {
    let mut guide = Guide::new();
    let scanning = scan(1, false);
    guide.change(0, lost(scanning));
    assert_eq!(guide.change(1_000, scanning), says(Line::Resume, 900));
    let hint = SetupView {
        hint: Some(SetupHint::TrackingLost),
        ..scanning
    };
    assert_eq!(guide.change(1_400, hint), Some(VoiceCue::Hush));
    assert_eq!(guide.tick(1_600), None);
    assert_eq!(guide.change(1_700, scanning), says(Line::Resume, 900));
}

#[test]
fn a_delayed_report_uses_the_latest_run_timestamp_for_its_clip_deadline() {
    let mut guide = Guide::new();
    let center = stage(Stage::Center);
    guide.change(1_000, center);
    assert_eq!(guide.tick(2_000), None);
    let rejected = SetupView {
        center_rejected: true,
        ..center
    };
    assert_eq!(guide.change(1_500, rejected), says(Line::CenterLevel, 150));
    assert_eq!(guide.tick(18_149), None);
    assert_eq!(guide.tick(18_150), says(Line::Center, 0));
}

#[test]
fn every_failure_announces_once_and_cancel_or_close_only_hushes() {
    let scan = scan(0, false);
    let failures = [
        Failure::HubRunning,
        Failure::HubAppeared,
        Failure::CaptureOverflow,
        Failure::DongleRemoved,
        Failure::HostDisconnected,
        Failure::NotTracking,
        Failure::TrackingNotRecovered,
        Failure::TimedOut,
        Failure::SaveFailed,
        Failure::MapQualityLow,
        Failure::MapQualityMissing,
        Failure::SendingDisabled,
        Failure::NoTrackers,
        Failure::DongleStopped,
        Failure::AttachedTrackers,
        Failure::Conflict(Conflict::Pairing),
    ];
    for failure in failures {
        let mut guide = Guide::new();
        guide.change(0, scan);
        assert_eq!(
            guide.change(
                100,
                SetupView {
                    failure: Some(failure),
                    ..scan
                }
            ),
            says(Line::Stopped, 150)
        );
        assert_eq!(
            guide.change(
                20_000,
                SetupView {
                    failure: Some(Failure::TimedOut),
                    area_done: true,
                    ..scan
                }
            ),
            None
        );
        assert_eq!(
            guide.change(20_001, stage(Stage::Identify)),
            says(Line::Identify, 150)
        );
        assert_eq!(
            guide.change(
                20_002,
                SetupView {
                    failure: Some(failure),
                    ..scan
                }
            ),
            says(Line::Stopped, 150)
        );
    }
    for closed in [
        stage(Stage::Idle),
        SetupView {
            cancelled: true,
            failure: Some(Failure::TimedOut),
            ..scan
        },
    ] {
        let mut guide = Guide::new();
        guide.change(0, scan);
        assert_eq!(guide.change(100, closed), Some(VoiceCue::Hush));
        assert_eq!(guide.tick(200), None);
    }
}

#[test]
fn disabled_or_missing_voice_is_silent_and_switching_off_hushes_once() {
    let identifying = stage(Stage::Identify);
    let mut guide = Guide::new();
    guide.enabled = false;
    assert_eq!(guide.change(0, identifying), None);
    assert_eq!(guide.tick(30_000), None);
    assert_eq!(guide.change(31_000, stage(Stage::Idle)), None);

    let mut selector = SetupVoice::default();
    assert_eq!(
        selector.update(0, stage(Stage::Idle), identifying, true, |_| None),
        None
    );
    assert_eq!(
        selector.update(15_000, identifying, identifying, true, |_| None),
        None
    );

    let mut guide = Guide::new();
    assert_eq!(guide.change(0, identifying), says(Line::Identify, 150));
    guide.enabled = false;
    assert_eq!(guide.tick(300), Some(VoiceCue::Hush));
    assert_eq!(guide.tick(301), None);
    assert_eq!(guide.change(303, stage(Stage::Starting)), None);
    guide.enabled = true;
    assert_eq!(
        guide.change(400, stage(Stage::Center)),
        says(Line::Center, 150)
    );
}
