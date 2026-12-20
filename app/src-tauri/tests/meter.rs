//! The speed meter's engine half: one command that writes one measurement to the file named by
//! `LABMATE_METER_OUT`, only when `LABMATE_REPLAY` has `meter=1`. The environment is passed in.

use std::ffi::OsString;
use std::path::Path;

use labmate_app::meter::{self, Measurement, MeterEnv};
use serde_json::Value;

fn env(replay: Option<&str>, out: Option<&Path>) -> MeterEnv {
    MeterEnv {
        replay: replay.map(str::to_string),
        out: out.map(|p| OsString::from(p.as_os_str())),
    }
}

fn measurement() -> Measurement {
    Measurement {
        run: "release-1".into(),
        frame_ms: vec![8.3, 16.7, 12.0],
        visible: true,
        focused: true,
        first_frame_at_ms: Some(1_800_000_000_500.0),
        answer_complete_at_ms: Some(1_800_000_009_000.0),
    }
}

const STREAM: &str = "stream&rate=100&history=30&meter=1";

#[test]
fn a_measurement_is_written_to_the_named_file_with_the_process_start() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("run.json");
    let starts = meter::Starts {
        process_ms: 1_800_000_000_000.0,
        env_fixed_ms: Some(1_800_000_002_500.0),
    };
    meter::write(&env(Some(STREAM), Some(&out)), &measurement(), starts).unwrap();
    let v: Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    assert_eq!(v["run"], "release-1");
    assert_eq!(v["frame_ms"], serde_json::json!([8.3, 16.7, 12.0]));
    assert_eq!(v["visible"], true);
    assert_eq!(v["focused"], true);
    assert_eq!(v["first_frame_at_ms"], 1_800_000_000_500.0);
    assert_eq!(v["answer_complete_at_ms"], 1_800_000_009_000.0);
    assert_eq!(v["process_started_ms"], 1_800_000_000_000.0);
    // The login shell's share of the launch: the second mark, taken after `env_path::fix`.
    assert_eq!(v["env_fixed_ms"], 1_800_000_002_500.0);
    // Launch to first frame, with no stopwatch.
    let launch =
        v["first_frame_at_ms"].as_f64().unwrap() - v["process_started_ms"].as_f64().unwrap();
    assert_eq!(launch, 500.0);
    let others: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
    assert_eq!(others.len(), 1, "nothing else is written");
}

#[test]
fn without_meter_1_the_command_says_it_is_not_there_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("run.json");
    for replay in [
        None,
        Some("stream&rate=100"),
        Some("meter=0"),
        Some("meter=10"),
        Some("xmeter=1"),
        Some(""),
    ] {
        let e = meter::write(
            &env(replay, Some(&out)),
            &measurement(),
            meter::Starts::default(),
        )
        .unwrap_err();
        assert!(e.contains("isn't available"), "{replay:?}: {e}");
    }
    assert!(!out.exists());
}

#[test]
fn meter_1_may_come_anywhere_in_the_replay_value() {
    for replay in ["meter=1", "meter=1&stream", "stream&meter=1&rate=100"] {
        assert!(meter::enabled(Some(replay)), "{replay}");
    }
}

#[test]
fn no_output_file_named_is_an_error_and_writes_nothing() {
    for out in [None, Some(OsString::new())] {
        let e = MeterEnv {
            replay: Some(STREAM.into()),
            out,
        };
        let err = meter::write(&e, &measurement(), meter::Starts::default()).unwrap_err();
        assert!(err.contains("LABMATE_METER_OUT"), "{err}");
    }
}

#[test]
fn a_measurement_that_is_too_big_or_not_numbers_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("run.json");
    let e = env(Some(STREAM), Some(&out));
    let mut many = measurement();
    many.frame_ms = vec![1.0; meter::MAX_FRAMES + 1];
    assert!(
        meter::write(&e, &many, meter::Starts::default())
            .unwrap_err()
            .contains("frames")
    );
    let mut long = measurement();
    long.run = "x".repeat(meter::MAX_LABEL + 1);
    assert!(
        meter::write(&e, &long, meter::Starts::default())
            .unwrap_err()
            .contains("label")
    );
    for bad in [f64::NAN, f64::INFINITY, -1.0] {
        let mut m = measurement();
        m.frame_ms[1] = bad;
        assert!(
            meter::write(&e, &m, meter::Starts::default()).is_err(),
            "{bad}"
        );
    }
    let mut full = measurement();
    full.frame_ms = vec![16.0; meter::MAX_FRAMES];
    meter::write(&e, &full, meter::Starts::default()).unwrap();
    assert!(
        std::fs::metadata(&out).unwrap().len() < 1_000_000,
        "the file stays small"
    );
}

#[test]
fn the_process_start_is_recorded_once_and_is_in_the_past() {
    let first = meter::mark_process_start();
    let second = meter::mark_process_start();
    assert_eq!(first, second, "the first mark stays");
    assert_eq!(meter::starts().process_ms, first);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs_f64()
        * 1000.0;
    assert!(first <= now && now - first < 60_000.0, "{first} {now}");
}

#[test]
fn the_second_mark_comes_after_the_first_and_stays() {
    let start = meter::mark_process_start();
    let fixed = meter::mark_env_fixed();
    assert!(fixed >= start);
    assert_eq!(
        meter::mark_env_fixed(),
        fixed,
        "the first second mark stays"
    );
    assert_eq!(meter::starts().env_fixed_ms, Some(fixed));
}
