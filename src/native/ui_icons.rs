//! Local executable resources only. No ShellExecute, shortcut resolution,
//! shell extensions, disk reads from drawing, or background polling.
use super::*;
use std::os::windows::ffi::OsStrExt;
use std::sync::Mutex;
use windows_sys::Win32::{
    Storage::FileSystem::GetDriveTypeW,
    UI::Shell::{DefSubclassProc, ExtractIconExW, RemoveWindowSubclass, SetWindowSubclass},
};

const READY: u32 = WM_APP + 42;
const DRIVE_FIXED: u32 = 3;

struct OwnedIcon(usize);
impl Drop for OwnedIcon {
    fn drop(&mut self) {
        unsafe { DestroyIcon(self.0 as HICON) };
    }
}

type Images = Vec<Option<OwnedIcon>>;
struct Request {
    hwnd: isize,
    generation: u64,
    paths: Vec<PathBuf>,
}
struct Worker {
    running: bool,
    next: Option<Request>,
    ready: Option<(u64, Images)>,
}
static GENERATION: AtomicU64 = AtomicU64::new(0);
static WORKER: Mutex<Worker> = Mutex::new(Worker {
    running: false,
    next: None,
    ready: None,
});

#[derive(Default)]
struct View {
    shown: bool,
    paths: Vec<PathBuf>,
    icons: Images,
}
thread_local! { static VIEW: RefCell<View> = RefCell::new(View::default()); }

unsafe fn extract(path: &std::path::Path) -> Option<OwnedIcon> {
    if !valid_app_path(path)
        || !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return None;
    }
    let file: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let drive = [file[0], b':' as u16, b'\\' as u16, 0];
    if GetDriveTypeW(drive.as_ptr()) != DRIVE_FIXED {
        return None;
    }
    let mut icon = null_mut();
    let result = ExtractIconExW(file.as_ptr(), 0, &mut icon, null_mut(), 1);
    let icon = (!icon.is_null()).then(|| OwnedIcon(icon as usize));
    if result == 1 {
        icon
    } else {
        None
    }
}

fn run_worker() {
    loop {
        let request = {
            let Ok(mut worker) = WORKER.lock() else {
                return;
            };
            let Some(request) = worker.next.take() else {
                worker.running = false;
                return;
            };
            request
        };
        let mut images = Vec::with_capacity(request.paths.len());
        for path in &request.paths {
            if GENERATION.load(Ordering::Acquire) != request.generation {
                break;
            }
            images.push(unsafe { extract(path) });
        }
        let Ok(mut worker) = WORKER.lock() else {
            return;
        };
        if GENERATION.load(Ordering::Acquire) == request.generation {
            worker.ready = Some((request.generation, images));
            // No application pointers are passed through a window message.
            if unsafe { PostMessageW(request.hwnd as HWND, READY, 0, 0) } == 0 {
                worker.ready = None;
            }
        }
    }
}

fn schedule(hwnd: HWND, shown: bool, view: &mut View) {
    view.icons.clear();
    let generation = GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    let Ok(mut worker) = WORKER.lock() else {
        return;
    };
    worker.ready = None;
    worker.next = (shown && !view.paths.is_empty()).then(|| Request {
        hwnd: hwnd as isize,
        generation,
        paths: view.paths.clone(),
    });
    if worker.next.is_some() && !worker.running {
        worker.running = std::thread::Builder::new()
            .name("applauncher-icons".into())
            .spawn(run_worker)
            .is_ok();
        if !worker.running {
            worker.next = None;
        }
    }
}

pub(super) fn set_apps(hwnd: HWND, apps: &[AppEntry]) {
    VIEW.with_borrow_mut(|view| {
        if view.paths.len() == apps.len()
            && view
                .paths
                .iter()
                .zip(apps)
                .all(|(path, app)| *path == app.path)
        {
            return;
        }
        view.paths = apps.iter().map(|app| app.path.clone()).collect();
        schedule(hwnd, view.shown, view);
    });
}

pub(super) unsafe fn attach(hwnd: HWND) {
    SetWindowSubclass(hwnd, Some(host_proc), 1, 0);
}

pub(super) fn row(index: usize) -> HICON {
    VIEW.with_borrow(|v| {
        index
            .checked_sub(1)
            .and_then(|i| v.icons.get(i))
            .and_then(Option::as_ref)
            .map_or(null_mut(), |icon| icon.0 as HICON)
    })
}

unsafe extern "system" fn host_proc(
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    sub_id: usize,
    _: usize,
) -> isize {
    match msg {
        WM_WINDOWPOSCHANGED if lp != 0 => {
            let flags = (*(lp as *const WINDOWPOS)).flags;
            if flags & (SWP_SHOWWINDOW | SWP_HIDEWINDOW) != 0 {
                let shown = flags & SWP_SHOWWINDOW != 0;
                VIEW.with_borrow_mut(|view| {
                    if shown != view.shown {
                        view.shown = shown;
                        schedule(hwnd, shown, view);
                    }
                });
            }
        }
        READY => {
            let ready = WORKER
                .lock()
                .ok()
                .and_then(|mut worker| worker.ready.take());
            if let Some((generation, images)) = ready {
                if GENERATION.load(Ordering::Acquire) == generation {
                    VIEW.with_borrow_mut(|view| view.icons = images);
                    InvalidateRect(GetDlgItem(hwnd, APPS as i32), null(), 0);
                }
            }
            return 0;
        }
        WM_NCDESTROY => {
            VIEW.with_borrow_mut(|view| {
                *view = View::default();
                schedule(hwnd, false, view);
            });
            RemoveWindowSubclass(hwnd, Some(host_proc), sub_id);
        }
        _ => (),
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}
