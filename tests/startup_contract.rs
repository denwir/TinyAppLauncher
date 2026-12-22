use applauncher::{startup_mode, StartupMode};

fn parse(args: &[&str]) -> StartupMode {
    startup_mode(args.iter().map(|arg| (*arg).to_owned()))
}

#[test]
fn normal_start_and_logon_start_are_resident_without_activating_settings() {
    assert_eq!(parse(&[]), StartupMode::Resident);
    assert_eq!(parse(&["--background"]), StartupMode::Resident);
}

#[test]
fn settings_and_placement_diagnostics_require_distinct_explicit_flags() {
    assert_eq!(parse(&["--settings"]), StartupMode::Settings);
    assert_eq!(parse(&["--diagnose-placement"]), StartupMode::Diagnose);
}

#[test]
fn unrecognised_or_ambiguous_args_cannot_activate_a_mode() {
    for args in [
        &["--unknown"][..],
        &[""],
        &["--Settings"],
        &["--settings "],
        &["--settings", "--background"],
        &["--background", "--settings"],
        &["--background", "--background"],
        &["--settings", "--settings"],
        &["--diagnose-placement", "--settings"],
        &["--settings", "--diagnose-placement"],
        &["--diagnose-placement", "unexpected"],
    ] {
        assert_eq!(parse(args), StartupMode::Invalid, "arguments: {args:?}");
    }
}

#[cfg(windows)]
#[test]
fn isolated_placement_worker_returns_only_geometry_or_a_rejection() {
    use std::{
        process::Stdio,
        time::{Duration, Instant},
    };

    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_AppLauncher"))
        .args([
            "--placement-worker",
            "\"right\"",
            &std::process::id().to_string(),
        ])
        .env_remove("LOCALAPPDATA")
        .stdout(Stdio::piped())
        .spawn()
        .expect("start the isolated worker");
    let started = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if started.elapsed() > Duration::from_secs(5) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("placement worker did not finish in the smoke test");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    type Geometry = ((i32, i32, i32, i32), i32);
    let proof = serde_json::from_slice::<Result<Geometry, String>>(&output.stdout)
        .expect("worker sends one proof");
    if let Err(reason) = proof {
        assert!(!reason.is_empty());
    }
}

#[cfg(windows)]
#[test]
fn placement_diagnostics_publish_the_worker_result() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_AppLauncher"))
        .arg("--diagnose-placement")
        .env_remove("LOCALAPPDATA")
        .output()
        .expect("start placement diagnostics");
    assert!(output.status.success());
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(
        report.starts_with("placement=available x=")
            || report.starts_with("placement=hidden reason="),
        "{report}"
    );
    assert_eq!(report.lines().count(), 1);
}
