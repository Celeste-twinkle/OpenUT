//! Diagnostic-only detection of a raw headset jump near a SteamVR space event.

use std::collections::VecDeque;
use std::fmt;
use std::time::Duration;

use crate::fingerprint::{SpaceChangeCause, SpaceFingerprint};
use crate::origin_change::{
    OriginDelta, OriginDifference, rotation_angle, valid_pose, vertical_twist, wrap_angle,
};
use crate::{Pose, Quat, Vec3};

const GROUP_QUIET: Duration = Duration::from_secs(2);
const MARGIN: Duration = Duration::from_secs(1);
const MAX_GAP: Duration = Duration::from_millis(200);
const RECENT: Duration = Duration::from_secs(4);
const MAX_POSE_AGE: Duration = Duration::from_secs(10);
const RECENT_CAPACITY: usize = 4 * 60 + 1;

#[derive(Clone, Copy)]
struct Read {
    at: Duration,
    pose: Option<Pose>,
}

/// Timestamps are relative to the current SteamVR connection, not wall time.
/// Keep only recent reads and summarize a group as it grows, without collecting
/// a second raw motion recording.
#[derive(Default)]
pub struct SpaceSteps {
    recent: VecDeque<Read>,
    first_valid_at: Option<Duration>,
    group: Option<Group>,
}

impl SpaceSteps {
    /// Feed the HMD pose from an existing read, including an invalid HMD slot.
    pub fn record(&mut self, at: Duration, pose: Option<Pose>) {
        self.expire(at);
        let read = Read {
            at,
            pose: pose.and_then(valid_pose),
        };
        if read.pose.is_some() {
            self.first_valid_at.get_or_insert(at);
        }
        if self.recent.len() == RECENT_CAPACITY {
            self.recent.pop_front();
        }
        self.recent.push_back(read);
        if let Some(group) = &mut self.group {
            group.record(read);
        }
    }

    /// Group adjacent events strictly less than two seconds apart.
    pub fn event(
        &mut self,
        at: Duration,
        cause: SpaceChangeCause,
        before: Option<SpaceFingerprint>,
        after: Option<SpaceFingerprint>,
    ) -> Option<SpaceStepDiagnostic> {
        let closed = self.poll(at);
        let started_before_window = at
            .checked_sub(MARGIN)
            .zip(self.first_valid_at)
            .is_some_and(|(left_edge, first_valid)| first_valid <= left_edge);
        let group = self
            .group
            .get_or_insert_with(|| Group::new(at, cause, before, started_before_window));
        group.last = at;
        group.after = after;
        group.cause = cause;
        group.events = group.events.saturating_add(1);
        // If this event extended the observed window, recover the reads just
        // beyond its earlier end. A gap between adjacent events is under 2 s.
        for &read in &self.recent {
            group.record(read);
        }
        closed
    }

    /// Include a retry of a failed fingerprint read, without adding an event.
    pub fn fingerprint_retry(&mut self, fingerprint: SpaceFingerprint) {
        if let Some(group) = &mut self.group
            && group.after.is_none()
        {
            group.after = Some(fingerprint);
        }
    }

    pub fn poll(&mut self, now: Duration) -> Option<SpaceStepDiagnostic> {
        self.expire(now);
        if self
            .group
            .as_ref()
            .is_some_and(|group| now.saturating_sub(group.last) >= GROUP_QUIET)
        {
            return self.group.take().map(Group::diagnostic);
        }
        None
    }

    pub fn disconnect(&mut self) {
        self.recent.clear();
        self.first_valid_at = None;
        self.group = None;
    }

    fn expire(&mut self, now: Duration) {
        while self
            .recent
            .front()
            .is_some_and(|read| now.saturating_sub(read.at) > RECENT)
        {
            self.recent.pop_front();
        }
        if let Some(group) = &mut self.group
            && now.saturating_sub(group.first.saturating_sub(MARGIN)) > MAX_POSE_AGE
        {
            // Keep counting events, but discard the old pose anchors. An
            // exceptionally long group cannot be compared with full evidence.
            group.window = None;
        }
    }
}

struct Group {
    first: Duration,
    last: Duration,
    before: Option<SpaceFingerprint>,
    after: Option<SpaceFingerprint>,
    cause: SpaceChangeCause,
    events: usize,
    saw_read: bool,
    window: Option<Window>,
}

impl Group {
    fn new(
        at: Duration,
        cause: SpaceChangeCause,
        before: Option<SpaceFingerprint>,
        started_before_window: bool,
    ) -> Self {
        Self {
            first: at,
            last: at,
            before,
            after: None,
            cause,
            events: 0,
            saw_read: false,
            window: started_before_window.then(Window::default),
        }
    }

    fn record(&mut self, read: Read) {
        if self.first.saturating_sub(MARGIN) <= read.at
            && read.at <= self.last.saturating_add(MARGIN)
        {
            self.saw_read = true;
            if let Some(window) = &mut self.window {
                window.record(read, self.first);
            }
        }
    }

    fn diagnostic(self) -> SpaceStepDiagnostic {
        let origin = self
            .before
            .zip(self.after)
            .and_then(|(before, after)| OriginDelta::between(&before, &after));
        let mut line = SpaceStepDiagnostic {
            cause: self.cause,
            events: self.events,
            origin: origin.map(OriginDelta::difference),
            predicted_hmd_m: None,
            hmd: if self.saw_read { "unclear" } else { "no_hmd" },
            jump: None,
            result: "unclear",
        };
        let Some(window) = self
            .window
            .filter(|window| window.covers(self.first, self.last))
        else {
            return line;
        };
        let anchor = window.first_step.or(window.before_event);
        let Some(anchor) = anchor else {
            return line;
        };
        let jump_yaw = vertical_twist(window.rotation);
        let moved = (window.steps > 0).then(|| {
            let jumped_to = window.rotation.rotate(anchor) + window.translation;
            let distance = horizontal(jumped_to - anchor);
            (jumped_to, distance)
        });
        if moved.is_some_and(|(_, distance)| !distance.is_finite()) {
            return line;
        }
        line.hmd = if moved.is_some() {
            "raw_moved"
        } else {
            "raw_still"
        };
        line.jump = moved.map(|(_, horizontal_m)| JumpDiagnostic {
            count: window.steps,
            yaw_deg: jump_yaw.map(f64::to_degrees),
            horizontal_m,
            residual_m: None,
            residual_yaw_deg: None,
        });
        let Some(origin) = origin else {
            return line;
        };
        let predicted = origin.apply_position(anchor);
        let predicted_hmd_m = horizontal(predicted - anchor);
        if !predicted_hmd_m.is_finite() {
            return line;
        }
        line.predicted_hmd_m = Some(predicted_hmd_m);
        let mut matches_origin = false;
        if let Some(((jumped_to, _), jump)) = moved.zip(line.jump.as_mut()) {
            let distance = (predicted - jumped_to).norm();
            let yaw = origin
                .difference()
                .yaw_deg
                .zip(jump_yaw)
                .map(|(origin, jump)| wrap_angle(origin.to_radians() - jump).to_degrees().abs());
            jump.residual_m = distance.is_finite().then_some(distance);
            jump.residual_yaw_deg = yaw;
            matches_origin =
                distance <= 0.15 && origin.rotation_residual_degrees(window.rotation) <= 5.0;
        }
        line.result = if predicted_hmd_m < 0.30 && origin.rotation_degrees() < 30.0 {
            "small"
        } else if moved.is_none() {
            "case_a"
        } else if matches_origin {
            "case_b"
        } else {
            "mismatch"
        };
        line
    }
}

struct Window {
    read_at: Option<Duration>,
    first_at: Option<Duration>,
    previous: Option<(Duration, Pose)>,
    before_event: Option<Vec3>,
    first_step: Option<Vec3>,
    rotation: Quat,
    translation: Vec3,
    steps: usize,
    gap: bool,
}

impl Default for Window {
    fn default() -> Self {
        Self {
            read_at: None,
            first_at: None,
            previous: None,
            before_event: None,
            first_step: None,
            rotation: Quat::IDENTITY,
            translation: Vec3::ZERO,
            steps: 0,
            gap: false,
        }
    }
}

impl Window {
    fn record(&mut self, read: Read, first_event: Duration) {
        let Read { at, pose } = read;
        if self.read_at.is_some_and(|last| at <= last) {
            return;
        }
        self.read_at = Some(at);
        let Some(pose) = pose else {
            return;
        };
        self.first_at.get_or_insert(at);
        if at < first_event {
            self.before_event = Some(pose.position);
        }
        let Some((previous_at, previous)) = self.previous.replace((at, pose)) else {
            return;
        };
        let gap = at.saturating_sub(previous_at);
        if gap > MAX_GAP {
            self.gap = true;
            return;
        }
        let Some(turn) = (pose.rotation * previous.rotation.conjugate()).normalized() else {
            self.gap = true;
            return;
        };
        let elapsed = gap.as_secs_f64();
        if (pose.position - previous.position).norm() > 0.10 + 3.0 * elapsed
            || rotation_angle(turn).to_degrees() > 10.0 + 600.0 * elapsed
        {
            let shift = pose.position - turn.rotate(previous.position);
            let Some(rotation) = (turn * self.rotation).normalized() else {
                self.gap = true;
                return;
            };
            self.rotation = rotation;
            self.translation = turn.rotate(self.translation) + shift;
            self.first_step.get_or_insert(previous.position);
            self.steps = self.steps.saturating_add(1);
        }
    }

    fn covers(&self, first: Duration, last: Duration) -> bool {
        !self.gap
            && first >= MARGIN
            && self.before_event.is_some()
            && self
                .first_at
                .is_some_and(|at| at.saturating_sub(first - MARGIN) <= MAX_GAP)
            && self.previous.is_some_and(|(at, _)| {
                at > last && last.saturating_add(MARGIN).saturating_sub(at) <= MAX_GAP
            })
    }
}

fn horizontal(value: Vec3) -> f64 {
    value.x.hypot(value.z)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct JumpDiagnostic {
    count: usize,
    yaw_deg: Option<f64>,
    horizontal_m: f64,
    residual_m: Option<f64>,
    residual_yaw_deg: Option<f64>,
}

/// Scalar differences and labels only; safe to emit to the app log.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpaceStepDiagnostic {
    cause: SpaceChangeCause,
    events: usize,
    origin: Option<OriginDifference>,
    predicted_hmd_m: Option<f64>,
    hmd: &'static str,
    jump: Option<JumpDiagnostic>,
    result: &'static str,
}

impl fmt::Display for SpaceStepDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        struct Number(Option<f64>);
        impl fmt::Display for Number {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                match self.0 {
                    Some(value) => write!(f, "{value:.3}"),
                    None => f.write_str("unavailable"),
                }
            }
        }
        write!(
            f,
            "SteamVR space step: trigger={} events={} universe_same=",
            self.cause, self.events
        )?;
        match self.origin {
            Some(origin) => write!(f, "{}", origin.universe_same)?,
            None => f.write_str("unavailable")?,
        }
        write!(
            f,
            " origin_step_yaw_deg={} origin_step_tilt_deg={} predicted_hmd_m={} hmd={} steps={}",
            Number(self.origin.and_then(|origin| origin.yaw_deg)),
            Number(self.origin.map(|origin| origin.tilt_deg)),
            Number(self.predicted_hmd_m),
            self.hmd,
            self.jump.map_or(0, |jump| jump.count),
        )?;
        if let Some(jump) = self.jump {
            write!(
                f,
                " hmd_step_yaw_deg={} hmd_step_m={:.3}",
                Number(jump.yaw_deg),
                jump.horizontal_m
            )?;
            write!(
                f,
                " residual_m={} residual_yaw_deg={}",
                Number(jump.residual_m),
                Number(jump.residual_yaw_deg),
            )?;
        }
        write!(f, " result={}", self.result)
    }
}

#[cfg(test)]
mod tests;
