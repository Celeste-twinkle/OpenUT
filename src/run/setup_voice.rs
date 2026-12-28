//! Decide what to say from setup snapshots, independently of playback and effects.

use std::time::Duration;

use openut_runtime::setup::scan::TurnDirection;
use openut_runtime::setup::{Saving, SetupHint, SetupView, Stage};

use crate::voice::VoiceLine;

#[cfg(test)]
mod replay_tests;
#[cfg(test)]
mod tests;

const SHORT_WAIT_MS: u64 = 150;
const LOST_WAIT_MS: u64 = 500;
const AREA_START_WAIT_MS: u64 = 600;
const AREA_END_WAIT_MS: u64 = 800;
const RESTORED_WAIT_MS: u64 = 900;
const ACTION_REMINDER_MS: u64 = 15_000;
const SWING_REMINDER_MS: u64 = 8_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum VoiceCue {
    Say { line: VoiceLine, wait: Duration },
    Hush,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Scene {
    Quiet,
    Stopped,
    Lost,
    Identify,
    HoldStill,
    Center,
    Crouch,
    StandUp,
    Turn(u8),
    Swing(u8),
    Waiting,
    Saved,
    SaveUnknown,
}

impl Scene {
    fn from_view(view: SetupView) -> Self {
        if view.stage == Stage::Idle || view.cancelled {
            return Self::Quiet;
        }
        if view.failure.is_some() {
            return Self::Stopped;
        }
        if view.lost.is_some() {
            return Self::Lost;
        }
        match view.stage {
            Stage::Idle => Self::Quiet,
            Stage::Identify => Self::Identify,
            Stage::Starting => Self::HoldStill,
            Stage::Center => Self::Center,
            Stage::LowIntro => Self::Crouch,
            Stage::HighIntro => Self::StandUp,
            Stage::LowScan | Stage::HighScan => match view.area.map(|area| area.index) {
                Some(index @ (0..=2 | 4..=6)) if view.area_done => Self::Turn(index + 1),
                Some(index @ 0..=7) if !view.area_done => Self::Swing(index),
                _ => Self::Quiet,
            },
            Stage::SaveUnconfirmed if view.saving == Some(Saving::Unknown) => Self::SaveUnknown,
            Stage::Refining | Stage::Result | Stage::Saving | Stage::SaveUnconfirmed => {
                Self::Waiting
            }
            Stage::Done => Self::Saved,
        }
    }

    fn initial(self, view: SetupView) -> Option<(VoiceLine, u64)> {
        use VoiceLine as Line;
        Some(match self {
            Self::Quiet => return None,
            Self::Stopped => (Line::Stopped, SHORT_WAIT_MS),
            Self::Lost => (Line::TrackingLost, LOST_WAIT_MS),
            Self::Identify => (Line::Identify, SHORT_WAIT_MS),
            Self::HoldStill => (Line::HoldStill, SHORT_WAIT_MS),
            Self::Center => (Line::Center, SHORT_WAIT_MS),
            Self::Crouch => (Line::Crouch, SHORT_WAIT_MS),
            Self::StandUp => (Line::StandUp, AREA_END_WAIT_MS),
            Self::Turn(_) => (
                if view.turn == Some(TurnDirection::Left) {
                    Line::TurnLeft
                } else {
                    Line::TurnRight
                },
                AREA_END_WAIT_MS,
            ),
            Self::Swing(0) => (Line::ScanFirst, AREA_START_WAIT_MS),
            Self::Swing(_) => (Line::ScanNext, AREA_START_WAIT_MS),
            Self::Waiting if view.stage == Stage::Refining => {
                (Line::ScanFinished, AREA_END_WAIT_MS)
            }
            Self::Waiting => return None,
            Self::Saved => (Line::Saved, SHORT_WAIT_MS),
            Self::SaveUnknown => (Line::SaveUnknown, SHORT_WAIT_MS),
        })
    }

    fn restored(self, view: SetupView, heard_first_scan: bool) -> Option<(VoiceLine, u64)> {
        use VoiceLine as Line;
        match self {
            Self::Swing(0) if !heard_first_scan => Some((Line::ScanFirst, RESTORED_WAIT_MS)),
            Self::Swing(_) => Some((Line::Resume, RESTORED_WAIT_MS)),
            Self::Turn(next) => Some((computer_turn(next, view.turn), RESTORED_WAIT_MS)),
            Self::Stopped | Self::Saved | Self::SaveUnknown | Self::Quiet => self.initial(view),
            _ => self.initial(view).map(|(line, _)| (line, RESTORED_WAIT_MS)),
        }
    }
}

fn computer_turn(next: u8, turn: Option<TurnDirection>) -> VoiceLine {
    use VoiceLine as Line;
    match (next, turn == Some(TurnDirection::Left)) {
        (1 | 5, false) | (3 | 7, true) => Line::TurnComputerLeft,
        (1 | 5, true) | (3 | 7, false) => Line::TurnComputerRight,
        _ => Line::TurnComputerBehind,
    }
}

struct Scheduled {
    line: VoiceLine,
    ends_at: u64,
    recovery_starts_at: Option<u64>,
}

#[derive(Default)]
pub(super) struct SetupVoice {
    scheduled: Option<Scheduled>,
    last_at_ms: u64,
    heard_first_scan: bool,
    stopped_announced: bool,
    deferred_recovery: bool,
    quiet_since: Option<u64>,
    repeats: u8,
    area: Option<u8>,
    last_direction: Option<usize>,
}

impl SetupVoice {
    /// Call once per applied setup input, including ticks. The caller supplies
    /// language and setting availability, and the durations of that language's clips.
    pub(super) fn update(
        &mut self,
        at_ms: u64,
        before: SetupView,
        after: SetupView,
        enabled: bool,
        duration_ms: impl Fn(VoiceLine) -> Option<u64>,
    ) -> Option<VoiceCue> {
        // Queued tracker reports can have older timestamps than the latest tick.
        let at_ms = at_ms.max(self.last_at_ms);
        self.last_at_ms = at_ms;
        if self
            .scheduled
            .as_ref()
            .is_some_and(|clip| at_ms >= clip.ends_at)
            && let Some(clip) = self.scheduled.take()
        {
            self.note_progress(clip.ends_at);
            self.heard_first_scan |= clip.line == VoiceLine::ScanFirst;
        }

        let previous = Scene::from_view(before);
        let scene = Scene::from_view(after);
        let changed = previous != scene;
        if changed || self.quiet_since.is_none() {
            self.quiet_since = Some(at_ms);
            self.repeats = 0;
        }
        if changed && scene == Scene::Identify {
            // Restart can go from a stopped or saved attempt straight to Identify.
            self.heard_first_scan = false;
            self.stopped_announced = false;
        }
        self.observe_marks(at_ms, before, after);

        if after.stage == Stage::Idle || after.cancelled {
            let had_voice = self.scheduled.is_some();
            *self = Self {
                last_at_ms: at_ms,
                ..Self::default()
            };
            return (had_voice || (enabled && changed)).then_some(VoiceCue::Hush);
        }
        if !enabled {
            self.deferred_recovery = false;
            return self.hush();
        }
        if scene == Scene::Center && after.center_rejected {
            self.deferred_recovery = false;
            return self.say(at_ms, VoiceLine::CenterLevel, SHORT_WAIT_MS, duration_ms);
        }
        if changed {
            self.deferred_recovery = false;
            if scene == Scene::Stopped && self.stopped_announced {
                return self.hush();
            }
            // Recovery owns this transition, even when it also starts an area.
            let prompt = if previous == Scene::Lost {
                scene.restored(after, self.heard_first_scan)
            } else {
                scene.initial(after)
            };
            let Some((line, wait)) = prompt else {
                return self.hush();
            };
            let cue = self.say(at_ms, line, wait, duration_ms);
            self.stopped_announced |=
                line == VoiceLine::Stopped && matches!(cue, Some(VoiceCue::Say { .. }));
            return cue;
        }

        // The raw tracking hint arrives before `lost` becomes visible. If a new loss
        // starts while recovery speech is still waiting, cancel it now: the next
        // visible loss can coincide exactly with the audio thread's start time.
        if after.hint == Some(SetupHint::TrackingLost)
            && (self.deferred_recovery
                || self
                    .scheduled
                    .as_ref()
                    .and_then(|clip| clip.recovery_starts_at)
                    .is_some_and(|starts_at| at_ms < starts_at))
        {
            self.deferred_recovery = true;
            return self.hush();
        }
        if std::mem::take(&mut self.deferred_recovery) {
            let (line, wait) = scene.restored(after, self.heard_first_scan)?;
            return self.say(at_ms, line, wait, duration_ms);
        }

        let silence = at_ms.saturating_sub(self.quiet_since.unwrap_or(at_ms));
        if self.scheduled.is_some() {
            return None;
        }
        if matches!(scene, Scene::Swing(_)) {
            if silence < SWING_REMINDER_MS {
                return None;
            }
            let (direction, line) = self.remaining_direction(after.marks)?;
            let cue = self.say(at_ms, line, 0, duration_ms);
            if cue.is_some() {
                self.last_direction = Some(direction);
            }
            return cue;
        }
        if silence < ACTION_REMINDER_MS || self.repeats >= 2 {
            return None;
        }
        let line = match scene {
            Scene::Turn(next) => computer_turn(next, after.turn),
            Scene::Identify | Scene::HoldStill | Scene::Center | Scene::Crouch | Scene::StandUp => {
                scene.initial(after)?.0
            }
            _ => return None,
        };
        let cue = self.say(at_ms, line, 0, duration_ms);
        if cue.is_some() {
            self.repeats += 1;
        }
        cue
    }

    fn observe_marks(&mut self, at_ms: u64, before: SetupView, after: SetupView) {
        let area = after.area.map(|area| area.index);
        if self.area != area {
            self.area = area;
            self.last_direction = None;
        }
        if area.is_none() {
            return;
        }
        let previous = if before.area == after.area {
            before.marks
        } else {
            [0; 4]
        };
        let mut additions = after
            .marks
            .iter()
            .zip(previous)
            .enumerate()
            .filter_map(|(index, (&count, old))| (count > old).then_some(index));
        if let Some(first) = additions.next() {
            self.last_direction = Some(if additions.next().is_some() {
                // Timer mode adds several marks in order during one update.
                let count: usize = after.marks.iter().copied().map(usize::from).sum();
                (count - 1) % after.marks.len()
            } else {
                first
            });
            self.note_progress(at_ms);
        }
    }

    fn note_progress(&mut self, at_ms: u64) {
        self.quiet_since = Some(self.quiet_since.map_or(at_ms, |old| old.max(at_ms)));
    }

    fn remaining_direction(&self, marks: [u8; 4]) -> Option<(usize, VoiceLine)> {
        use VoiceLine as Line;
        let lines = [
            Line::SwingUp,
            Line::SwingDown,
            Line::SwingLeft,
            Line::SwingRight,
        ];
        let first = self
            .last_direction
            .map_or(0, |direction| (direction + 1) % lines.len());
        (0..lines.len())
            .map(|step| (first + step) % lines.len())
            .find_map(|index| (marks[index] < 2).then_some((index, lines[index])))
    }

    fn say(
        &mut self,
        at_ms: u64,
        line: VoiceLine,
        wait_ms: u64,
        duration_ms: impl Fn(VoiceLine) -> Option<u64>,
    ) -> Option<VoiceCue> {
        let Some(duration) = duration_ms(line) else {
            return self.hush();
        };
        let starts_at = at_ms.saturating_add(wait_ms);
        self.scheduled = Some(Scheduled {
            line,
            ends_at: starts_at.saturating_add(duration),
            recovery_starts_at: (wait_ms == RESTORED_WAIT_MS).then_some(starts_at),
        });
        Some(VoiceCue::Say {
            line,
            wait: Duration::from_millis(wait_ms),
        })
    }

    fn hush(&mut self) -> Option<VoiceCue> {
        self.scheduled.take().map(|_| VoiceCue::Hush)
    }
}
