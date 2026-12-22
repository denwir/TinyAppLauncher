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
        ERROR_CANCELLED, ERROR_ELEVATION_REQUIRED, ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA,
    },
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
fn shortcut(path: &Path) -> Result<(PathBuf, String, Option<PathBuf>), String> {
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
        if !is_exe(&target) {
            return Err(tr!(
                "Ярлык должен указывать на локальный EXE",
                "The shortcut must point to a local EXE."
            )
            .into());
        }
        buf.fill(0);
        link.GetArguments(&mut buf).map_err(|e| e.to_string())?;
        let args = text(&buf)?;
        buf.fill(0);
        link.GetWorkingDirectory(&mut buf)
            .map_err(|e| e.to_string())?;
        let wd = text(&buf)?;
        let wd = if wd.is_empty() {
            None
        } else {
            let p = PathBuf::from(wd);
            if !valid_app_path(&p.join("validation.exe")) {
                return Err(tr!(
                    "Неподдерживаемая рабочая папка ярлыка",
                    "The shortcut uses an unsupported working directory."
                )
                .into());
            }
            Some(p)
        };
        Ok((target, args, wd))
    }
}
fn is_exe(p: &Path) -> bool {
    valid_app_path(p)
        && p.extension()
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

pub fn dispatch(a: &AppEntry) -> Result<(), String> {
    if !valid_app_path(&a.path) {
        return Err(tr!(
            "Неподдерживаемый тип приложения",
            "Unsupported application type."
        )
        .into());
    }
    let (exe, args, wd) = if is_exe(&a.path) {
        (a.path.clone(), String::new(), None)
    } else {
        shortcut(&a.path)?
    };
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum StartupChange {
    Reconcile,
    Explicit,
    Confirmed,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum StartupError {
    OtherCopy,
    Windows(String),
}

impl std::fmt::Display for StartupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::OtherCopy => f.write_str(tr!(
                "Запись автозапуска принадлежит другой копии AppLauncher.",
                "The startup entry belongs to another copy of AppLauncher."
            )),
            Self::Windows(message) => f.write_str(message),
        }
    }
}

fn update_startup(
    enabled: bool,
    missing: bool,
    owned: bool,
    change: StartupChange,
) -> Result<bool, StartupError> {
    if (enabled && owned) || (!enabled && missing) {
        return Ok(false);
    }
    if !missing && !owned && change != StartupChange::Confirmed {
        return if !enabled && change == StartupChange::Reconcile {
            Ok(false)
        } else {
            Err(StartupError::OtherCopy)
        };
    }
    Ok(true)
}

pub(super) fn startup(enabled: bool, change: StartupChange) -> Result<(), StartupError> {
    change_startup(enabled, change, true)
}

pub(super) fn check_startup_change(
    enabled: bool,
    change: StartupChange,
) -> Result<(), StartupError> {
    change_startup(enabled, change, false)
}

fn change_startup(enabled: bool, change: StartupChange, apply: bool) -> Result<(), StartupError> {
    let key = super::w("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let name = super::w("Denwir.AppLauncher");
    let exe = std::env::current_exe().map_err(|e| StartupError::Windows(e.to_string()))?;
    let mut command = vec![34u16];
    command.extend(exe.as_os_str().encode_wide());
    command.extend(super::w("\" --background"));
    let mut value = vec![0u16; 65536];
    let mut size = (value.len() * size_of::<u16>()) as u32;
    unsafe {
        let mut k = null_mut();
        let e = RegOpenKeyExW(HKEY_CURRENT_USER, key.as_ptr(), 0, KEY_QUERY_VALUE, &mut k);
        if e != 0 {
            return Err(StartupError::Windows(trf!(
                "Не удалось открыть ключ автозапуска: {e}",
                "Could not open the startup registry key: {e}"
            )));
        }
        let read = RegGetValueW(
            k,
            null(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            value.as_mut_ptr().cast(),
            &mut size,
        );
        RegCloseKey(k);
        let missing = read == ERROR_FILE_NOT_FOUND;
        // A value too long to read cannot be proven owned; the ownership
        // check below then refuses the change instead of erroring here.
        if read != 0 && !missing && read != ERROR_MORE_DATA {
            return Err(StartupError::Windows(trf!(
                "Не удалось прочитать запись автозапуска: {read}",
                "Could not read the startup entry: {read}"
            )));
        }
        let owned = read == 0 && value.get(..size as usize / 2) == Some(command.as_slice());
        if !update_startup(enabled, missing, owned, change)? || !apply {
            return Ok(());
        }
        let e = RegOpenKeyExW(HKEY_CURRENT_USER, key.as_ptr(), 0, KEY_SET_VALUE, &mut k);
        if e != 0 {
            return Err(StartupError::Windows(trf!(
                "Не удалось открыть ключ автозапуска для записи: {e}",
                "Could not open the startup registry key for writing: {e}"
            )));
        }
        let r = if enabled {
            RegSetValueExW(
                k,
                name.as_ptr(),
                0,
                REG_SZ,
                command.as_ptr().cast(),
                (command.len() * 2) as u32,
            )
        } else {
            let e = RegDeleteValueW(k, name.as_ptr());
            if e == ERROR_FILE_NOT_FOUND {
                0
            } else {
                e
            }
        };
        RegCloseKey(k);
        if r != 0 {
            Err(StartupError::Windows(trf!(
                "Windows отклонила изменение автозапуска: {r}",
                "Windows rejected the startup change: {r}"
            )))
        } else {
            Ok(())
        }
    }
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
    fn disabling_autostart_of_a_moved_copy_requires_confirmation() {
        use StartupChange::*;
        assert_eq!(update_startup(false, false, false, Reconcile), Ok(false));
        assert_eq!(
            update_startup(false, false, false, Explicit),
            Err(StartupError::OtherCopy)
        );
        assert_eq!(update_startup(false, false, false, Confirmed), Ok(true));
        assert_eq!(update_startup(false, false, true, Explicit), Ok(true));
        assert_eq!(update_startup(false, true, false, Explicit), Ok(false));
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
