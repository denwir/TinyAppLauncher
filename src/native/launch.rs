use applauncher::{valid_app_path, AppEntry};
use std::{
    ffi::c_void,
    io,
    os::windows::{ffi::OsStrExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
    ptr::{null, null_mut},
};
use windows_sys::{
    core::GUID,
    Win32::{
        Foundation::{ERROR_CANCELLED, ERROR_ELEVATION_REQUIRED, ERROR_FILE_NOT_FOUND},
        System::{Com::*, Registry::*},
        UI::{
            Shell::{ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW},
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
};
type V = *mut c_void;
unsafe fn entry(p: V, i: usize) -> *const c_void {
    *(*(p as *const *const *const c_void)).add(i)
}
struct Interface(V);
impl Drop for Interface {
    fn drop(&mut self) {
        unsafe {
            let f: unsafe extern "system" fn(V) -> u32 = std::mem::transmute(entry(self.0, 2));
            f(self.0);
        }
    }
}
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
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
    const CLS: GUID = GUID::from_u128(0x00021401_0000_0000_c000_000000000046);
    const LINK: GUID = GUID::from_u128(0x000214f9_0000_0000_c000_000000000046);
    const PERSIST: GUID = GUID::from_u128(0x0000010b_0000_0000_c000_000000000046);
    unsafe {
        check(CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32))?;
        let _apt = Apartment;
        let mut link = null_mut();
        check(CoCreateInstance(
            &CLS,
            null_mut(),
            CLSCTX_INPROC_SERVER,
            &LINK,
            &mut link,
        ))?;
        let link = Interface(link);
        let query: unsafe extern "system" fn(V, *const GUID, *mut V) -> i32 =
            std::mem::transmute(entry(link.0, 0));
        let mut persist = null_mut();
        check(query(link.0, &PERSIST, &mut persist))?;
        let persist = Interface(persist);
        let load: unsafe extern "system" fn(V, *const u16, u32) -> i32 =
            std::mem::transmute(entry(persist.0, 5));
        check(load(persist.0, wide(path).as_ptr(), 0))?;
        let get_path: unsafe extern "system" fn(V, *mut u16, i32, V, u32) -> i32 =
            std::mem::transmute(entry(link.0, 3));
        let mut buf = vec![0u16; 32768];
        check(get_path(
            link.0,
            buf.as_mut_ptr(),
            buf.len() as i32,
            null_mut(),
            0,
        ))?;
        let target = PathBuf::from(text(&buf)?);
        if !is_exe(&target) {
            return Err("Ярлык должен указывать на локальный EXE".into());
        }
        let get: unsafe extern "system" fn(V, *mut u16, i32) -> i32 =
            std::mem::transmute(entry(link.0, 10));
        buf.fill(0);
        check(get(link.0, buf.as_mut_ptr(), buf.len() as i32))?;
        let args = text(&buf)?;
        let get: unsafe extern "system" fn(V, *mut u16, i32) -> i32 =
            std::mem::transmute(entry(link.0, 8));
        buf.fill(0);
        check(get(link.0, buf.as_mut_ptr(), buf.len() as i32))?;
        let wd = text(&buf)?;
        let wd = if wd.is_empty() {
            None
        } else {
            let p = PathBuf::from(wd);
            if !valid_app_path(&p.join("validation.exe")) {
                return Err("Неподдерживаемая рабочая папка ярлыка".into());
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
        let hr = CoInitializeEx(
            null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        if hr < 0 {
            return Err(io::Error::other(format!("COM HRESULT 0x{:08X}", hr as u32)));
        }
        let _apartment = Apartment;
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
                    "Запрос прав администратора отменён.".to_owned()
                } else {
                    format!("Windows не смогла выполнить запуск с повышением прав: {e}")
                }
            })
        }
        result => result.map_err(|e| e.to_string()),
    }
}

pub fn dispatch(a: &AppEntry) -> Result<(), String> {
    if !valid_app_path(&a.path) {
        return Err("Неподдерживаемый тип приложения".into());
    }
    let (exe, args, wd) = if is_exe(&a.path) {
        (a.path.clone(), String::new(), None)
    } else {
        shortcut(&a.path)?
    };
    if !exe.is_file() {
        return Err(format!("Файл не найден: {}", exe.display()));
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

pub fn startup(enabled: bool) -> Result<(), String> {
    let key = super::w("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let name = super::w("Denwir.AppLauncher");
    unsafe {
        let mut k = null_mut();
        let e = RegOpenKeyExW(HKEY_CURRENT_USER, key.as_ptr(), 0, KEY_SET_VALUE, &mut k);
        if e != 0 {
            return Err(format!("Не удалось открыть ключ автозапуска: {e}"));
        }
        let r = if enabled {
            let exe = std::env::current_exe();
            match exe {
                Ok(exe) => {
                    let mut val = vec![34u16];
                    val.extend(exe.as_os_str().encode_wide());
                    val.extend(super::w("\" --background"));
                    RegSetValueExW(
                        k,
                        name.as_ptr(),
                        0,
                        REG_SZ,
                        val.as_ptr().cast(),
                        (val.len() * 2) as u32,
                    )
                }
                Err(e) => {
                    RegCloseKey(k);
                    return Err(e.to_string());
                }
            }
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
            Err(format!("Windows отклонила изменение автозапуска: {r}"))
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(result, Err("Запрос прав администратора отменён.".into()));
    }
}
