use super::{language, localize, Language};
use applauncher::{valid_app_path, AppEntry};
use std::{
    io,
    os::windows::{ffi::OsStrExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
    ptr::{null, null_mut},
};
use windows::{
    core::{Interface, PCWSTR},
    Win32::{
        System::Com::{CoCreateInstance as create_com_instance, IPersistFile, STGM_READ},
        UI::Shell::{IShellLinkW, ShellLink},
    },
};
use windows_sys::Win32::{
    Foundation::{
        ERROR_CANCELLED, ERROR_ELEVATION_REQUIRED, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND,
    },
    Storage::FileSystem::GetDriveTypeW,
    System::{Com::*, Registry::*},
    UI::{
        Shell::{ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW},
        WindowsAndMessaging::SW_SHOWNORMAL,
    },
};
struct Apartment(std::marker::PhantomData<*mut u8>);
impl Apartment {
    fn initialize(flags: u32) -> Result<Self, String> {
        check(unsafe { CoInitializeEx(null(), flags) })?;
        Ok(Self(std::marker::PhantomData))
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: Each guard follows a successful initialization on this thread.
        unsafe { CoUninitialize() }
    }
}
fn check(hr: i32) -> Result<(), String> {
    if hr < 0 {
        Err(format!("HRESULT 0x{:08X}", hr as u32))
    } else {
        Ok(())
    }
}
fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}
fn text(b: &[u16]) -> Result<String, String> {
    String::from_utf16(&b[..b.iter().position(|v| *v == 0).unwrap_or(b.len())])
        .map_err(|e| e.to_string())
}
// Config validation stays lexical so an unplugged drive does not invalidate saved profiles.
// Ask Windows again at use time: a drive letter can be remapped after a profile was saved.
fn local_app_with(path: &Path, drive_type: impl FnOnce([u16; 4]) -> u32) -> bool {
    if !valid_app_path(path) {
        return false;
    }
    let letter = path
        .as_os_str()
        .encode_wide()
        .next()
        .expect("validated drive prefix");
    // DRIVE_REMOVABLE, DRIVE_FIXED, DRIVE_CDROM, DRIVE_RAMDISK. Unknown,
    // missing and mapped network drives are not proven local.
    matches!(
        drive_type([letter, b':' as u16, b'\\' as u16, 0]),
        2 | 3 | 5 | 6
    )
}
pub(super) fn local_app(path: &Path) -> bool {
    local_app_with(path, |root| unsafe { GetDriveTypeW(root.as_ptr()) })
}
type LaunchTarget = (PathBuf, String, Option<PathBuf>);
fn shortcut(path: &Path) -> Result<LaunchTarget, String> {
    // SAFETY: COM interfaces live and drop inside this apartment. The path is
    // terminated, and each getter receives a writable buffer for its call.
    unsafe {
        let _apt = Apartment::initialize(COINIT_APARTMENTTHREADED as u32)?;
        let link: IShellLinkW = create_com_instance(
            &ShellLink,
            None,
            windows::Win32::System::Com::CLSCTX_INPROC_SERVER,
        )
        .map_err(|e| e.to_string())?;
        let persist: IPersistFile = link.cast().map_err(|e| e.to_string())?;
        let path = wide(path);
        persist
            .Load(PCWSTR(path.as_ptr()), STGM_READ)
            .map_err(|e| e.to_string())?;
        let mut buf = vec![0u16; 32768];
        link.GetPath(&mut buf, null_mut(), 0)
            .map_err(|e| e.to_string())?;
        let target = PathBuf::from(text(&buf)?);
        buf.fill(0);
        link.GetArguments(&mut buf).map_err(|e| e.to_string())?;
        let args = text(&buf)?;
        buf.fill(0);
        link.GetWorkingDirectory(&mut buf)
            .map_err(|e| e.to_string())?;
        let wd = text(&buf)?;
        let wd = (!wd.is_empty()).then(|| PathBuf::from(wd));
        Ok((target, args, wd))
    }
}
fn is_exe(p: &Path) -> bool {
    p.extension()
        .and_then(|x| x.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
}
fn open_with_windows(exe: &Path, args: &str, directory: Option<&Path>) -> io::Result<()> {
    let exe = wide(exe);
    let args = (!args.is_empty()).then(|| super::w(args));
    let directory = directory.map(wide);
    let verb = super::w("open");
    unsafe {
        let _apartment =
            Apartment::initialize((COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32)
                .map_err(io::Error::other)?;
        // The launch worker has no Windows message loop. Wait for the shell
        // to complete the launch request, including any UAC decision.
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpVerb: verb.as_ptr(),
            lpFile: exe.as_ptr(),
            lpParameters: args.as_ref().map_or(null(), |s| s.as_ptr()),
            lpDirectory: directory.as_ref().map_or(null(), |s| s.as_ptr()),
            nShow: SW_SHOWNORMAL,
            ..Default::default()
        };
        if ShellExecuteExW(&mut info) == 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

fn finish_launch(
    direct: io::Result<()>,
    open: impl FnOnce() -> io::Result<()>,
) -> Result<(), String> {
    match direct {
        Err(e) if e.raw_os_error() == Some(ERROR_ELEVATION_REQUIRED as i32) => {
            open().map_err(|e| {
                if e.raw_os_error() == Some(ERROR_CANCELLED as i32) {
                    tr!(
                        "Запрос прав администратора отменён.",
                        "The administrator prompt was canceled."
                    )
                    .to_owned()
                } else {
                    trf!(
                        "Windows не смогла выполнить запуск с повышением прав: {e}",
                        "Windows could not launch with administrator rights: {e}"
                    )
                }
            })
        }
        result => result.map_err(|e| e.to_string()),
    }
}

fn resolve_launch(
    path: &Path,
    local: impl Fn(&Path) -> bool,
    read_link: impl FnOnce(&Path) -> Result<LaunchTarget, String>,
) -> Result<LaunchTarget, String> {
    if !local(path) {
        return Err(tr!(
            "Требуется файл EXE или LNK на локальном диске.",
            "Choose an EXE or LNK on a local drive."
        )
        .into());
    }
    if is_exe(path) {
        return Ok((path.to_owned(), String::new(), None));
    }
    let (target, args, wd) = read_link(path)?;
    if !local(&target) || !is_exe(&target) {
        return Err(tr!(
            "Ярлык должен указывать на локальный EXE",
            "The shortcut must point to a local EXE."
        )
        .into());
    }
    if wd
        .as_ref()
        .is_some_and(|p| !local(&p.join("validation.exe")))
    {
        return Err(tr!(
            "Неподдерживаемая рабочая папка ярлыка",
            "The shortcut uses an unsupported working directory."
        )
        .into());
    }
    Ok((target, args, wd))
}

pub fn dispatch(a: &AppEntry) -> Result<(), String> {
    let (exe, args, wd) = resolve_launch(&a.path, local_app, shortcut)?;
    if !exe.is_file() {
        return Err(trf!(
            "Файл не найден: {}",
            "File not found: {}",
            exe.display()
        ));
    }
    let mut cmd = Command::new(&exe);
    if !args.is_empty() {
        cmd.raw_arg(&args);
    }
    let directory = wd.as_deref().or_else(|| exe.parent());
    if let Some(dir) = directory {
        cmd.current_dir(dir);
    }
    finish_launch(cmd.spawn().map(drop), || {
        open_with_windows(&exe, &args, directory)
    })
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum StartupError {
    Windows(String),
}

impl std::fmt::Display for StartupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Windows(message) => f.write_str(message),
        }
    }
}

fn startup_error(message: &str) -> StartupError {
    StartupError::Windows(message.to_owned())
}

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVAL_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const LAYERS_KEY: &str = r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers";
const STARTUP_NAME: &str = "Denwir.AppLauncher";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Registration {
    Missing,
    Current,
    Other,
    Unknown,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Approval {
    NotRecorded,
    Allowed,
    Disabled,
    Unknown,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Elevation {
    NotMarked,
    Marked,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct StartupStatus {
    registration: Registration,
    approval: Approval,
    elevation: Elevation,
}
impl StartupStatus {
    pub(super) const fn unknown() -> Self {
        Self {
            registration: Registration::Unknown,
            approval: Approval::Unknown,
            elevation: Elevation::Unknown,
        }
    }

    pub(super) fn label(self) -> &'static str {
        match (self.registration, self.approval, self.elevation) {
            (Registration::Unknown, _, _) => {
                tr!("Запись не удалось проверить", "Could not check the entry")
            }
            (Registration::Current, Approval::Disabled, _) => {
                tr!("Отключено в Windows", "Disabled in Windows")
            }
            (Registration::Missing, Approval::Disabled, _) => tr!(
                "Нет записи; отключено в Windows",
                "Missing; disabled in Windows"
            ),
            (Registration::Other, Approval::Disabled, _) => tr!(
                "Другая копия; отключено Windows",
                "Other copy; disabled in Windows"
            ),
            (Registration::Missing, _, _) => tr!("Запись отсутствует", "Startup entry missing"),
            (Registration::Other, _, _) => tr!(
                "Запись другой копии или старый путь",
                "Other copy or old path"
            ),
            (Registration::Current, _, Elevation::Marked) => tr!(
                "Запуск от администратора мешает",
                "Run as administrator may block startup"
            ),
            (Registration::Current, Approval::Unknown, _)
            | (Registration::Current, _, Elevation::Unknown) => tr!(
                "Запись есть; статус Windows неизвестен",
                "Entry exists; Windows state unknown"
            ),
            (Registration::Current, _, Elevation::NotMarked) => tr!(
                "Запись настроена для этой копии",
                "Entry configured for this copy"
            ),
        }
    }

    pub(super) fn needs_sync(self, desired: bool) -> bool {
        if desired {
            matches!(
                self.registration,
                Registration::Missing | Registration::Other | Registration::Unknown
            )
        } else {
            matches!(
                self.registration,
                Registration::Current | Registration::Other | Registration::Unknown
            )
        }
    }
}

struct StartupKey(HKEY);
impl Drop for StartupKey {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}

fn registry_error(code: u32) -> StartupError {
    StartupError::Windows(trf!(
        "Не удалось открыть ключ автозапуска: {code}",
        "Could not open the startup registry key: {code}"
    ))
}

/// Missing key/value is different from denied access or malformed data.
fn registry_value(
    hive: HKEY,
    key: &str,
    name: &str,
    flags: u32,
) -> Result<Option<Vec<u8>>, StartupError> {
    let key = super::w(key);
    let name = super::w(name);
    let mut buffer = vec![0u8; 8192];
    let mut size = buffer.len() as u32;
    let r = unsafe {
        RegGetValueW(
            hive,
            key.as_ptr(),
            name.as_ptr(),
            flags,
            null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    match r {
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(None),
        0 if size as usize <= buffer.len() => {
            buffer.truncate(size as usize);
            Ok(Some(buffer))
        }
        code => Err(registry_error(code)),
    }
}

fn approval(value: Result<Option<Vec<u8>>, StartupError>) -> Approval {
    match value {
        Ok(None) => Approval::NotRecorded,
        Ok(Some(bytes)) if bytes.len() == 12 => {
            match u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) {
                2 | 6 => Approval::Allowed,
                3 | 7 => Approval::Disabled,
                _ => Approval::Unknown,
            }
        }
        _ => Approval::Unknown,
    }
}

fn layers_run_as_admin(bytes: &[u8]) -> Option<bool> {
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    let units = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| u16::from_le_bytes([p[0], p[1]]))
        .collect::<Vec<_>>();
    let text = String::from_utf16(&units).ok()?;
    Some(
        text.trim_end_matches('\0')
            .split_whitespace()
            .any(|token| token.eq_ignore_ascii_case("RUNASADMIN")),
    )
}
fn elevation(exe: &Path) -> Elevation {
    let Some(name) = exe.to_str() else {
        return Elevation::Unknown;
    };
    let mut unknown = false;
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        match registry_value(hive, LAYERS_KEY, name, RRF_RT_REG_SZ) {
            Ok(None) => {}
            Ok(Some(bytes)) => match layers_run_as_admin(&bytes) {
                Some(true) => return Elevation::Marked,
                Some(false) => {}
                None => unknown = true,
            },
            Err(_) => unknown = true,
        }
    }
    if unknown {
        Elevation::Unknown
    } else {
        Elevation::NotMarked
    }
}

fn command_for(exe: &Path) -> Vec<u8> {
    let mut command = vec![34u16];
    command.extend(exe.as_os_str().encode_wide());
    command.extend(super::w("\" --background"));
    command.into_iter().flat_map(u16::to_le_bytes).collect()
}

#[derive(Clone, Copy)]
struct StartupRegistry<'a> {
    run: &'a str,
    approval: &'a str,
    name: &'a str,
}

const STARTUP: StartupRegistry<'static> = StartupRegistry {
    run: RUN_KEY,
    approval: APPROVAL_KEY,
    name: STARTUP_NAME,
};

impl StartupRegistry<'_> {
    fn entry(self) -> Result<Option<Vec<u8>>, StartupError> {
        registry_value(HKEY_CURRENT_USER, self.run, self.name, RRF_RT_REG_SZ)
    }
    fn approval(self) -> Approval {
        approval(registry_value(
            HKEY_CURRENT_USER,
            self.approval,
            self.name,
            RRF_RT_REG_BINARY,
        ))
    }
    fn status(self, command: &[u8], elevation: Elevation) -> StartupStatus {
        let registration = match self.entry() {
            Ok(None) => Registration::Missing,
            Ok(Some(entry)) if entry == command => Registration::Current,
            Ok(Some(_)) => Registration::Other,
            Err(_) => Registration::Unknown,
        };
        StartupStatus {
            registration,
            approval: self.approval(),
            elevation,
        }
    }
    fn plan(self, command: Vec<u8>, enabled: bool) -> Result<StartupPlan, StartupError> {
        Ok(StartupPlan {
            expected: self.entry()?,
            command,
            enabled,
            confirmed: false,
        })
    }

    // Only explicit user actions reach this method. Re-read the exact entry both before
    // opening a writable key and on the writable handle, so stale confirmation is rejected.
    fn apply(self, plan: StartupPlan) -> Result<(), StartupError> {
        if plan.other_copy() && !plan.confirmed {
            return Err(startup_error(tr!(
                "Нужно подтвердить замену другой копии.",
                "Confirm the change to the other copy."
            )));
        }
        if self.entry()? != plan.expected {
            return Err(startup_error(tr!(
                "Запись автозапуска изменилась. Повторите действие.",
                "The startup entry changed. Try again."
            )));
        }
        if (plan.enabled && plan.expected.as_deref() == Some(plan.command.as_slice()))
            || (!plan.enabled && plan.expected.is_none())
        {
            return Ok(());
        }
        if plan.enabled {
            self.allow_enable()?;
        }
        let path = super::w(self.run);
        let name = super::w(self.name);
        let mut raw = null_mut();
        let access = KEY_QUERY_VALUE | KEY_SET_VALUE;
        let code = unsafe {
            if plan.enabled && plan.expected.is_none() {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    path.as_ptr(),
                    0,
                    null(),
                    REG_OPTION_NON_VOLATILE,
                    access,
                    null(),
                    &mut raw,
                    null_mut(),
                )
            } else {
                RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, access, &mut raw)
            }
        };
        if code != 0 {
            return Err(registry_error(code));
        }
        let key = StartupKey(raw);
        let final_entry = registry_value(key.0, "", self.name, RRF_RT_REG_SZ)?;
        if final_entry != plan.expected {
            return Err(startup_error(tr!(
                "Запись автозапуска изменилась. Повторите действие.",
                "The startup entry changed. Try again."
            )));
        }
        if plan.enabled {
            self.allow_enable()?;
        }
        let r = unsafe {
            if plan.enabled {
                RegSetValueExW(
                    key.0,
                    name.as_ptr(),
                    0,
                    REG_SZ,
                    plan.command.as_ptr(),
                    plan.command.len() as u32,
                )
            } else {
                RegDeleteValueW(key.0, name.as_ptr())
            }
        };
        if r != 0 {
            Err(StartupError::Windows(trf!(
                "Windows отклонила изменение автозапуска: {r}",
                "Windows rejected the startup change: {r}"
            )))
        } else {
            Ok(())
        }
    }
    fn allow_enable(self) -> Result<(), StartupError> {
        match self.approval() {
            Approval::NotRecorded | Approval::Allowed => Ok(()),
            Approval::Disabled => Err(startup_error(tr!(
                "Автозапуск отключён в Windows. Включите его в системных настройках.",
                "Startup is disabled in Windows. Enable it in system settings."
            ))),
            Approval::Unknown => Err(startup_error(tr!(
                "Не удалось проверить разрешение Windows. Запись не изменена.",
                "Could not verify Windows approval. Entry was not changed."
            ))),
        }
    }
}

pub(super) struct StartupPlan {
    expected: Option<Vec<u8>>,
    command: Vec<u8>,
    enabled: bool,
    confirmed: bool,
}
impl StartupPlan {
    pub(super) fn other_copy(&self) -> bool {
        self.expected
            .as_ref()
            .is_some_and(|entry| entry != &self.command)
    }
    pub(super) fn confirm(mut self) -> Self {
        self.confirmed = true;
        self
    }
}

pub(super) fn startup_status() -> StartupStatus {
    let Ok(exe) = std::env::current_exe() else {
        return StartupStatus::unknown();
    };
    STARTUP.status(&command_for(&exe), elevation(&exe))
}

pub(super) fn plan_startup(enabled: bool) -> Result<StartupPlan, StartupError> {
    let exe = std::env::current_exe().map_err(|e| StartupError::Windows(e.to_string()))?;
    STARTUP.plan(command_for(&exe), enabled)
}
pub(super) fn apply_startup(plan: StartupPlan) -> Result<(), StartupError> {
    STARTUP.apply(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn shortcut_round_trips_target_arguments_and_working_directory() {
        use windows::Win32::UI::Shell::ShellLink;

        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("fixture timestamp")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "applauncher-shortcut-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir(&dir).expect("create isolated fixture directory");
        let work = dir.join("work");
        std::fs::create_dir_all(&work).expect("work dir");
        let target = dir.join("runs.exe");
        std::fs::write(&target, b"").expect("fixture exe");
        let lnk = dir.join("fixture.lnk");
        let args = "--flag value";
        let args_wide = super::super::w(args);
        unsafe {
            let _apt = Apartment::initialize(COINIT_APARTMENTTHREADED as u32)
                .expect("initialize COM for shell link fixture");
            let link: IShellLinkW = create_com_instance(
                &ShellLink,
                None,
                windows::Win32::System::Com::CLSCTX_INPROC_SERVER,
            )
            .expect("create shell link");
            link.SetPath(PCWSTR(wide(&target).as_ptr()))
                .expect("set path");
            link.SetArguments(PCWSTR(args_wide.as_ptr()))
                .expect("set arguments");
            link.SetWorkingDirectory(PCWSTR(wide(&work).as_ptr()))
                .expect("set directory");
            let persist: IPersistFile = link.cast().expect("persist interface");
            persist
                .Save(PCWSTR(wide(&lnk).as_ptr()), true)
                .expect("save shortcut");
        }
        let (got_target, got_args, got_work) = shortcut(&lnk).expect("parse shortcut");
        // Windows can expand a short name in TEMP when persisting a Shell Link.
        let canonical = |path: &Path| path.canonicalize().expect("resolve fixture path");
        assert_eq!(canonical(&got_target), canonical(&target));
        assert_eq!(got_args, args);
        assert_eq!(
            canonical(&got_work.expect("working directory")),
            canonical(&work)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn approval_and_compatibility_are_conservative() {
        for (code, expected) in [
            (2u32, Approval::Allowed),
            (6, Approval::Allowed),
            (3, Approval::Disabled),
            (7, Approval::Disabled),
            (99, Approval::Unknown),
        ] {
            let mut value = vec![0; 12];
            value[..4].copy_from_slice(&code.to_le_bytes());
            assert_eq!(approval(Ok(Some(value))), expected);
        }
        assert_eq!(approval(Ok(None)), Approval::NotRecorded);
        assert_eq!(approval(Ok(Some(vec![2]))), Approval::Unknown);
        assert_eq!(approval(Err(startup_error("denied"))), Approval::Unknown);
        let utf16 = |s: &str| {
            s.encode_utf16()
                .chain([0])
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            layers_run_as_admin(&utf16("~ RUNASADMIN WIN8RTM")),
            Some(true)
        );
        assert_eq!(layers_run_as_admin(&utf16("~ runasadmin")), Some(true));
        assert_eq!(layers_run_as_admin(&utf16("NO_RUNASADMIN")), Some(false));
        assert_eq!(layers_run_as_admin(&[1]), None);
    }

    #[test]
    fn isolated_startup_registry_round_trip_ownership_and_disabled_approval() {
        use std::time::{SystemTime, UNIX_EPOCH};
        let prefix = format!(
            r"Software\Denwir.AppLauncher.Test.{}.{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        struct Cleanup(String);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, super::super::w(&self.0).as_ptr()) };
            }
        }
        let _cleanup = Cleanup(prefix.clone());
        let run = format!(r"{prefix}\Run");
        let approvals = format!(r"{prefix}\Approvals");
        let registry = StartupRegistry {
            run: &run,
            approval: &approvals,
            name: "Synthetic.AppLauncher",
        };
        let write = |path: &str, typ, bytes: &[u8]| {
            let mut raw = null_mut();
            let path = super::super::w(path);
            let name = super::super::w(registry.name);
            assert_eq!(
                unsafe {
                    RegCreateKeyExW(
                        HKEY_CURRENT_USER,
                        path.as_ptr(),
                        0,
                        null(),
                        REG_OPTION_NON_VOLATILE,
                        KEY_SET_VALUE,
                        null(),
                        &mut raw,
                        null_mut(),
                    )
                },
                0
            );
            let key = StartupKey(raw);
            assert_eq!(
                unsafe {
                    RegSetValueExW(
                        key.0,
                        name.as_ptr(),
                        0,
                        typ,
                        bytes.as_ptr(),
                        bytes.len() as u32,
                    )
                },
                0
            );
        };
        let command = command_for(Path::new(r"C:\Synthetic folder\AppLauncher.exe"));
        let moved = command_for(Path::new(r"C:\Moved folder\AppLauncher.exe"));
        assert_eq!(
            registry.status(&command, Elevation::NotMarked).registration,
            Registration::Missing
        );
        let plan = registry.plan(command.clone(), true).unwrap();
        assert!(!plan.other_copy());
        assert_eq!(registry.entry().unwrap(), None); // reading/planning does not create
        registry.apply(plan).unwrap();
        let status = registry.status(&command, Elevation::NotMarked);
        assert_eq!(status.registration, Registration::Current);
        assert!(!status.needs_sync(true));
        assert!(status.needs_sync(false));
        assert_eq!(registry.entry().unwrap(), Some(command.clone()));
        let mut off = vec![0; 12];
        off[0] = 3;
        write(&approvals, REG_BINARY, &off);
        assert_eq!(
            registry.status(&command, Elevation::NotMarked).approval,
            Approval::Disabled
        );
        assert!(registry
            .apply(registry.plan(moved.clone(), true).unwrap().confirm())
            .is_err());
        assert_eq!(registry.entry().unwrap(), Some(command.clone()));
        registry
            .apply(registry.plan(command.clone(), false).unwrap())
            .unwrap();
        assert_eq!(registry.entry().unwrap(), None);
        assert!(registry
            .apply(registry.plan(command.clone(), true).unwrap())
            .is_err());
        assert_eq!(registry.entry().unwrap(), None);
        assert_eq!(registry.approval(), Approval::Disabled);
        write(&approvals, REG_BINARY, &[2]);
        assert!(registry
            .apply(registry.plan(command.clone(), true).unwrap())
            .is_err());
        off[0] = 2;
        write(&approvals, REG_BINARY, &off);
        registry
            .apply(registry.plan(command.clone(), true).unwrap())
            .unwrap();
        assert_eq!(
            registry.status(&moved, Elevation::NotMarked).registration,
            Registration::Other
        );
        let plan = registry.plan(moved.clone(), true).unwrap();
        assert!(plan.other_copy());
        assert!(registry.apply(plan).is_err());
        let plan = registry.plan(moved.clone(), true).unwrap().confirm();
        let changed = command_for(Path::new(r"C:\Third folder\AppLauncher.exe"));
        write(&run, REG_SZ, &changed);
        assert!(registry.apply(plan).is_err());
        assert_eq!(registry.entry().unwrap(), Some(changed));
        registry
            .apply(registry.plan(moved.clone(), true).unwrap().confirm())
            .unwrap();
        assert_eq!(registry.entry().unwrap(), Some(moved.clone()));
        registry
            .apply(registry.plan(moved.clone(), false).unwrap())
            .unwrap();
        assert_eq!(registry.entry().unwrap(), None);
        assert_eq!(registry.approval(), Approval::Allowed);
        // An unexpected value type is unknown, not missing or replaceable.
        write(&run, REG_BINARY, &[1, 2, 3]);
        assert_eq!(
            registry.status(&command, Elevation::NotMarked).registration,
            Registration::Unknown
        );
        assert!(registry.plan(command, true).is_err());
        assert_eq!(
            registry_value(HKEY_CURRENT_USER, &run, registry.name, RRF_RT_REG_BINARY).unwrap(),
            Some(vec![1, 2, 3])
        );
    }

    #[test]
    fn local_volume_check_rejects_mapped_paths_before_use() {
        for p in [r"Z:\app.exe", r"Z:\app.lnk", r"Z:\work\validation.exe"] {
            for kind in 0..=7 {
                let allowed = local_app_with(Path::new(p), |root| {
                    assert_eq!(root, [90, 58, 92, 0]);
                    kind
                });
                assert_eq!(allowed, matches!(kind, 2 | 3 | 5 | 6));
            }
        }
        assert!(!local_app_with(
            Path::new(r"\\host\share\a.exe"),
            |_| panic!("invalid syntax")
        ));
    }

    #[test]
    fn launch_checks_entry_shortcut_target_and_working_directory() {
        let local = |p: &Path| {
            local_app_with(p, |root| match root[0] as u8 {
                b'C' => 3,
                b'R' => 2,
                _ => 4,
            })
        };
        for entry in [r"Z:\app.exe", r"Z:\app.lnk"] {
            assert!(resolve_launch(Path::new(entry), local, |_| panic!("must not open")).is_err());
        }
        let link = Path::new(r"C:\profile.lnk");
        for (target, dir, ok) in [
            (r"Z:\app.exe", r"C:\work", false),
            (r"C:\app.exe", r"Z:\work", false),
            (r"C:\nested.lnk", r"C:\work", false),
            (r"R:\app.exe", r"R:\work", true),
        ] {
            let got = resolve_launch(link, local, |_| {
                Ok((target.into(), "--test".into(), Some(dir.into())))
            });
            assert_eq!(got.is_ok(), ok);
            if ok {
                assert_eq!(
                    got.unwrap(),
                    (target.into(), "--test".into(), Some(dir.into()))
                );
            }
        }
    }

    #[test]
    fn shell_fallback_is_used_only_for_elevation_required() {
        let elevation_required = || {
            Err(io::Error::from_raw_os_error(
                ERROR_ELEVATION_REQUIRED as i32,
            ))
        };
        assert!(finish_launch(elevation_required(), || Ok(())).is_ok());
        assert!(finish_launch(Ok(()), || panic!("direct launch already succeeded")).is_ok());
        let missing = io::Error::from_raw_os_error(ERROR_FILE_NOT_FOUND as i32);
        let message = missing.to_string();
        assert_eq!(
            finish_launch(Err(missing), || panic!("unrelated errors must not retry")),
            Err(message)
        );
    }

    #[test]
    fn canceled_elevation_is_reported_as_a_failed_step() {
        let result = finish_launch(
            Err(io::Error::from_raw_os_error(
                ERROR_ELEVATION_REQUIRED as i32,
            )),
            || Err(io::Error::from_raw_os_error(ERROR_CANCELLED as i32)),
        );
        assert_eq!(
            result,
            Err(tr!(
                "Запрос прав администратора отменён.",
                "The administrator prompt was canceled."
            )
            .into())
        );
    }
}
