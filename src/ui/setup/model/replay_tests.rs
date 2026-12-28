//! The recorded loss must reach the same presentation as a fresh snapshot.

use openut::language::Language;
use std::collections::VecDeque;
use std::io::Cursor;

use openut_core::event::PoseStatus;
use openut_dongle::decode::DongleEvent;
use openut_dongle::record::TrackerLabel;
use openut_dongle::replay::Replay;
use openut_runtime::setup::scan::ScanSettings;
use openut_runtime::setup::{
    AreaOutcome, MapQuality, MapReport, Setup, SetupConfig, SetupConnection, SetupGate, SetupInput,
    SetupOutput,
};
use openut_runtime::{ConnId, SendOutcome, Slot, Target};
use openut_space::{Quat, SignedAxis};

use super::*;

const RECORDING: &str =
    include_str!("../../../../tests/fixtures/dongle/k6-setup-2026-12-05/host-lost.record.jsonl");

fn feed(setup: &mut Setup, at_ms: u64, input: SetupInput) {
    let mut output = VecDeque::from(setup.apply(at_ms, input));
    while let Some(effect) = output.pop_front() {
        if let SetupOutput::Send(send) = effect {
            // No device is opened. Acknowledge each intent before the next input.
            output.extend(setup.apply(
                at_ms,
                SetupInput::SendResult {
                    seq: send.seq,
                    outcome: SendOutcome::Sent,
                },
            ));
        }
    }
}

fn status(raw: i8) -> PoseStatus {
    match raw {
        value if value < 0 => PoseStatus::Other(i64::from(value)),
        value => match value & 15 {
            2 => PoseStatus::Ok,
            3 => PoseStatus::Lost,
            4 => PoseStatus::RecentlyLost,
            other => PoseStatus::Other(i64::from(other)),
        },
    }
}

#[test]
fn recorded_host_loss_replaces_the_hint_and_ends_with_the_adopted_failure_copy() {
    let host = SetupConnection {
        target: Target {
            slot: Slot::new(0).unwrap(),
            label: TrackerLabel('A'),
        },
        conn: ConnId(1),
    };
    let mut setup = Setup::new(SetupConfig::default());
    for input in [
        SetupInput::Gate(SetupGate {
            feature_enabled: true,
            dongle_present: true,
            hub_running: false,
        }),
        SetupInput::Connected(host),
        SetupInput::CurrentHost(Some(host)),
    ] {
        feed(&mut setup, 186_000, input);
    }

    let mut recording = Replay::new(Cursor::new(RECORDING)).unwrap();
    let mut poses = 0;
    let mut last_at = 186_000;
    let mut first_notice = None;
    let mut noticed = 0;
    let mut first_orientation = None;
    let mut changed_orientation = false;
    while let Some(step) = recording.read_step().unwrap() {
        let at = step.mono_us / 1_000;
        assert!(at >= last_at);
        last_at = at;
        if let Some(DongleEvent::Pose { tracker, sample }) = step.event {
            assert_eq!(tracker, host.target.label);
            let [w, x, y, z] = sample.rotation_wxyz.map(f64::from);
            feed(
                &mut setup,
                at,
                SetupInput::Pose {
                    connection: host,
                    status: status(sample.tracking_status),
                    orientation: Quat::new(w, x, y, z).normalized(),
                },
            );
            poses += 1;
            if poses == 1 {
                feed(&mut setup, at, SetupInput::Start);
            }
            if let Some(pressed) = sample.power_button_pressed() {
                feed(
                    &mut setup,
                    at,
                    SetupInput::ButtonState {
                        connection: host,
                        pressed,
                    },
                );
            }
        } else {
            feed(&mut setup, at, SetupInput::Tick);
        }
        let view = setup.view();
        let Some(screen) = present(Language::Ja, &view, None) else {
            continue;
        };
        assert_eq!(screen, present(Language::Ja, &view, None).unwrap());
        if at < 209_010 {
            assert!(!screen.lost, "no announced loss before the delay: {at}");
            if at >= 208_510 {
                assert_eq!(
                    screen.hint.unwrap().replace('|', ""),
                    "トラッカーのカメラを部屋に向けてください"
                );
            }
        } else {
            first_notice.get_or_insert(at);
            noticed += 1;
            assert!(screen.lost, "recorded sustained loss: {at}");
            assert_eq!(
                screen.heading.replace('|', ""),
                "トラッカーが位置を見失いました"
            );
            assert_eq!(
                screen.detail.unwrap().replace('|', ""),
                "胸の高さで、トラッカーをコンピューターに向けて、動かさずに持ってください"
            );
            assert_eq!(screen.hint, None);
            assert_eq!(screen.mark, Mark::Fault);
            assert_eq!(screen.steps[usize::from(view.step) - 1], StepState::Current);
            assert_eq!(screen.buttons, CANCEL);
            assert!(matches!(screen.picture, Picture::Scan(_)));
            assert_eq!(view.marks.iter().sum::<u8>(), 1);
            assert!(view.aim.is_some() && view.orientation.is_some());
            let first = first_orientation.get_or_insert(view.orientation);
            changed_orientation |= *first != view.orientation;
        }
    }
    assert_eq!(poses, 4_738);
    assert_eq!(recording.stats().malformed_reports, 0);
    assert_eq!(first_notice, Some(209_014));
    assert!(noticed > 1_000 && changed_orientation);

    let mut stopped = None;
    for at in (last_at + 100..=228_610).step_by(100) {
        feed(&mut setup, at, SetupInput::Tick);
        let view = setup.view();
        let screen = present(Language::Ja, &view, None).unwrap();
        if view.failure.is_none() {
            assert!(screen.lost);
            continue;
        }
        assert_eq!(view.failure, Some(Failure::TrackingNotRecovered));
        assert!(!screen.lost);
        assert_eq!(
            screen.heading.replace('|', ""),
            "トラッカーが位置を取り戻せませんでした"
        );
        assert_eq!(
            screen.detail.unwrap().replace('|', ""),
            "もう一度セットアップしてください"
        );
        assert_eq!(screen.buttons, RESTART);
        assert_eq!(screen.mark, Mark::Fault);
        assert_eq!(screen.steps[usize::from(view.step) - 1], StepState::Stopped);
        stopped = Some(at);
        break;
    }
    assert_eq!(stopped, Some(228_594));
}

#[test]
fn following_the_screen_after_choosing_a_turn_scans_all_eight_areas() {
    let host = SetupConnection {
        target: Target {
            slot: Slot::new(0).unwrap(),
            label: TrackerLabel('A'),
        },
        conn: ConnId(1),
    };
    let config = SetupConfig {
        settle_ms: 2,
        scan: ScanSettings {
            camera_axis: SignedAxis::PosZ,
            ..ScanSettings::default()
        }
        .try_into()
        .unwrap(),
        ..SetupConfig::default()
    };
    for turn in [TurnDirection::Left, TurnDirection::Right] {
        let mut setup = Setup::new(config);
        let pose = |left: f64, up: f64| {
            let (sin, cos) = (-up.to_radians() * 0.5).sin_cos();
            SetupInput::Pose {
                connection: host,
                status: PoseStatus::Ok,
                orientation: Some(Quat::yaw(left.to_radians()) * Quat::new(cos, sin, 0., 0.)),
            }
        };
        for (at, input) in [
            (
                0,
                SetupInput::Gate(SetupGate {
                    feature_enabled: true,
                    dongle_present: true,
                    hub_running: false,
                }),
            ),
            (1, SetupInput::Connected(host)),
            (2, pose(0., 0.)),
            (3, SetupInput::Start),
            (4, SetupInput::Button(host)),
            (
                5,
                SetupInput::Map {
                    connection: host,
                    report: MapReport::Status(2),
                },
            ),
            (6, pose(0., 0.)),
            (8, SetupInput::Tick),
            (10_000, pose(0., 0.)),
            (10_000, SetupInput::Button(host)),
            (10_001, pose(0., 0.)),
            (14_000, pose(0., 0.)),
        ] {
            feed(&mut setup, at, input);
        }

        let mut at = 14_000;
        let mut point = |setup: &mut Setup, delay, left, up| {
            at += delay;
            feed(setup, at, pose(left, up));
        };
        let mut heading = 0.0;
        for area in 0..8 {
            let view = setup.view();
            assert_eq!(view.area.unwrap().index, area);
            assert!(!view.area_done);
            assert_eq!(view.turn, (area != 0).then_some(turn));
            let shown = present(Language::Ja, &view, None).unwrap();
            assert_eq!(shown.picture, Picture::Scan(ScanCue::Swing));
            assert_eq!(shown.room.unwrap().current, Some(area));

            for _ in 0..2 {
                for (left, up) in [(0., 90.), (0., -90.), (90., 0.), (-90., 0.)] {
                    point(&mut setup, 2_000, heading, 0.);
                    point(&mut setup, 2_000, heading + left, up);
                    point(&mut setup, 200, heading + left, up);
                }
            }
            let view = setup.view();
            assert_eq!(view.areas[usize::from(area)], AreaOutcome::Done);
            assert_eq!(view.marks, [2; 4]);
            assert!(view.area_done);
            let shown = present(Language::Ja, &view, None).unwrap();
            if area == 7 {
                assert_eq!(view.stage, Stage::Refining);
                assert_eq!(shown.picture, Picture::Room);
                break;
            }
            if area == 3 {
                assert_eq!(view.stage, Stage::HighIntro);
                assert_eq!(shown.picture, Picture::Raise);
                heading = 0.;
                point(&mut setup, 2_900, heading, 0.);
                point(&mut setup, 2_000, heading, 0.);
                continue;
            }
            let (cue, text) = if area != 0 && turn == TurnDirection::Left {
                (ScanCue::TurnLeft, "左へ|90度|向きを|変えてください")
            } else {
                (ScanCue::TurnRight, "右へ|90度|向きを|変えてください")
            };
            assert_eq!(shown.heading, text);
            assert_eq!(shown.picture, Picture::Scan(cue));
            assert_eq!(shown.room.unwrap().next, Some(area + 1));

            // The first turn is the user's choice; thereafter follow the arrow.
            heading += match (area == 0, turn, shown.picture) {
                (true, TurnDirection::Left, _) | (_, _, Picture::Scan(ScanCue::TurnLeft)) => 90.,
                (_, _, Picture::Scan(ScanCue::TurnRight)) => -90.,
                _ => panic!("missing turn arrow before area {}", area + 1),
            };
            point(&mut setup, 2_900, heading, 0.);
            point(&mut setup, 1_500, heading, 0.);
        }
        assert_eq!(setup.view().areas, [AreaOutcome::Done; 8]);
        assert_eq!(setup.view().turn, Some(turn));
        feed(
            &mut setup,
            at + 1,
            SetupInput::MapQuality {
                connection: host,
                values: [90; 8],
            },
        );
        feed(&mut setup, at + config.refine_wait_ms, SetupInput::Tick);
        let view = setup.view();
        assert_eq!(view.stage, Stage::Result);
        assert_eq!(view.result.unwrap().map_quality, MapQuality::Pass);
        assert_eq!(view.turn, Some(turn));
        assert_eq!(
            present(Language::Ja, &view, None).unwrap().picture,
            Picture::Result
        );
    }
}
