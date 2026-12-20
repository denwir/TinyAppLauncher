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
}
#[derive(Debug, Copy, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Dark,
    Light,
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
}
impl Default for Config {
    fn default() -> Self {
        Self {
            version: 1,
            primary: None,
            profiles: vec![],
            startup: false,
            theme: Theme::System,
        }
    }
}
pub const MAX_BYTES: u64 = 1024 * 1024;
fn label(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().count() <= 160 && !s.chars().any(char::is_control)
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
                "Неподдерживаемая версия конфигурации: {}",
                self.version
            ));
        }
        if self.profiles.len() > 128 {
            return Err("Максимум 128 профилей".into());
        }
        let mut ids = HashSet::new();
        for p in &self.profiles {
            if p.id == 0 || !ids.insert(p.id) || !label(&p.name) {
                return Err("Некорректное имя или идентификатор профиля".into());
            }
            if p.apps.len() > 256 {
                return Err("Максимум 256 приложений в профиле".into());
            }
            for a in &p.apps {
                if !label(&a.name) || !valid_app_path(&a.path) {
                    return Err(format!(
                        "Нужен локальный абсолютный путь к EXE или LNK: {}",
                        a.path.display()
                    ));
                }
            }
        }
        if self.primary.map_or(!ids.is_empty(), |p| !ids.contains(&p)) {
            return Err("Основной профиль не существует".into());
        }
        Ok(())
    }
}
pub fn load_config(path: &Path) -> Result<Config, String> {
    let f = match fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(e) => return Err(e.to_string()),
    };
    let mut bytes = Vec::new();
    f.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("Слишком большой файл настроек".into());
    }
    let c: Config = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    c.validate()?;
    Ok(c)
}
static NONCE: AtomicU64 = AtomicU64::new(1);
pub fn save_config(path: &Path, c: &Config) -> Result<(), String> {
    c.validate()?;
    // Refuse to overwrite unknown versions or corrupt data, including modifications by another program.
    if path.exists() {
        load_config(path)?;
    }
    let data = serde_json::to_vec_pretty(c).map_err(|e| e.to_string())?;
    if data.len() as u64 > MAX_BYTES {
        return Err("Слишком большой файл настроек".into());
    }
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
    let r = (|| {
        f.write_all(&data)?;
        f.sync_all()?;
        drop(f);
        replace(&tmp, path)
    })();
    if r.is_err() {
        let _ = fs::remove_file(tmp);
    }
    r.map_err(|e| e.to_string())
}
#[cfg(not(windows))]
fn replace(a: &Path, b: &Path) -> std::io::Result<()> {
    fs::rename(a, b)
}
#[cfg(windows)]
fn replace(a: &Path, b: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn MoveFileExW(a: *const u16, b: *const u16, f: u32) -> i32;
    }
    let a: Vec<_> = a.as_os_str().encode_wide().chain([0]).collect();
    let b: Vec<_> = b.as_os_str().encode_wide().chain([0]).collect();
    if unsafe { MoveFileExW(a.as_ptr(), b.as_ptr(), 1 | 8) } == 0 {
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
pub fn background_only(args: impl IntoIterator<Item = impl AsRef<str>>) -> bool {
    let mut a = args.into_iter();
    a.next().is_some_and(|s| s.as_ref() == "--background") && a.next().is_none()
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
    let top = panel.top.checked_add((height - size) / 2)?;
    let bottom = top.checked_add(size)?;
    let mut x = group.right.checked_add(margin)?;
    loop {
        let right = x.checked_add(size)?;
        if right.checked_add(margin)? > tray.left {
            return None;
        }
        let r = Rect {
            left: x,
            top,
            right,
            bottom,
        };
        let padded = Rect {
            left: x.checked_sub(margin)?,
            right: right.checked_add(margin)?,
            ..r
        };
        if let Some(max) = occupied
            .iter()
            .filter(|o| o.intersects(padded))
            .map(|o| o.right)
            .max()
        {
            let next = max.checked_add(margin)?;
            if next <= x {
                return None;
            }
            x = next;
        } else {
            return Some(r);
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

/// Prefer the gap beside (never inside) the validated notification area. This is
/// the same checked geometry as `verified_slot` applied to mirrored coordinates.
pub fn verified_slot_near_tray(
    panel: Rect,
    group: Rect,
    tray: Rect,
    occupied: &[Rect],
    size: i32,
    margin: i32,
) -> Option<Rect> {
    fn mirror(r: Rect) -> Option<Rect> {
        Some(Rect {
            left: r.right.checked_neg()?,
            right: r.left.checked_neg()?,
            ..r
        })
    }
    let mirrored: Vec<_> = occupied
        .iter()
        .copied()
        .map(mirror)
        .collect::<Option<_>>()?;
    mirror(verified_slot(
        mirror(panel)?,
        mirror(tray)?,
        mirror(group)?,
        &mirrored,
        size,
        margin,
    )?)
}
