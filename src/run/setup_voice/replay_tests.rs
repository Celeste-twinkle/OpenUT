//! Replay tracker poses through Setup, the existing effect cues, and voice selection.

use std::collections::VecDeque;

use openut_core::event::PoseStatus;
use openut_dongle::record::TrackerLabel;
use openut_runtime::setup::scan::{ScanSettings, TurnDirection};
use openut_runtime::setup::{
    AreaOutcome, MapReport, Setup, SetupConfig, SetupConnection, SetupGate, SetupInput,
    SetupOutput, SetupView, Stage,
};
use openut_runtime::{ConnId, SendOutcome, Slot, Target};
use openut_space::{Quat, SignedAxis};

use super::{SetupVoice, VoiceCue};
use crate::run::setup_cue::{SetupCue, SetupCues};
use crate::run::setup_io::SetupVoiceControl;
use crate::voice::VoiceLine;

const HUB: &str = include_str!("../../../tests/fixtures/dongle/hub-setup-2026-12-05/host-pose.csv");
const RECOVERY: &str =
    include_str!("../../../tests/fixtures/dongle/k6-setup-2026-12-06/host-pose.csv");

struct Pose {
    at_ms: u64,
    orientation: Quat,
    status: PoseStatus,
}

fn read_poses(csv: &str) -> Vec<Pose> {
    csv.lines()
        .skip(1)
        .map(|row| {
            let mut fields = row.split(',');
            let (seconds, millis) = fields.next().unwrap().split_once('.').unwrap();
            assert_eq!(millis.len(), 3);
            let at_ms = seconds.parse::<u64>().unwrap() * 1_000 + millis.parse::<u64>().unwrap();
            let status = match fields.next().unwrap().parse::<u8>().unwrap() & 15 {
                2 => PoseStatus::Ok,
                3 => PoseStatus::Lost,
                4 => PoseStatus::RecentlyLost,
                other => PoseStatus::Other(i64::from(other)),
            };
            let [w, x, y, z] = std::array::from_fn(|_| fields.next().unwrap().parse().unwrap());
            let orientation = Quat::new(w, x, y, z).normalized().unwrap();
            Pose {
                at_ms,
                orientation,
                status,
            }
        })
        .collect()
}

// Design §4 maximum lengths stand in for the unavailable recordings.
fn duration(line: VoiceLine) -> Option<u64> {
    use VoiceLine::*;
    let ms = match line {
        Identify => 10_000,
        HoldStill | TurnComputerLeft | TurnComputerBehind | TurnComputerRight | StandUp => 4_000,
        Center | Saved | SaveUnknown => 8_000,
        CenterLevel | Resume | ScanFinished | Stopped => 5_000,
        Crouch => 3_700,
        ScanFirst => 7_000,
        ScanNext => 2_500,
        SwingUp | SwingDown | SwingLeft | SwingRight => 3_500,
        TurnLeft | TurnRight => 3_400,
        TrackingLost => 6_000,
    };
    Some(ms)
}

struct Replay {
    setup: Setup,
    host: SetupConnection,
    at_ms: u64,
    effects: SetupCues,
    voice: SetupVoice,
    voice_control: SetupVoiceControl,
    effect_log: Vec<(u64, SetupCue)>,
    voice_log: Vec<(u64, VoiceCue)>,
}

impl Replay {
    fn centered(config: SetupConfig, center_ms: u64, center: Quat) -> Self {
        let host = SetupConnection {
            target: Target {
                slot: Slot::new(0).unwrap(),
                label: TrackerLabel('A'),
            },
            conn: ConnId(1),
        };
        let mut replay = Self {
            setup: Setup::new(SetupConfig {
                settle_ms: 2,
                ..config
            }),
            host,
            at_ms: 0,
            effects: SetupCues::default(),
            voice: SetupVoice::default(),
            voice_control: SetupVoiceControl::new(true),
            effect_log: Vec::new(),
            voice_log: Vec::new(),
        };
        // The CSV's first meaningful input is the center-button pose. Bootstrap
        // the earlier stages with one synthetic connection and acknowledged commands.
        replay.feed(
            0,
            SetupInput::Gate(SetupGate {
                feature_enabled: true,
                dongle_present: true,
                hub_running: false,
            }),
        );
        replay.feed(1, SetupInput::Connected(host));
        replay.pose(2, center, PoseStatus::Ok);
        replay.feed(3, SetupInput::Start);
        replay.feed(4, SetupInput::Button(host));
        replay.feed(
            5,
            SetupInput::Map {
                connection: host,
                report: MapReport::Status(2),
            },
        );
        replay.pose(6, center, PoseStatus::Ok);
        replay.feed(8, SetupInput::Tick);
        assert_eq!(replay.view().stage, Stage::Center);
        replay.pose(center_ms, center, PoseStatus::Ok);
        replay.feed(center_ms, SetupInput::Button(host));
        assert_eq!(replay.view().stage, Stage::LowIntro);
        replay
    }

    fn feed(&mut self, at_ms: u64, input: SetupInput) {
        assert!(at_ms >= self.at_ms, "out-of-order pose at {at_ms} ms");
        self.at_ms = at_ms;
        let mut inputs = VecDeque::from([input]);
        while let Some(input) = inputs.pop_front() {
            let before = self.view();
            let outputs = self.setup.apply(at_ms, input);
            let after = self.view();
            self.effects.emit(at_ms, before, after, |cue| {
                self.effect_log.push((at_ms, cue))
            });
            if let Some(cue) = self.voice.update(
                at_ms,
                before,
                after,
                self.voice_control.snapshot(),
                duration,
            ) {
                self.voice_log.push((at_ms, cue));
            }
            for output in outputs {
                if let SetupOutput::Send(send) = output {
                    // Intents are replayed in order without opening a device.
                    inputs.push_back(SetupInput::SendResult {
                        seq: send.seq,
                        outcome: SendOutcome::Sent,
                    });
                }
            }
        }
    }

    fn pose(&mut self, at_ms: u64, orientation: Quat, status: PoseStatus) {
        self.feed(
            at_ms,
            SetupInput::Pose {
                connection: self.host,
                status,
                orientation: Some(orientation),
            },
        );
    }

    fn view(&self) -> SetupView {
        self.setup.view()
    }

    fn play_csv_until(&mut self, poses: Vec<Pose>, end: impl Fn(SetupView) -> bool) {
        let start = self.at_ms;
        for pose in poses.into_iter().filter(|pose| pose.at_ms >= start) {
            self.pose(pose.at_ms, pose.orientation, pose.status);
            if end(self.view()) {
                return;
            }
        }
    }

    fn requests(&self) -> impl Iterator<Item = (u64, VoiceLine, u64)> + '_ {
        self.voice_log.iter().filter_map(|&(at, cue)| match cue {
            VoiceCue::Say { line, wait } => {
                Some((at, line, u64::try_from(wait.as_millis()).unwrap()))
            }
            VoiceCue::Hush => None,
        })
    }

    fn started(&self) -> Vec<VoiceLine> {
        // A new Say or Hush replaces a waiting clip. At the same timestamp,
        // the command replaces it before its first sample. No audio is loaded.
        let mut started = Vec::new();
        let mut pending = None;
        for &(at, cue) in &self.voice_log {
            if let Some((start, line)) = pending
                && start < at
            {
                started.push(line);
            }
            pending = match cue {
                VoiceCue::Say { line, wait } => {
                    Some((at + u64::try_from(wait.as_millis()).unwrap(), line))
                }
                VoiceCue::Hush => None,
            };
        }
        if let Some((start, line)) = pending
            && start <= self.at_ms
        {
            started.push(line);
        }
        started
    }
}

fn finished_area_effects() -> impl Iterator<Item = SetupCue> {
    std::iter::once(SetupCue::AreaStarted)
        .chain((1..=7).map(SetupCue::Mark))
        .chain(std::iter::once(SetupCue::AreaDone))
}

#[test]
fn recorded_scan_respects_saved_voice_choices_and_keeps_all_effects() -> std::io::Result<()> {
    let at_ms = 48_990;
    let poses = read_poses(HUB);
    let center = poses
        .iter()
        .find(|pose| pose.at_ms >= at_ms)
        .unwrap()
        .orientation;
    let mut reference = Replay::centered(SetupConfig::default(), at_ms, center);
    let mut changed = Replay::centered(SetupConfig::default(), at_ms, center);
    let directory = crate::paths::TestDirectory::new()?;
    let config = directory.0.join("config.toml");

    let before = changed.voice_log.len();
    changed.voice_control.select(Some(&config), false)?;
    let next = |view: SetupView| view.area.is_some_and(|area| area.index == 1);
    for replay in [&mut reference, &mut changed] {
        replay.feed(at_ms + 1, SetupInput::Tick);
        replay.play_csv_until(read_poses(HUB), next);
        assert!(next(replay.view()));
    }
    assert_eq!(&changed.voice_log[before..], &[(at_ms + 1, VoiceCue::Hush)]);

    let turned_on = changed.at_ms;
    changed.voice_control.select(Some(&config), true)?;
    for replay in [&mut reference, &mut changed] {
        replay.play_csv_until(read_poses(HUB), |view| view.stage == Stage::Refining);
        assert_eq!(replay.view().stage, Stage::Refining);
    }
    assert!(changed.requests().any(|(at, _, _)| at > turned_on));
    assert_eq!(changed.effect_log, reference.effect_log);
    Ok(())
}

#[test]
fn recorded_hub_setup_starts_seventeen_scan_lines_without_reminders() {
    use VoiceLine::*;
    let poses = read_poses(HUB);
    let center = poses
        .iter()
        .find(|pose| pose.at_ms >= 48_990)
        .unwrap()
        .orientation;
    let mut replay = Replay::centered(SetupConfig::default(), 48_990, center);
    // The acceptance interval ends at scan_finished. The pose fixture does
    // not replay the Refine/Save responses that would follow in the full flow.
    replay.play_csv_until(poses, |view| view.stage == Stage::Refining);
    assert_eq!(replay.view().stage, Stage::Refining);
    replay.feed(replay.at_ms + 800, SetupInput::Tick);

    let expected = [
        Crouch,
        ScanFirst,
        TurnRight,
        ScanNext,
        TurnRight,
        ScanNext,
        TurnRight,
        ScanNext,
        StandUp,
        ScanNext,
        TurnRight,
        ScanNext,
        TurnRight,
        ScanNext,
        TurnRight,
        ScanNext,
        ScanFinished,
    ];
    let scan_lines = |lines: Vec<VoiceLine>| {
        lines
            .into_iter()
            .skip_while(|&line| line != Crouch)
            .collect::<Vec<_>>()
    };
    assert_eq!(scan_lines(replay.started()), expected);
    assert_eq!(
        scan_lines(replay.requests().map(|(_, line, _)| line).collect()),
        expected
    );
    assert_eq!(replay.view().areas, [AreaOutcome::Done; 8]);
    assert!(
        replay
            .effect_log
            .iter()
            .map(|&(_, cue)| cue)
            .eq((0..8).flat_map(|_| finished_area_effects()))
    );
}

#[test]
fn recorded_recovery_announces_resume_once_when_the_next_area_also_starts() {
    use SetupCue::{AreaStarted, TrackingLost as LostEffect, TrackingRestored};
    use VoiceLine::{Resume, TrackingLost};
    let poses = read_poses(RECOVERY);
    let center = poses
        .iter()
        .find(|pose| pose.at_ms == 116_725)
        .unwrap()
        .orientation;
    let mut replay = Replay::centered(SetupConfig::default(), 116_729, center);
    // Continue with the recorded poses after the real cancellation at 208.928 s
    // to exercise the fourth return at 212.100 s without opening a device.
    replay.play_csv_until(poses, |_| false);

    let lines = replay.started();
    assert_eq!(
        lines.iter().filter(|&&line| line == TrackingLost).count(),
        4
    );
    assert_eq!(lines.iter().filter(|&&line| line == Resume).count(), 4);
    assert_eq!(
        replay
            .requests()
            .filter(|&(at, _, _)| at == 182_341)
            .collect::<Vec<_>>(),
        [(182_341, Resume, 900)]
    );
    assert_eq!(
        replay
            .effect_log
            .iter()
            .filter(|&&(at, _)| at == 182_341)
            .copied()
            .collect::<Vec<_>>(),
        [(182_341, AreaStarted)]
    );
    assert!(
        replay
            .effect_log
            .iter()
            .map(|&(_, cue)| cue)
            .eq(finished_area_effects()
                .chain(finished_area_effects())
                .chain([
                    LostEffect,
                    AreaStarted,
                    LostEffect,
                    TrackingRestored,
                    LostEffect,
                    TrackingRestored,
                    LostEffect,
                    TrackingRestored
                ]),)
    );
}

fn looking(left_deg: f64, up_deg: f64) -> Quat {
    let (sin, cos) = (-up_deg.to_radians() * 0.5).sin_cos();
    Quat::yaw(left_deg.to_radians()) * Quat::new(cos, sin, 0.0, 0.0)
}

fn synthetic_pose(replay: &mut Replay, elapsed_ms: u64, left_deg: f64, up_deg: f64) {
    replay.pose(
        replay.at_ms + elapsed_ms,
        looking(left_deg, up_deg),
        PoseStatus::Ok,
    );
}

fn synthetic_swings(replay: &mut Replay, area: u8, heading: f64) {
    for _ in 0..2 {
        for (left, up) in [(0.0, 90.0), (0.0, -90.0), (90.0, 0.0), (-90.0, 0.0)] {
            synthetic_pose(replay, 2_000, heading, 0.0);
            synthetic_pose(replay, 2_000, heading + left, up);
            synthetic_pose(replay, 200, heading + left, up);
        }
    }
    let view = replay.view();
    assert_eq!(view.area.unwrap().index, area);
    assert_eq!(view.marks, [2; 4]);
    assert!(view.area_done);
}

fn synthetic_first_area() -> Replay {
    let config = SetupConfig {
        scan: ScanSettings {
            camera_axis: SignedAxis::PosZ,
            ..ScanSettings::default()
        }
        .try_into()
        .unwrap(),
        ..SetupConfig::default()
    };
    let mut replay = Replay::centered(config, 10_000, Quat::IDENTITY);
    synthetic_pose(&mut replay, 1, 0.0, 0.0);
    synthetic_pose(&mut replay, 3_999, 0.0, 0.0);
    replay
}

#[test]
fn unstable_tracking_never_starts_a_clip_until_tracking_settles() {
    use VoiceLine::{Crouch, ScanFirst, TrackingLost};

    let mut replay = synthetic_first_area();
    let first_loss = 15_000;
    replay.pose(first_loss, Quat::IDENTITY, PoseStatus::RecentlyLost);
    let before_flapping = replay.started();
    assert!(before_flapping.ends_with(&[Crouch, ScanFirst]));

    for cycle in 0..6 {
        let lost = first_loss + cycle * 1_000;
        if cycle != 0 {
            replay.pose(lost, Quat::IDENTITY, PoseStatus::RecentlyLost);
            assert_eq!(replay.voice_log.last(), Some(&(lost, VoiceCue::Hush)));
        }
        replay.feed(lost + 499, SetupInput::Tick);
        assert!(replay.view().lost.is_none());
        replay.feed(lost + 500, SetupInput::Tick);
        assert_eq!(
            replay.requests().last(),
            Some((lost + 500, TrackingLost, 500))
        );
        replay.pose(lost + 600, Quat::IDENTITY, PoseStatus::Ok);
        assert!(replay.view().lost.is_none());
        assert_eq!(replay.requests().last(), Some((lost + 600, ScanFirst, 900)));
        assert_eq!(replay.started(), before_flapping);
    }
    replay.feed(21_499, SetupInput::Tick);
    assert_eq!(replay.started(), before_flapping);
    replay.feed(21_500, SetupInput::Tick);
    assert_eq!(
        replay.started().strip_prefix(before_flapping.as_slice()),
        Some([ScanFirst].as_slice())
    );
}

#[test]
fn following_the_spoken_direction_after_the_first_left_turn_starts_all_eight_areas() {
    let mut replay = synthetic_first_area();
    let mut heading = 0.0;
    for area in 0..8 {
        let view = replay.view();
        assert_eq!(view.area.unwrap().index, area);
        assert!(!view.area_done, "area {area} has actually started");
        assert_eq!(view.turn, (area != 0).then_some(TurnDirection::Left));
        synthetic_swings(&mut replay, area, heading);
        if area == 7 {
            break;
        }
        if area == 3 {
            assert_eq!(replay.view().stage, Stage::HighIntro);
            heading = 0.0;
            synthetic_pose(&mut replay, 2_900, heading, 0.0);
            synthetic_pose(&mut replay, 2_000, heading, 0.0);
            continue;
        }
        let (_, instruction, wait) = replay.requests().last().unwrap();
        assert_eq!(wait, 800);
        if area == 0 {
            // The first instruction assumes right; the user can choose left.
            assert_eq!(instruction, VoiceLine::TurnRight);
            heading = 90.0;
        } else {
            assert_eq!(instruction, VoiceLine::TurnLeft);
            heading += match instruction {
                VoiceLine::TurnLeft => 90.0,
                VoiceLine::TurnRight => -90.0,
                _ => panic!("missing turn instruction before area {}", area + 1),
            };
        }
        synthetic_pose(&mut replay, 2_900, heading, 0.0);
        synthetic_pose(&mut replay, 1_500, heading, 0.0);
    }
    assert_eq!(replay.view().stage, Stage::Refining);
    assert_eq!(replay.view().areas, [AreaOutcome::Done; 8]);
}
