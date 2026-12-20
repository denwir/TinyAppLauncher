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
