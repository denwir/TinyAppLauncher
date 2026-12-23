//! Portable model. Windows integration is isolated from persistence and dispatch policy.
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppEntry {
    pub name: String,
    pub path: PathBuf,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub id: u64,
    pub name: String,
    pub apps: Vec<AppEntry>,
    #[serde(default, skip_serializing_if = "ProfileIcon::is_default")]
    pub icon: ProfileIcon,
}

#[derive(Debug, Copy, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileIcon {
    Briefcase,
    Code,
    Game,
    Globe,
    Music,
    Camera,
    Edit,
    Folder,
    Calendar,
    Education,
    Mail,
    Video,
    People,
    Cloud,
    Shield,
    Home,
    Travel,
    Shopping,
    Heart,
    Calculator,
    Printer,
    Package,
    Car,
    #[default]
    #[serde(other)]
    Default,
}
impl ProfileIcon {
    fn is_default(&self) -> bool {
        *self == Self::Default
    }
}

#[derive(Debug, Copy, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Dark,
    Light,
}
#[derive(Debug, Copy, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Russian,
    English,
}

impl Language {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn text<'a>(self, russian: &'a str, english: &'a str) -> &'a str {
        match self {
            Self::Russian => russian,
            Self::English => english,
        }
    }
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WidgetPlacement {
    Left,
    #[default]
    Right,
    BeforeIcons,
    NextToIcons,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileLayout {
    #[default]
    List,
    Grid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub version: u32,
    pub primary: Option<u64>,
    pub profiles: Vec<Profile>,
    pub startup: bool,
    #[serde(default)]
    pub theme: Theme,
    #[serde(default, skip_serializing_if = "Language::is_default")]
    pub language: Language,
    #[serde(default)]
    pub widget_placement: WidgetPlacement,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyLayoutConfig {
    version: u32,
    primary: Option<u64>,
    profiles: Vec<Profile>,
    startup: bool,
    #[serde(default)]
    theme: Theme,
    #[serde(default)]
    language: Language,
    #[serde(default)]
    widget_placement: WidgetPlacement,
    profile_layout: ProfileLayout,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: 1,
            primary: None,
            profiles: vec![],
            startup: false,
            theme: Theme::System,
            language: Language::Russian,
            widget_placement: WidgetPlacement::default(),
        }
    }
}
pub const MAX_BYTES: u64 = 1024 * 1024;
pub const MAX_LABEL_CHARS: usize = 160;
fn label(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().count() <= MAX_LABEL_CHARS && !s.chars().any(char::is_control)
}
pub fn valid_app_path(path: &Path) -> bool {
    let Some(s) = path.to_str() else { return false };
    let b = s.as_bytes();
    let drive =
        b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'/' | b'\\');
    drive
        && b.len() < 32767
        && !s[2..].contains(':')
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c, '"' | '<' | '>' | '|' | '?' | '*'))
        && !s[3..]
            .split(['\\', '/'])
            .any(|p| p.is_empty() || p == "." || p == ".." || p.ends_with(['.', ' ']))
        && (s.to_ascii_lowercase().ends_with(".exe") || s.to_ascii_lowercase().ends_with(".lnk"))
}
impl Config {
    pub fn validate(&self) -> Result<(), String> {
        if self.version != 1 {
            return Err(format!(
                "{}: {}",
                self.language.text(
                    "Неподдерживаемая версия конфигурации",
                    "Unsupported configuration version"
                ),
                self.version
            ));
        }
        if self.profiles.len() > 128 {
            return Err(self
                .language
                .text("Максимум 128 профилей", "Maximum of 128 profiles")
                .into());
        }
        let mut ids = HashSet::new();
        for p in &self.profiles {
            if p.id == 0 || !ids.insert(p.id) || !label(&p.name) {
                return Err(self
                    .language
                    .text(
                        "Некорректное имя или идентификатор профиля",
                        "Invalid profile name or ID",
                    )
                    .into());
            }
            if p.apps.len() > 256 {
                return Err(self
                    .language
                    .text(
                        "Максимум 256 приложений в профиле",
                        "Maximum of 256 applications per profile",
                    )
                    .into());
            }
            for a in &p.apps {
                if !label(&a.name) || !valid_app_path(&a.path) {
                    return Err(format!(
                        "{}: {}",
                        self.language.text(
                            "Нужен локальный абсолютный путь к EXE или LNK",
                            "An absolute local path to an EXE or LNK is required"
                        ),
                        a.path.display()
                    ));
                }
            }
        }
        if self.primary.map_or(!ids.is_empty(), |p| !ids.contains(&p)) {
            return Err(self
                .language
                .text(
                    "Основной профиль не существует",
                    "The main profile does not exist",
                )
                .into());
        }
        Ok(())
    }
}
pub fn load_config(path: &Path) -> Result<Config, String> {
    read_config(path, Language::default()).map(|(config, _)| config)
}

fn read_config(path: &Path, fallback: Language) -> Result<(Config, Option<ProfileLayout>), String> {
    let f = match fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((Config::default(), None)),
        Err(e) => return Err(e.to_string()),
    };
    let mut bytes = Vec::new();
    f.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(fallback
            .text(
                "Слишком большой файл настроек",
                "The configuration file is too large",
            )
            .into());
    }
    let (c, layout) = match serde_json::from_slice::<Config>(&bytes) {
        Ok(config) => (config, None),
        Err(error) => {
            let old: LegacyLayoutConfig =
                serde_json::from_slice(&bytes).map_err(|_| error.to_string())?;
            (
                Config {
                    version: old.version,
                    primary: old.primary,
                    profiles: old.profiles,
                    startup: old.startup,
                    theme: old.theme,
                    language: old.language,
                    widget_placement: old.widget_placement,
                },
                Some(old.profile_layout),
            )
        }
    };
    c.validate()?;
    Ok((c, layout))
}
static NONCE: AtomicU64 = AtomicU64::new(1);
pub fn save_config_if_current(path: &Path, expected: &Config, next: &Config) -> Result<(), String> {
    save_config_checked(path, next, Some(expected))
}

pub fn save_config(path: &Path, c: &Config) -> Result<(), String> {
    save_config_checked(path, c, None)
}

fn save_config_checked(path: &Path, c: &Config, expected: Option<&Config>) -> Result<(), String> {
    c.validate()?;
    let data = serde_json::to_vec_pretty(c).map_err(|e| e.to_string())?;
    if data.len() as u64 > MAX_BYTES {
        return Err(c
            .language
            .text(
                "Слишком большой файл настроек",
                "The configuration file is too large",
            )
            .into());
    }
    write_settings(path, &data, || {
        // Check the disk snapshot just before replacement. The launcher
        // serializes its own edits; external writers do not share its lock.
        let (current, legacy_layout) = read_config(path, c.language)?;
        if expected.is_some_and(|expected| *expected != current) {
            return Err(
                c.language.text(
                    "Настройки изменились на диске. Завершите AppLauncher через «Выход» и запустите снова, чтобы перечитать файл.",
                    "The settings file changed on disk. Choose Exit and restart AppLauncher to reload it.",
                )
                    .into(),
            );
        }
        if let Some(layout) = legacy_layout {
            if load_layout_file(path)?.is_none() {
                save_profile_layout(path, layout, layout, c.language)?;
            }
        }
        Ok(())
    })
}

pub fn load_profile_layout(config_path: &Path) -> Result<ProfileLayout, String> {
    if let Some(layout) = load_layout_file(config_path)? {
        return Ok(layout);
    }
    read_config(config_path, Language::default()).map(|(_, layout)| layout.unwrap_or_default())
}

fn load_layout_file(config_path: &Path) -> Result<Option<ProfileLayout>, String> {
    match read_layout(&config_path.with_file_name("profile-layout.json")) {
        Ok(Ok(layout)) => Ok(Some(layout)),
        Ok(Err(message)) => Err(message),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

// Keep malformed input distinct from all OS I/O failures, including InvalidData.
fn read_layout(path: &Path) -> std::io::Result<Result<ProfileLayout, String>> {
    let file = fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(65).read_to_end(&mut bytes)?;
    if bytes.len() > 64 {
        return Ok(Err("profile-layout.json exceeds 64 bytes".into()));
    }
    Ok(serde_json::from_slice(&bytes).map_err(|error| error.to_string()))
}

/// After explicit confirmation, move only a malformed layout aside. The original
/// bytes (including an oversized file) are preserved by rename, not copied into
/// memory. A missing sidecar uses the existing inline layout or List.
pub fn recover_profile_layout(
    config_path: &Path,
    language: Language,
) -> Result<(ProfileLayout, PathBuf), String> {
    let (_config, inline) = read_config(config_path, language)?;
    let sidecar = config_path.with_file_name("profile-layout.json");
    if !fs::symlink_metadata(&sidecar)
        .map_err(|e| e.to_string())?
        .file_type()
        .is_file()
    {
        return Err(language
            .text(
                "Файл вида недоступен. Исходные данные не изменены.",
                "Layout is not a regular file. Nothing was changed.",
            )
            .into());
    }
    // Reserve a new sibling directory: rename must never clobber an older backup.
    let folder = loop {
        let folder = sidecar.with_file_name(format!(
            "layout-backup-{}-{}",
            std::process::id(),
            NONCE.fetch_add(1, Ordering::Relaxed)
        ));
        match fs::create_dir(&folder) {
            Ok(()) => break folder,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.to_string()),
        }
    };
    let backup = folder.join("profile-layout.json");
    // Re-read after the dialog: valid or unreadable data must not be moved.
    let result = match read_layout(&sidecar) {
        Ok(Ok(_)) => Err(language
            .text(
                "Вид на диске уже исправлен. Перезапустите AppLauncher.",
                "The layout on disk is already valid. Restart AppLauncher.",
            )
            .into()),
        Ok(Err(_)) => fs::rename(&sidecar, &backup).map_err(|e| e.to_string()),
        Err(error) => Err(error.to_string()),
    };
    if let Err(message) = result {
        let _ = fs::remove_dir(&folder);
        return Err(message);
    }
    Ok((inline.unwrap_or_default(), backup))
}

pub fn save_profile_layout(
    config_path: &Path,
    expected: ProfileLayout,
    layout: ProfileLayout,
    language: Language,
) -> Result<(), String> {
    let data = serde_json::to_vec(&layout).map_err(|error| error.to_string())?;
    write_settings(
        &config_path.with_file_name("profile-layout.json"),
        &data,
        || {
            if load_profile_layout(config_path)? != expected {
                return Err(language
                    .text(
                        "Вид панели профилей изменился на диске. Перезапустите AppLauncher.",
                        "The profile panel layout changed on disk. Restart AppLauncher.",
                    )
                    .into());
            }
            Ok(())
        },
    )
}

fn write_settings(
    path: &Path,
    data: &[u8],
    check: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let (tmp, mut f) = loop {
        let tmp = dir.join(format!(
            ".applauncher-{}-{}.tmp",
            std::process::id(),
            NONCE.fetch_add(1, Ordering::Relaxed)
        ));
        match OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(f) => break (tmp, f),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    };
    let r = (|| -> Result<(), String> {
        f.write_all(data).map_err(|e| e.to_string())?;
        f.sync_all().map_err(|e| e.to_string())?;
        drop(f);
        check()?;
        replace(&tmp, path).map_err(|e| e.to_string())
    })();
    if r.is_err() {
        let _ = fs::remove_file(tmp);
    }
    r
}
#[cfg(not(windows))]
fn replace(a: &Path, b: &Path) -> std::io::Result<()> {
    fs::rename(a, b)
}

#[cfg(windows)]
fn replace(a: &Path, b: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };
    let a: Vec<_> = a.as_os_str().encode_wide().chain([0]).collect();
    let b: Vec<_> = b.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: Both UTF-16 paths are terminated and live through the synchronous call.
    if unsafe {
        MoveFileExW(
            a.as_ptr(),
            b.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}
#[derive(Debug, PartialEq, Eq)]
pub struct StepReport {
    pub name: String,
    pub error: Option<String>,
}
pub fn run_profile_with(
    p: &Profile,
    mut launch: impl FnMut(&AppEntry) -> Result<(), String>,
) -> Vec<StepReport> {
    p.apps
        .iter()
        .map(|a| StepReport {
            name: a.name.clone(),
            error: launch(a).err(),
        })
        .collect()
}
#[derive(Default)]
pub struct RunGate(AtomicBool);
pub struct RunGuard<'a>(&'a RunGate);
impl RunGate {
    pub const fn new() -> Self {
        Self(AtomicBool::new(false))
    }
    pub fn try_enter(&self) -> Option<RunGuard<'_>> {
        self.0
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .ok()
            .map(|_| RunGuard(self))
    }
}
impl Drop for RunGuard<'_> {
    fn drop(&mut self) {
        self.0 .0.store(false, Ordering::Release)
    }
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
impl Rect {
    pub fn valid(self) -> bool {
        self.left < self.right && self.top < self.bottom
    }
    pub fn contains(self, r: Rect) -> bool {
        self.left <= r.left && self.top <= r.top && self.right >= r.right && self.bottom >= r.bottom
    }
    pub fn intersects(self, r: Rect) -> bool {
        self.left < r.right && r.left < self.right && self.top < r.bottom && r.top < self.bottom
    }
}
pub fn verified_slot(
    panel: Rect,
    group: Rect,
    tray: Rect,
    occupied: &[Rect],
    size: i32,
    margin: i32,
) -> Option<Rect> {
    verified_widget_slot(
        panel,
        group,
        tray,
        occupied,
        size,
        margin,
        WidgetPlacement::NextToIcons,
    )
}

pub fn verified_widget_slot(
    panel: Rect,
    group: Rect,
    tray: Rect,
    occupied: &[Rect],
    size: i32,
    margin: i32,
    placement: WidgetPlacement,
) -> Option<Rect> {
    if !panel.valid()
        || !group.valid()
        || !tray.valid()
        || !panel.contains(group)
        || !panel.contains(tray)
        || group.right > tray.left
        || size <= 0
        || margin < 0
        || occupied.iter().any(|r| !r.valid())
    {
        return None;
    }
    let height = panel.bottom.checked_sub(panel.top)?;
    if size > height {
        return None;
    }
    let center = panel.top.checked_add((height - size) / 2)?;
    let last_top = panel.bottom.checked_sub(size)?;
    let gap = match placement {
        WidgetPlacement::Left => (panel.left, group.left, false),
        WidgetPlacement::Right => (group.right, tray.left, true),
        WidgetPlacement::BeforeIcons => (panel.left, group.left, true),
        WidgetPlacement::NextToIcons => (group.right, tray.left, false),
    };
    if let Some(slot) = slot_at_height(gap, center, size, margin, occupied) {
        return Some(slot);
    }

    // Keep the normal centered placement when possible. A resize border
    // crossing one edge of the taskbar can leave room on the other side.
    let mut alternatives: Vec<_> = occupied
        .iter()
        .flat_map(|r| {
            [Some(r.bottom), r.top.checked_sub(size)]
                .into_iter()
                .flatten()
        })
        .filter(|&top| top != center && (panel.top..=last_top).contains(&top))
        .collect();
    alternatives.sort_unstable_by_key(|&top| (top.abs_diff(center), top));
    alternatives.dedup();
    alternatives
        .into_iter()
        .find_map(|top| slot_at_height(gap, top, size, margin, occupied))
}

fn slot_at_height(
    (left, right, from_right): (i32, i32, bool),
    top: i32,
    size: i32,
    margin: i32,
    occupied: &[Rect],
) -> Option<Rect> {
    let bottom = top.checked_add(size)?;
    let mut x = if from_right {
        right.checked_sub(margin)?.checked_sub(size)?
    } else {
        left.checked_add(margin)?
    };
    loop {
        let end = x.checked_add(size)?;
        let padded_left = x.checked_sub(margin)?;
        let padded_right = end.checked_add(margin)?;
        if padded_left < left || padded_right > right {
            return None;
        }
        let r = Rect {
            left: x,
            top,
            right: end,
            bottom,
        };
        let padded = Rect {
            left: padded_left,
            right: padded_right,
            ..r
        };
        let overlaps = occupied.iter().filter(|o| o.intersects(padded));
        if from_right {
            let Some(edge) = overlaps.map(|o| o.left).min() else {
                return Some(r);
            };
            x = edge.checked_sub(margin)?.checked_sub(size)?;
        } else {
            let Some(edge) = overlaps.map(|o| o.right).max() else {
                return Some(r);
            };
            x = edge.checked_add(margin)?;
        }
    }
}

/// Only an explicit settings request activates the editor. Ambiguous arguments do nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupMode {
    Resident,
    Settings,
    Diagnose,
    Invalid,
}
pub fn startup_mode(args: impl IntoIterator<Item = String>) -> StartupMode {
    let mut args = args.into_iter();
    match (args.next().as_deref(), args.next()) {
        (None, None) | (Some("--background"), None) => StartupMode::Resident,
        (Some("--settings"), None) => StartupMode::Settings,
        (Some("--diagnose-placement"), None) => StartupMode::Diagnose,
        _ => StartupMode::Invalid,
    }
}

/// Prefer the gap beside the validated notification area.
pub fn verified_slot_near_tray(
    panel: Rect,
    group: Rect,
    tray: Rect,
    occupied: &[Rect],
    size: i32,
    margin: i32,
) -> Option<Rect> {
    verified_widget_slot(
        panel,
        group,
        tray,
        occupied,
        size,
        margin,
        WidgetPlacement::Right,
    )
}
