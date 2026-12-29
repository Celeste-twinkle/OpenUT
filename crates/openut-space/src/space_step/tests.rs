use super::*;

const RESET: SpaceChangeCause = SpaceChangeCause::StandingZeroPoseReset;
const UNIVERSE: SpaceChangeCause = SpaceChangeCause::ChaperoneUniverseHasChanged;

fn at(frame: u32) -> Duration {
    Duration::from_secs_f64(f64::from(frame) / 60.0)
}

fn rigid(x: f64, y: f64, z: f64, yaw: f64) -> Pose {
    Pose {
        position: Vec3::new(x, y, z),
        rotation: Quat::yaw(yaw.to_radians()),
    }
}

fn transform(delta: Pose, pose: Pose) -> Pose {
    Pose {
        position: delta.rotation.rotate(pose.position) + delta.position,
        rotation: delta.rotation * pose.rotation,
    }
}

fn fp(universe: u64, pose: Pose) -> Option<SpaceFingerprint> {
    SpaceFingerprint::new(universe, pose, None)
}

fn base() -> Pose {
    rigid(7.654_321, 1.567_890, -4.876_543, 19.0)
}

fn origin() -> Pose {
    rigid(0.0, 0.0, 0.0, 0.0)
}

fn play(
    events: &[(u32, SpaceChangeCause, Option<SpaceFingerprint>)],
    head: impl Fn(u32) -> Option<Option<Pose>>,
) -> Vec<SpaceStepDiagnostic> {
    let mut steps = SpaceSteps::default();
    let mut previous = fp(123_456_789, origin());
    let mut lines = Vec::new();
    for frame in 0..=600 {
        let time = at(frame);
        for &(_, cause, next) in events.iter().filter(|&&(f, _, _)| f == frame) {
            if let Some(line) = steps.event(time, cause, previous, next) {
                lines.push(line);
            }
            previous = next;
        }
        if let Some(read) = head(frame) {
            steps.record(time, read);
        }
        if let Some(line) = steps.poll(time) {
            lines.push(line);
        }
    }
    lines
}

#[test]
fn steady_hmd_and_matching_jump_are_distinguished_without_exposing_raw_values() {
    let delta = rigid(0.5, 0.0, 0.16, -42.0);
    let event = [(150, RESET, fp(987_654_321, delta))];
    let still = &play(&event, |_| Some(Some(base())))[0];
    assert_eq!((still.hmd, still.result), ("raw_still", "case_a"));
    assert!(still.jump.is_none());
    assert!(!still.to_string().contains("hmd_step_"));

    // Native events are polled after the physical jump, here by 200 ms.
    let moved = &play(&event, |n| {
        Some(Some(if n >= 138 {
            transform(delta, base())
        } else {
            base()
        }))
    })[0];
    assert_eq!((moved.hmd, moved.result), ("raw_moved", "case_b"));
    let jump = moved.jump.unwrap();
    assert_eq!(jump.count, 1);
    assert!(jump.residual_m.unwrap() < 1e-12);
    assert!(jump.residual_yaw_deg.unwrap() < 1e-12);
    let line = moved.to_string();
    for part in [
        "SteamVR space step: trigger=StandingZeroPoseReset events=1 universe_same=false",
        "origin_step_yaw_deg=-42.000",
        "origin_step_tilt_deg=0.000",
        "predicted_hmd_m=",
        "hmd=raw_moved steps=1 hmd_step_yaw_deg=-42.000",
        "residual_m=0.000 residual_yaw_deg=0.000 result=case_b",
    ] {
        assert!(line.contains(part), "{line}");
    }
    for secret in [
        "123456789",
        "987654321",
        "7.654321",
        "1.567890",
        "-4.876543",
        "hash",
    ] {
        assert!(!line.contains(secret), "{line}");
    }
}

#[test]
fn nearby_reads_use_the_first_origin_and_compose_jumps_in_time_order() {
    let first = rigid(0.36, 0.0, 0.18, 39.0);
    let second = rigid(-0.26, 0.0, 0.75, -85.0);
    let total = transform(second, first);
    let events = [
        (120, RESET, fp(123_456_789, first)),
        (150, UNIVERSE, fp(987_654_321, total)),
    ];
    for one_jump in [false, true] {
        let lines = play(&events, |frame| {
            let raw = if frame >= 148 {
                transform(total, base())
            } else if !one_jump && frame >= 118 {
                transform(first, base())
            } else {
                base()
            };
            Some(Some(raw))
        });
        let [line] = lines.as_slice() else {
            panic!("one group: {lines:?}")
        };
        assert_eq!(line.events, 2);
        assert_eq!(line.cause, UNIVERSE);
        assert_eq!(line.hmd, "raw_moved");
        assert_eq!(line.result, "case_b");
        assert_eq!(line.jump.unwrap().count, if one_jump { 1 } else { 2 });
        assert!(line.jump.unwrap().residual_m.unwrap() < 1e-12);
    }
}

#[test]
fn additional_event_recovers_samples_beyond_the_original_window() {
    let delta = rigid(0.6, 0.0, 0.17, 55.0);
    let events = [
        (120, RESET, fp(123_456_789, origin())),
        (230, RESET, fp(987_654_321, delta)),
    ];
    // This jump is after the first event's +1 s limit but still relevant after
    // the next event extends the same group; an exact 2 s separation would close it.
    let lines = play(&events, |frame| {
        Some(Some(if frame >= 207 {
            transform(delta, base())
        } else {
            base()
        }))
    });
    assert_eq!(lines.len(), 1);
    assert_eq!((lines[0].result, lines[0].events), ("case_b", 2));
}

#[test]
fn mismatched_steps_gaps_and_small_origin_changes_are_reported() {
    let delta = rigid(0.5, 0.0, 0.6, 49.0);
    let events = [(150, RESET, fp(123_456_789, delta))];
    let wrong = rigid(-0.4, 0.0, -0.5, -55.0);
    let bad = play(&events, |n| {
        Some(Some(if n >= 150 {
            transform(wrong, base())
        } else {
            base()
        }))
    });
    assert_eq!((bad[0].hmd, bad[0].result), ("raw_moved", "mismatch"));
    let gapped = play(&events, |n| {
        Some(if (140..=158).contains(&n) {
            None
        } else {
            Some(base())
        })
    });
    assert_eq!((gapped[0].hmd, gapped[0].result), ("unclear", "unclear"));
    let small = play(
        &[(150, RESET, fp(123_456_789, rigid(0.2, 0.0, 0.1, 0.0)))],
        |_| Some(Some(base())),
    );
    assert_eq!((small[0].hmd, small[0].result), ("raw_still", "small"));
}

#[test]
fn ordinary_fast_motion_never_counts_as_a_jump() {
    let events = [(150, RESET, fp(123_456_789, rigid(0.8, 0.0, 0.0, 45.0)))];
    for do_yaw in [false, true] {
        let lines = play(&events, |frame| {
            let t = at(frame.saturating_sub(138)).as_secs_f64();
            Some(Some(if do_yaw {
                rigid(0.0, 1.5, -0.5, (400.0 * t).min(160.0))
            } else {
                rigid(2.0 * t, 1.5, -0.5, 0.0)
            }))
        });
        assert_eq!((lines[0].hmd, lines[0].result), ("raw_still", "case_a"));
        assert!(lines[0].jump.is_none());
    }
}

#[test]
fn matching_position_and_yaw_do_not_hide_an_opposite_tilt() {
    let x_rotation = |degrees: f64| {
        let (sine, cosine) = (degrees.to_radians() * 0.5).sin_cos();
        Pose {
            position: Vec3::ZERO,
            rotation: Quat::new(cosine, sine, 0.0, 0.0),
        }
    };
    let event = [(150, RESET, fp(123_456_789, x_rotation(90.0)))];
    let lines = play(&event, |frame| {
        Some(Some(x_rotation(if frame >= 148 { -90.0 } else { 0.0 })))
    });
    let report = lines[0];
    assert_eq!((report.hmd, report.result), ("raw_moved", "mismatch"));
    assert_eq!(report.jump.unwrap().residual_m, Some(0.0));
    assert_eq!(report.jump.unwrap().residual_yaw_deg, Some(0.0));
}

#[test]
fn absent_reads_short_startup_and_missing_fingerprints_remain_distinct() {
    let next = fp(987_654_321, rigid(0.8, 0.0, 0.0, 45.0));
    let no_reads = play(&[(150, RESET, next)], |_| None);
    assert_eq!((no_reads[0].hmd, no_reads[0].result), ("no_hmd", "unclear"));

    // This event has recordings on both sides, but not a full second before it.
    let startup = play(&[(51, RESET, next)], |_| Some(Some(base())));
    assert_eq!((startup[0].hmd, startup[0].result), ("unclear", "unclear"));
    let late_first_read = play(&[(66, RESET, next)], |frame| {
        (frame >= 13).then(|| Some(base()))
    });
    assert_eq!(
        (late_first_read[0].hmd, late_first_read[0].result),
        ("unclear", "unclear")
    );

    let unavailable = play(&[(150, RESET, None)], |_| Some(Some(base())));
    assert_eq!(
        (unavailable[0].hmd, unavailable[0].result),
        ("raw_still", "unclear")
    );
    assert!(unavailable[0].to_string().contains(
        "universe_same=unavailable origin_step_yaw_deg=unavailable origin_step_tilt_deg=unavailable predicted_hmd_m=unavailable"
    ));
}

#[test]
fn exact_two_seconds_closes_the_group_and_disconnect_discards_pending_reads() {
    let next = fp(123_456_789, rigid(0.4, 0.0, 0.0, 45.0));
    let lines = play(&[(120, RESET, next), (240, UNIVERSE, next)], |_| {
        Some(Some(base()))
    });
    assert_eq!(lines.len(), 2);
    assert_eq!((lines[0].events, lines[1].events), (1, 1));
    let mut steps = SpaceSteps::default();
    steps.record(at(10), Some(base()));
    steps.event(at(100), RESET, None, next);
    steps.disconnect();
    assert!(steps.poll(at(300)).is_none());
    assert!(steps.recent.is_empty());
}

#[test]
fn indefinitely_chained_events_cannot_retain_old_pose_anchors() {
    let mut steps = SpaceSteps::default();
    let before = fp(123_456_789, origin());
    let after = fp(987_654_321, rigid(0.5, 0.0, 0.0, 30.0));
    for frame in 0..=810 {
        if frame >= 120 && frame % 60 == 0 {
            assert!(steps.event(at(frame), RESET, before, after).is_none());
        }
        steps.record(at(frame), Some(base()));
    }
    assert!(steps.recent.len() <= RECENT_CAPACITY);
    assert!(steps.group.as_ref().unwrap().window.is_none());
    let result = steps.poll(at(960)).unwrap();
    assert_eq!(
        (result.events, result.hmd, result.result),
        (12, "unclear", "unclear")
    );
}
