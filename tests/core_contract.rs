use applauncher::{
    load_config, load_profile_layout, recover_profile_layout, run_profile_with, save_config,
    save_config_if_current, save_profile_layout, valid_app_path, AppEntry, Config, Language,
    Profile, ProfileIcon, ProfileLayout, RunGate, Theme, WidgetPlacement,
};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

fn app(name: &str, path: &str) -> AppEntry {
    AppEntry {
        name: name.into(),
        path: PathBuf::from(path),
    }
}

fn racing() -> Profile {
    Profile {
        icon: ProfileIcon::Default,
        id: 7,
        name: "Симрейсинг — тест".into(),
        apps: vec![
            app("A: база", r"C:\Тестовый каталог\A.EXE"),
            app("B: игра", r"C:\Тестовый каталог\B.lnk"),
            app("C: оверлей", r"C:\Тестовый каталог\C.exe"),
        ],
    }
}

fn configured() -> Config {
    Config {
        version: 1,
        primary: Some(7),
        profiles: vec![
            racing(),
            Profile {
                icon: ProfileIcon::Briefcase,
                id: 8,
                name: "Работа".into(),
                apps: vec![app("Тест", r"C:\Fixtures\Dummy.exe")],
            },
        ],
        startup: true,
        theme: Theme::Light,
        language: Language::Russian,
        widget_placement: WidgetPlacement::BeforeIcons,
    }
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("fixture clock after the Unix epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "applauncher-test-{}-{nanos}-{id}",
            std::process::id()
        ));
        fs::create_dir(&path).expect("create isolated test directory");
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn dispatch_attempts_each_entry_in_order_and_reports_middle_failure() {
    let profile = racing();
    let mut invoked = Vec::new();
    let result = run_profile_with(&profile, |entry| {
        invoked.push(entry.path.clone());
        if entry.name.starts_with("B:") {
            Err("fixture: target not found".into())
        } else {
            Ok(())
        }
    });
    let expected: Vec<_> = profile.apps.iter().map(|app| app.path.clone()).collect();

    assert_eq!(invoked, expected);
    assert_eq!(result.len(), 3);
    assert_eq!(result[0].name, profile.apps[0].name);
    assert_eq!(result[1].name, profile.apps[1].name);
    assert_eq!(result[2].name, profile.apps[2].name);
    assert!(result[0].error.is_none());
    assert_eq!(
        result[1].error.as_deref(),
        Some("fixture: target not found")
    );
    assert!(result[2].error.is_none());
}

#[test]
fn an_empty_profile_never_invokes_an_application() {
    let mut profile = racing();
    profile.apps.clear();
    let reports = run_profile_with(&profile, |_| panic!("empty profile dispatched a step"));
    assert!(reports.is_empty());
}

#[test]
fn another_dispatch_is_refused_until_the_guard_is_released() {
    let gate = RunGate::default();
    let active = gate.try_enter().expect("first dispatch starts");
    let result = run_profile_with(&racing(), |_| {
        assert!(gate.try_enter().is_none(), "must not run a second queue");
        Err("fixture: this step failed".into())
    });
    assert_eq!(result.len(), 3);
    drop(active);
    assert!(gate.try_enter().is_some(), "guard released after failure");
}

#[test]
fn dispatch_guard_does_not_leave_the_gate_locked_after_unwinding() {
    let gate = RunGate::default();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _active = gate.try_enter().expect("queue entered");
        panic!("simulated unexpected worker failure");
    }));
    assert!(result.is_err());
    assert!(gate.try_enter().is_some());
}

#[test]
fn first_run_defaults_are_empty_and_read_does_not_create_the_file() {
    let tmp = Scratch::new();
    let path = tmp.0.join("config.json");
    let config = load_config(&path).expect("missing config is first-run defaults");
    assert!(config.profiles.is_empty());
    assert!(config.primary.is_none());
    assert!(config.validate().is_ok());
    assert!(!path.exists());
}

#[test]
fn stale_editor_draft_preserves_a_valid_external_change() {
    let tmp = Scratch::new();
    let path = tmp.0.join("config.json");
    let opened = load_config(&path).unwrap();
    let mut external = opened.clone();
    external.widget_placement = WidgetPlacement::Left;
    save_config(&path, &external).unwrap();
    let mut draft = opened.clone();
    draft.widget_placement = WidgetPlacement::BeforeIcons;
    assert!(save_config_if_current(&path, &opened, &draft).is_err());
    assert_eq!(load_config(&path).unwrap(), external);
    save_config_if_current(&path, &external, &draft).unwrap();
    assert_eq!(load_config(&path).unwrap(), draft);
}

#[test]
fn round_trip_preserves_primary_profiles_order_and_unicode_paths() {
    let tmp = Scratch::new();
    let path = tmp.0.join("config.json");
    let mut config = configured();
    config.language = applauncher::Language::English;
    config.profiles[1].icon = ProfileIcon::Calendar;
    save_config(&path, &config).expect("save valid profile collection");
    let actual = load_config(&path).expect("load previously saved profiles");

    assert_eq!((actual.version, actual.primary), (config.version, Some(7)));
    assert!(actual.startup);
    assert_eq!(actual.theme, Theme::Light);
    assert_eq!(actual.language, applauncher::Language::English);
    assert_eq!(actual.widget_placement, WidgetPlacement::BeforeIcons);
    assert_eq!(actual.profiles.len(), 2);
    assert_eq!(actual.profiles[0].id, 7);
    assert_eq!(actual.profiles[1].id, 8);
    assert_eq!(actual.profiles[0].name, config.profiles[0].name);
    for (before, after) in config.profiles.iter().zip(&actual.profiles) {
        assert_eq!(before.apps.len(), after.apps.len());
        assert_eq!(before.icon, after.icon);
        for (original, restored) in before.apps.iter().zip(&after.apps) {
            assert_eq!(original.name, restored.name);
            assert_eq!(original.path, restored.path);
        }
    }
}

#[test]
fn russian_configuration_keeps_the_older_json_shape() {
    let tmp = Scratch::new();
    let path = tmp.0.join("config.json");
    let mut config = configured();
    config.language = applauncher::Language::English;
    save_config(&path, &config).unwrap();
    config.language = applauncher::Language::Russian;
    save_config(&path, &config).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert!(json.get("language").is_none());
    assert_eq!(
        load_config(&path).unwrap().language,
        applauncher::Language::Russian
    );
}

#[test]
fn legacy_and_unrecognized_icon_ids_use_the_default_icon() {
    let tmp = Scratch::new();
    let path = tmp.0.join("config.json");
    let mut existing = serde_json::to_value(configured()).unwrap();
    assert!(existing["profiles"][0].get("icon").is_none());
    existing["profiles"][1]["icon"] = "future_icon".into();
    fs::write(&path, serde_json::to_vec(&existing).unwrap()).unwrap();
    let loaded = load_config(&path).unwrap();
    assert!(loaded
        .profiles
        .iter()
        .all(|p| p.icon == ProfileIcon::Default));
    assert_eq!(loaded.primary, Some(7));
}

#[test]
fn older_config_keeps_the_existing_right_placement() {
    let tmp = Scratch::new();
    let path = tmp.0.join("config.json");
    let config = configured();
    let mut json = serde_json::to_value(&config).unwrap();
    json.as_object_mut().unwrap().remove("widget_placement");
    std::fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();

    let actual = load_config(&path).unwrap();
    assert_eq!(actual.widget_placement, WidgetPlacement::Right);
    assert_eq!(actual.profiles, config.profiles);
}

#[test]
fn profile_layout_round_trips_without_changing_the_v1_config() {
    let tmp = Scratch::new();
    let path = tmp.0.join("config.json");
    let config = configured();
    save_config(&path, &config).unwrap();
    let original = fs::read(&path).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&original).unwrap();
    assert!(json.get("profile_layout").is_none());
    assert_eq!(load_profile_layout(&path).unwrap(), ProfileLayout::List);
    for (from, to) in [
        (ProfileLayout::List, ProfileLayout::Grid),
        (ProfileLayout::Grid, ProfileLayout::List),
    ] {
        save_profile_layout(&path, from, to, config.language).unwrap();
        assert_eq!(load_profile_layout(&path).unwrap(), to);
        assert_eq!(fs::read(&path).unwrap(), original);
    }
    assert!(save_profile_layout(
        &path,
        ProfileLayout::Grid,
        ProfileLayout::Grid,
        config.language
    )
    .is_err());
    assert_eq!(load_profile_layout(&path).unwrap(), ProfileLayout::List);
}

#[test]
fn damaged_sidecar_is_preserved_until_explicit_recovery() {
    let dir = Scratch::new();
    let path = dir.0.join("config.json");
    let sidecar = path.with_file_name("profile-layout.json");
    let original = serde_json::to_vec_pretty(&configured()).unwrap();
    fs::write(&path, &original).unwrap();
    let mut backups = Vec::new();
    for damaged in [Vec::new(), br#""gri"#.to_vec(), vec![b'x'; 65_537]] {
        fs::write(&sidecar, &damaged).unwrap();
        assert_eq!(load_config(&path).unwrap(), configured());
        assert!(load_profile_layout(&path).is_err());
        assert!(save_profile_layout(
            &path,
            ProfileLayout::List,
            ProfileLayout::Grid,
            Language::English
        )
        .is_err());
        assert_eq!(fs::read(&sidecar).unwrap(), damaged);
        let (restored, backup) = recover_profile_layout(&path, Language::English).unwrap();
        assert_eq!(restored, ProfileLayout::List);
        assert!(!sidecar.exists());
        save_profile_layout(&path, restored, ProfileLayout::Grid, Language::English).unwrap();
        assert_eq!(load_profile_layout(&path).unwrap(), ProfileLayout::Grid);
        assert_eq!(fs::read(&path).unwrap(), original);
        backups.push((backup, damaged));
    }
    for (backup, original) in backups {
        assert_eq!(fs::read(backup).unwrap(), original);
    }
}

#[test]
fn sidecar_recovery_refuses_valid_missing_unreadable_or_bad_primary() {
    let dir = Scratch::new();
    let path = dir.0.join("config.json");
    let sidecar = path.with_file_name("profile-layout.json");
    let recover = || recover_profile_layout(&path, Language::English);
    assert!(recover().is_err());
    fs::write(&sidecar, br#""grid""#).unwrap(); // Repaired externally before confirmation.
    assert!(recover().is_err());
    assert_eq!(fs::read(&sidecar).unwrap(), br#""grid""#);
    fs::remove_file(&sidecar).unwrap();
    fs::create_dir(&sidecar).unwrap();
    assert!(recover().is_err());
    assert!(sidecar.is_dir());
    fs::remove_dir(&sidecar).unwrap();
    fs::write(&sidecar, b"broken layout").unwrap();
    fs::write(&path, b"broken primary").unwrap();
    assert!(recover().is_err());
    assert_eq!(fs::read(sidecar).unwrap(), b"broken layout");
    assert_eq!(fs::read(path).unwrap(), b"broken primary");
}

#[test]
fn recovery_preserves_legacy_inline_layout_without_migrating_config() {
    let dir = Scratch::new();
    let path = dir.0.join("config.json");
    let mut json = serde_json::to_value(configured()).unwrap();
    json["profile_layout"] = "grid".into();
    let original = serde_json::to_vec_pretty(&json).unwrap();
    fs::write(&path, &original).unwrap();
    fs::write(path.with_file_name("profile-layout.json"), b"broken").unwrap();
    let (layout, backup) = recover_profile_layout(&path, Language::English).unwrap();
    assert_eq!(layout, ProfileLayout::Grid);
    assert_eq!(load_profile_layout(&path).unwrap(), layout);
    assert_eq!(fs::read(backup).unwrap(), b"broken");
    assert_eq!(fs::read(path).unwrap(), original);
}

#[cfg(windows)]
#[test]
fn locked_sidecar_is_not_moved_or_recovered() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Scratch::new();
    let path = dir.0.join("config.json");
    let sidecar = path.with_file_name("profile-layout.json");
    fs::write(&sidecar, b"broken layout").unwrap();
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&sidecar)
        .unwrap();
    assert!(recover_profile_layout(&path, Language::English).is_err());
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
    drop(lock);
    assert_eq!(fs::read(sidecar).unwrap(), b"broken layout");
}

#[test]
fn legacy_inline_layout_loads_and_moves_on_save() {
    let tmp = Scratch::new();
    let path = tmp.0.join("config.json");
    let config = configured();
    let mut json = serde_json::to_value(&config).unwrap();
    json["profile_layout"] = "grid".into();
    let legacy_bytes = serde_json::to_vec(&json).unwrap();
    fs::write(&path, &legacy_bytes).unwrap();

    assert_eq!(load_config(&path).unwrap(), config);
    assert_eq!(load_profile_layout(&path).unwrap(), ProfileLayout::Grid);
    assert_eq!(fs::read(&path).unwrap(), legacy_bytes);
    assert!(!path.with_file_name("profile-layout.json").exists());
    save_config_if_current(&path, &config, &config).unwrap();
    assert_eq!(load_profile_layout(&path).unwrap(), ProfileLayout::Grid);
    assert_eq!(
        serde_json::from_slice::<Config>(&fs::read(&path).unwrap()).unwrap(),
        config
    );

    json["unexpected"] = true.into();
    fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
    assert!(load_config(&path).is_err());
}

#[test]
fn invalid_save_keeps_the_last_working_configuration_byte_for_byte() {
    let tmp = Scratch::new();
    let path = tmp.0.join("config.json");
    let mut config = configured();
    save_config(&path, &config).expect("save working configuration");
    let old = fs::read(&path).unwrap();

    config.primary = Some(999);
    assert!(save_config(&path, &config).is_err());
    assert_eq!(fs::read(&path).unwrap(), old);

    config.primary = Some(7);
    config.profiles[0].apps.swap(0, 2);
    save_config(&path, &config).expect("replace config with valid reordered steps");
    let updated = load_config(&path).expect("open updated configuration");
    assert_eq!(updated.profiles[0].apps[0].name, "C: оверлей");
    assert_eq!(updated.profiles[0].apps[2].name, "A: база");
}

#[test]
fn corrupted_config_is_not_rewritten_on_load() {
    let tmp = Scratch::new();
    let path = tmp.0.join("config.json");
    let malformed = b"{\"profiles\":[\n";
    fs::write(&path, malformed).unwrap();

    assert!(load_config(&path).is_err());
    assert!(save_config(&path, &configured()).is_err());
    assert_eq!(fs::read(&path).unwrap(), malformed);
}

#[test]
fn absolute_exe_and_lnk_paths_are_accepted() {
    for ok in [
        r"C:\a\b.exe",
        r"C:\a\b.lnk",
        r"C:/a/b.exe",
        r"C:\Program Files\App Launcher.exe",
        r"C:\Mixed.CaSe.ExE",
        r"C:\x\y\z\run.LNK",
    ] {
        assert!(
            valid_app_path(PathBuf::from(ok).as_path()),
            "rejected valid path: {ok}"
        );
    }
}

#[test]
fn invalid_primary_duplicate_ids_and_unsupported_paths_are_rejected() {
    let mut config = configured();
    config.primary = None;
    assert!(config.validate().is_err());

    config.primary = Some(7);
    config.profiles[1].id = 7;
    assert!(config.validate().is_err());
    config.profiles[1].id = 8;

    for bad_path in [
        "relative.exe",
        r"C:relative.exe",
        r"C:\Fixtures\script.cmd",
        r"C:\Fixtures\program.exe --arg",
        r"C:\Fixtures\program.exe:stream.exe",
        r"\\share\remote.exe",
        r"C:\Fixtures\..\program.exe",
    ] {
        config.profiles[0].apps[0].path = PathBuf::from(bad_path);
        assert!(
            config.validate().is_err(),
            "accepted invalid path: {bad_path}"
        );
    }
}

#[test]
fn an_unknown_schema_version_cannot_be_read_or_silently_replaced() {
    let tmp = Scratch::new();
    let path = tmp.0.join("config.json");
    let config = configured();
    save_config(&path, &config).expect("fixture config");
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    json["version"] = serde_json::Value::from(config.version + 1);
    let future = serde_json::to_vec_pretty(&json).unwrap();
    fs::write(&path, &future).unwrap();

    assert!(load_config(&path).is_err());
    assert!(save_config(&path, &config).is_err());
    assert_eq!(fs::read(&path).unwrap(), future);
}

#[test]
fn concurrent_requests_admit_exactly_one_dispatch() {
    use std::sync::Barrier;
    const WORKERS: usize = 6;
    let gate = RunGate::default();
    let before = Barrier::new(WORKERS);
    let after = Barrier::new(WORKERS);
    let winners = AtomicU64::new(0);

    std::thread::scope(|scope| {
        for _ in 0..WORKERS {
            scope.spawn(|| {
                before.wait();
                let active = gate.try_enter();
                if active.is_some() {
                    winners.fetch_add(1, Ordering::Relaxed);
                }
                // Even if this worker won, it cannot drop the guard until all
                // workers have attempted to enter the same active interval.
                after.wait();
                drop(active);
            });
        }
    });
    assert_eq!(winners.load(Ordering::Relaxed), 1);
    assert!(
        gate.try_enter().is_some(),
        "open again after workers finish"
    );
}

#[cfg(windows)]
#[test]
fn on_windows_failed_replacement_preserves_old_config_and_cleans_temp_file() {
    use std::os::windows::fs::OpenOptionsExt;
    let tmp = Scratch::new();
    let path = tmp.0.join("config.json");
    let mut config = configured();
    save_config(&path, &config).expect("working config");
    let original = fs::read(&path).unwrap();

    const FILE_SHARE_READ: u32 = 1;
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&path)
        .expect("fixture holds destination open without share-delete");
    config.startup = false;
    assert!(save_config(&path, &config).is_err());
    assert_eq!(fs::read(&path).unwrap(), original);
    assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 1);
    drop(lock);

    save_config(&path, &config).expect("replacement works after releasing destination");
    assert!(!load_config(&path).unwrap().startup);
}
