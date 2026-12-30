type Text = (&'static str, &'static str);
const EDITOR_TITLE: Text = (
    "AppLauncher • Профили запуска",
    "AppLauncher • Launch profiles",
);
static ENGLISH: AtomicBool = AtomicBool::new(false);

fn language() -> Language {
    if ENGLISH.load(Ordering::Relaxed) {
        Language::English
    } else {
        Language::Russian
    }
}

fn set_language(language: Language) {
    ENGLISH.store(language == Language::English, Ordering::Relaxed);
}

fn localize((russian, english): Text) -> &'static str {
    language().text(russian, english)
}

macro_rules! tr {
    ($ru:literal, $en:literal) => {
        localize(($ru, $en))
    };
}

macro_rules! trf {
    ($ru:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        match language() {
            Language::Russian => format!($ru $(, $arg)*),
            Language::English => format!($en $(, $arg)*),
        }
    };
}

mod about;
mod badge;
mod badge_child;
mod corners;
mod editor_placement;
mod external_reorder;
mod foreground_visual;
mod launch;
mod layered;
mod native_layout;
mod profile_icons;
mod surface;
mod taskbar_frame;
use taskbar_frame::{Frame, PanelGeometry};
mod typography;
mod ui;
use crate::placement::Slot;
mod placement_status;
mod probe_process;
use applauncher::*;
use placement_status::PlacementStatus;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering},
};
use windows_sys::Win32::System::Com::*;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::{LibraryLoader::*, Threading::*},
    UI::{
        Accessibility::*,
        Controls::{WM_MOUSEHOVER, WM_MOUSELEAVE},
        HiDpi::*,
        Input::KeyboardAndMouse::*,
        WindowsAndMessaging::*,
    },
};
pub(super) fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
const HOST: &str = "Denwir.AppLauncher.Editor.v1";
const BUTTON: &str = "Denwir.AppLauncher.Action.v1";
const ACT: u32 = WM_APP + 1;
const RECHECK: u32 = WM_APP + 2;
const DONE: u32 = WM_APP + 3;
const MENU: u32 = WM_APP + 5;
const HOVER: u32 = WM_APP + 7;
const SELECT: u32 = WM_APP + 8;
const ADD_APPLICATION: u32 = WM_APP + 9;
const RESTORE_BADGE_ORDER: u32 = WM_APP + 10;
const RESTORE_ORDER_TIMER: usize = 74;
const PLACEMENT_TIMER: usize = 73;
const EXIT_TIMER: usize = 75;
const PROOF_TIMER: usize = 76;
const RETRY_MESSAGES_TIMER: usize = 77;
const EXTERNAL_SETTLE_TIMER: usize = 78;
const FOREGROUND_STAGE_TIMER: usize = 79;
const SURFACE: &str = "Denwir.AppLauncher.Flyout.v1";
type Batch = (String, Vec<StepReport>);
// Only the holder of GATE can publish. Reserve room before starting work so
// a slow UI can never discard a completed batch, even when notifications coalesce.
const REPORT_CAPACITY: usize = 16;
type Reports = std::sync::Mutex<std::collections::VecDeque<Batch>>;
static REPORT: Reports = Reports::new(std::collections::VecDeque::new());
static PROOF: std::sync::Mutex<Option<(u64, probe_process::Proof)>> = std::sync::Mutex::new(None);
static EPOCH: AtomicU64 = AtomicU64::new(1);
const GEOMETRY_READY: u32 = WM_APP + 6;
static BUTTON_HANDLE: AtomicIsize = AtomicIsize::new(0);
static MAIN: AtomicIsize = AtomicIsize::new(0);
static SHELL_HWND: AtomicIsize = AtomicIsize::new(0);
static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
static FOREGROUND_COVERS_PANEL: AtomicBool = AtomicBool::new(false);
static DIRTY_GEOMETRY: AtomicBool = AtomicBool::new(false);
static GATE: RunGate = RunGate::new();

fn saved_profile(config: &Config, id: u64) -> Option<&Profile> {
    config.profiles.iter().find(|profile| profile.id == id)
}

fn next_profile_id(saved: &Config, draft: &Config) -> u64 {
    let mut id = 1;
    while saved_profile(saved, id).is_some() || saved_profile(draft, id).is_some() {
        id += 1;
    }
    id
}

// A selected picker profile is consumed once, after a hidden fresh proof
// of the same frame and shell generation.
struct PendingSelection<'a> {
    placement: (u64, Slot),
    frame: Frame,
    profile: Profile,
    // Reserve at the real gesture, not after a slow proof. Dropping stale
    // intent releases the gate; it can never turn a formerly busy click
    // into a delayed launch.
    guard: RunGuard<'a>,
}

impl<'a> PendingSelection<'a> {
    fn confirm(self, placement: (u64, Slot), frame: Frame) -> Option<(Profile, RunGuard<'a>)> {
        (self.placement == placement && self.frame == frame).then_some((self.profile, self.guard))
    }
}

fn report_queue(reports: &Reports) -> std::sync::MutexGuard<'_, std::collections::VecDeque<Batch>> {
    reports.lock().unwrap_or_else(|e| e.into_inner())
}

fn admit_report<'a>(reports: &Reports, guard: RunGuard<'a>) -> Option<RunGuard<'a>> {
    (report_queue(reports).len() < REPORT_CAPACITY).then_some(guard)
}

fn publish_batch(
    reports: &Reports,
    guard: RunGuard<'_>,
    batch: Batch,
    post: impl FnOnce() -> bool,
    fallback: impl FnOnce(),
) {
    report_queue(reports).push_back(batch);
    drop(guard);
    if !post() {
        fallback();
    }
}

fn launch_finished(worker: Option<&std::thread::JoinHandle<()>>) -> bool {
    worker.is_none_or(|worker| worker.is_finished())
}

thread_local! {static DEFER:Cell<u32>=const{Cell::new(0)};static STATE:RefCell<Option<State>>=const{RefCell::new(None)};static SHELL_MSG:Cell<u32>=const{Cell::new(0)};}
struct State {
    proof_worker: Option<std::thread::JoinHandle<()>>,
    launch_worker: Option<std::thread::JoinHandle<()>>,
    exiting: bool,
    ready: bool,
    probing: bool,
    needs_probe: bool,
    retry_attempt: usize,
    probe_geometry: Option<PanelGeometry>,
    authorized: Option<(u64, Slot)>,
    pending: Option<PendingSelection<'static>>,
    host: HWND,
    button: HWND,
    icon16: HICON,
    icon32: HICON,
    path: PathBuf,
    config: Config,
    draft: Config,
    profile_layout: ProfileLayout,
    draft_layout: ProfileLayout,
    layout_error: Option<String>,
    placement_status: PlacementStatus,
    startup_status: launch::StartupStatus,
    sel: usize,
    load_error: Option<String>,
    font: HFONT,
    dpi: u32,
    editor_maximized: bool,
    fg_hook: HWINEVENTHOOK,
    shell_hook: HWINEVENTHOOK,
    status: String,
}
fn with(f: impl FnOnce(&mut State)) {
    let owned = STATE.with(|s| {
        if let Ok(mut b) = s.try_borrow_mut() {
            if let Some(s) = b.as_mut() {
                f(s)
            }
            true
        } else {
            false
        }
    });
    if owned {
        let bits = DEFER.replace(0);
        let h = MAIN.load(Ordering::Acquire) as HWND;
        if bits != 0 && !h.is_null() {
            unsafe {
                for (i, msg) in [
                    SHELL_MSG.get(),
                    WM_SETTINGCHANGE,
                    RECHECK,
                    ACT,
                    DONE,
                    GEOMETRY_READY,
                ]
                .iter()
                .enumerate()
                {
                    if bits & (1 << i) != 0 && *msg != 0 && PostMessageW(h, *msg, 0, 0) == 0 {
                        DEFER.set(DEFER.get() | (1 << i));
                    }
                }
                if DEFER.get() != 0 {
                    SetTimer(h, RETRY_MESSAGES_TIMER, 50, None);
                }
            }
        }
    }
}
fn error(hwnd: HWND, text: &str) {
    unsafe {
        MessageBoxW(
            hwnd,
            w(text).as_ptr(),
            w("AppLauncher").as_ptr(),
            MB_OK | MB_ICONWARNING,
        );
    }
}
fn confirm(hwnd: HWND, text: &str) -> bool {
    unsafe {
        MessageBoxW(
            hwnd,
            w(text).as_ptr(),
            w("AppLauncher").as_ptr(),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
        ) == IDYES
    }
}
fn icon(px: i32) -> HICON {
    icon_from_ico(include_bytes!("../../assets/AppLauncher.ico"), px)
}

fn icon_from_ico(ico: &[u8], px: i32) -> HICON {
    let pick = || -> Option<HICON> {
        let n = u16::from_le_bytes(ico.get(4..6)?.try_into().ok()?) as usize;
        let entries = ico.get(6..6 + n * 16)?;
        let entry = entries
            .as_chunks::<16>()
            .0
            .iter()
            .min_by_key(|e| (if e[0] == 0 { 256 } else { e[0] as i32 } - px).abs())?;
        let off = u32::from_le_bytes(entry[12..16].try_into().ok()?) as usize;
        let len = u32::from_le_bytes(entry[8..12].try_into().ok()?) as usize;
        let bytes = ico.get(off..off.checked_add(len)?)?;
        if bytes.is_empty() {
            return None;
        }
        let image = unsafe {
            CreateIconFromResourceEx(
                bytes.as_ptr(),
                len as u32,
                1,
                0x30000,
                px,
                px,
                LR_DEFAULTCOLOR,
            )
        };
        (!image.is_null()).then_some(image)
    };
    // Callers destroy the returned icon, so copy the shared stock icon.
    pick().unwrap_or_else(|| unsafe { CopyIcon(LoadIconW(null_mut(), IDI_APPLICATION)) })
}
unsafe fn register(class: &str, proc: WNDPROC, ic: HICON, inst: HINSTANCE) -> bool {
    let name = w(class);
    let c = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: if class == BUTTON { CS_DBLCLKS } else { 0 },
        lpfnWndProc: proc,
        hInstance: inst,
        hIcon: ic,
        hIconSm: ic,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hbrBackground: null_mut(),
        lpszClassName: name.as_ptr(),
        ..std::mem::zeroed()
    };
    RegisterClassExW(&c) != 0
}
fn config_path() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("Denwir")
            .join("AppLauncher")
            .join("config.json"),
    )
}

fn is_config_temp_name(name: &str) -> bool {
    name.strip_prefix(".applauncher-")
        .and_then(|name| name.strip_suffix(".tmp"))
        .and_then(|name| name.split_once('-'))
        .is_some_and(|(pid, nonce)| {
            !pid.is_empty()
                && !nonce.is_empty()
                && pid.bytes().all(|byte| byte.is_ascii_digit())
                && nonce.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn clean_stale_config_temp(dir: &Path) {
    // A crash between the temp write and the replace leaves .applauncher-*.tmp.
    let cutoff = std::time::SystemTime::now().checked_sub(std::time::Duration::from_secs(86400));
    let _ = std::fs::read_dir(dir).map(|entries| {
        for entry in entries.flatten() {
            let name_str = entry.file_name();
            let Some(name) = name_str.to_str() else {
                continue;
            };
            if is_config_temp_name(name) && entry.file_type().is_ok_and(|kind| kind.is_file()) {
                let stale = entry
                    .metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .zip(cutoff)
                    .is_some_and(|(m, c)| m <= c);
                if stale {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    });
}

pub fn run() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let args: Option<Vec<_>> = std::env::args_os()
            .skip(1)
            .map(|s| s.into_string().ok())
            .collect();
        if args.as_deref().is_some_and(probe_process::run_worker) {
            return;
        }
        let mode = args.map(startup_mode).unwrap_or(StartupMode::Invalid);
        match mode {
            StartupMode::Invalid => return,
            StartupMode::Diagnose => {
                let placement = config_path()
                    .and_then(|path| load_config(&path).ok())
                    .map_or_else(WidgetPlacement::default, |config| config.widget_placement);
                match probe_process::probe(placement) {
                    Ok(((x, y, w, h), _)) => {
                        println!("placement=available x={x} y={y} w={w} h={h}")
                    }
                    Err(reason) => println!("placement=hidden reason={reason}"),
                }
                return;
            }
            _ => {}
        }
        let Some(path) = config_path() else {
            error(
                null_mut(),
                tr!(
                    "Не задана папка LOCALAPPDATA.",
                    "The LOCALAPPDATA folder is unavailable."
                ),
            );
            return;
        };
        let background = mode == StartupMode::Resident;
        let mutex = CreateMutexW(
            null(),
            0,
            w("Local\\Denwir.AppLauncher.Singleton.v1").as_ptr(),
        );
        let last = GetLastError();
        if mutex.is_null() {
            error(
                null_mut(),
                tr!(
                    "Не удалось открыть блокировку экземпляра.",
                    "Could not open the single-instance lock."
                ),
            );
            return;
        }
        if last == ERROR_ALREADY_EXISTS {
            if !background {
                let mut posted = false;
                // Two bounded passes: the first instance may still be creating
                // its host window when the second copy wins the mutex race.
                for pass in 0..2 {
                    for _ in 0..30 {
                        let h = FindWindowW(w(HOST).as_ptr(), null());
                        if !h.is_null() {
                            let mut pid = 0;
                            GetWindowThreadProcessId(h, &mut pid);
                            AllowSetForegroundWindow(pid);
                            posted = PostMessageW(h, ACT, 0, 0) != 0;
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(45));
                    }
                    if posted || pass == 1 {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(150));
                }
                if !posted {
                    error(
                        null_mut(),
                        tr!(
                            "Не удалось передать команду запущенной копии AppLauncher.",
                            "Could not contact the running copy of AppLauncher."
                        ),
                    );
                }
            }
            CloseHandle(mutex);
            return;
        }
        // Take the resident snapshot once the single-instance lock is established.
        let (config, load_error) = match load_config(&path) {
            Ok(config) => (config, None),
            Err(error) => (Config::default(), Some(error)),
        };
        let (profile_layout, layout_error) = match load_profile_layout(&path) {
            Ok(layout) => (layout, None),
            Err(error) => (ProfileLayout::List, Some(error)),
        };
        set_language(config.language);
        let _com = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        clean_stale_config_temp(path.parent().unwrap_or(Path::new(".")));
        let inst = GetModuleHandleW(null());
        let ic = icon(32);
        let small = icon(20);
        if !register(HOST, Some(editor_proc), ic, inst)
            || !register(BUTTON, Some(button_proc), small, inst)
            || !register(SURFACE, Some(surface::proc), small, inst)
        {
            error(
                null_mut(),
                tr!(
                    "Не удалось зарегистрировать окна Windows.",
                    "Could not register the application windows."
                ),
            );
            CloseHandle(mutex);
            return;
        }
        let host = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            w(HOST).as_ptr(),
            w(localize(EDITOR_TITLE)).as_ptr(),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1060,
            690,
            null_mut(),
            null_mut(),
            inst,
            null(),
        );
        if host.is_null() {
            error(
                null_mut(),
                tr!(
                    "Не удалось создать окно настроек.",
                    "Could not create the settings window."
                ),
            );
            CloseHandle(mutex);
            return;
        }
        // The experiment creates only a real child after the first verified slot.
        let btn = null_mut();
        SHELL_MSG.set(RegisterWindowMessageW(w("TaskbarCreated").as_ptr()));
        let fg = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            null_mut(),
            Some(win_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let sel = config
            .primary
            .and_then(|id| config.profiles.iter().position(|p| p.id == id))
            .unwrap_or(0);
        let dpi = GetDpiForWindow(host).max(96);
        SetWindowPos(
            host,
            null_mut(),
            0,
            0,
            1060 * dpi as i32 / 96,
            690 * dpi as i32 / 96,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let editor_maximized = editor_placement::restore(host, &path);
        MAIN.store(host as isize, Ordering::Release);
        let dpi = GetDpiForWindow(host).max(96);
        let mut s = State {
            ready: false,
            probing: false,
            needs_probe: false,
            retry_attempt: 0,
            probe_geometry: None,
            authorized: None,
            pending: None,
            host,
            button: btn,
            icon16: small,
            icon32: ic,
            path,
            draft: config.clone(),
            profile_layout,
            draft_layout: profile_layout,
            layout_error,
            placement_status: PlacementStatus::Unchecked,
            startup_status: launch::StartupStatus::unknown(),
            config,
            sel,
            load_error,
            font: null_mut(),
            dpi,
            editor_maximized,
            fg_hook: fg,
            shell_hook: null_mut(),
            status: String::new(),
            launch_worker: None,
            proof_worker: None,
            exiting: false,
        };
        s.connect_shell();
        STATE.with(|v| *v.borrow_mut() = Some(s));
        if !background {
            with(|s| s.open())
        }
        PostMessageW(host, RECHECK, 0, 0);
        let mut msg: MSG = std::mem::zeroed();
        loop {
            let result = GetMessageW(&mut msg, null_mut(), 0, 0);
            if result <= 0 {
                if result < 0 {
                    let code = GetLastError();
                    error(
                        host,
                        &trf!(
                            "Не удалось прочитать очередь сообщений Windows ({code}).",
                            "Could not read the Windows message queue ({code})."
                        ),
                    );
                }
                break;
            }
            if surface::pretranslate(&msg) {
                continue;
            }
            if IsWindowVisible(host) != 0 && (msg.hwnd == host || IsChild(host, msg.hwnd) != 0) {
                if msg.message == WM_KEYDOWN && msg.wParam == VK_ESCAPE as usize {
                    if !ui::reorder::cancel() {
                        SendMessageW(host, WM_CLOSE, 0, 0);
                    }
                    continue;
                }
                if msg.message == WM_KEYDOWN
                    && msg.wParam == b'S' as usize
                    && GetKeyState(VK_CONTROL as i32) < 0
                {
                    SendMessageW(host, WM_COMMAND, ui::SAVE, 0);
                    continue;
                }
                if msg.message == WM_KEYDOWN && msg.wParam == VK_F5 as usize {
                    SendMessageW(host, WM_COMMAND, ui::RUN, 0);
                    continue;
                }
                if IsDialogMessageW(host, &msg) != 0 {
                    continue;
                }
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        surface::close();
        MAIN.store(0, Ordering::Release);
        with(|s| {
            if let Some(worker) = s.proof_worker.take() {
                let _ = worker.join();
            }
            s.remember_editor();
            if !s.fg_hook.is_null() {
                UnhookWinEvent(s.fg_hook);
            }
            if !s.shell_hook.is_null() {
                UnhookWinEvent(s.shell_hook);
            }
            if !s.font.is_null() {
                DeleteObject(s.font);
            }
            s.retire_badge();
            DestroyWindow(s.host);
            DestroyIcon(s.icon16);
            DestroyIcon(s.icon32);
        });
        if _com >= 0 {
            CoUninitialize()
        }
        CloseHandle(mutex);
    }
}
thread_local! {
    static LAST_FRAME: Cell<Option<Frame>> = const { Cell::new(None) };
    static LAST_NATIVE_LAYOUT: RefCell<Option<NativeLayoutProof>> = const { RefCell::new(None) };
    static NATIVE_VISUAL_CHECK: Cell<bool> = const { Cell::new(false) };
    static SHELL_PID: Cell<u32> = const { Cell::new(0) };
    static LAST_FOREGROUND: Cell<isize> = const { Cell::new(0) };
    static LAST_SHELL_FOCUS: Cell<Option<(isize, i32, i32)>> = const { Cell::new(None) };
    static TASKBAR_CHILDREN: RefCell<HashMap<isize, Option<Rect>>> = RefCell::new(HashMap::new());
    static PANEL_OVERLAYS: RefCell<HashMap<isize, PanelOverlay>> = RefCell::new(HashMap::new());
}
#[derive(Clone, Copy)]
struct PanelOverlay {
    bounds: Rect,
    blocks_placement: bool,
}
// A full published proof can recognize a duplicate *native* parent order
// notification, never an accessibility/client-tree mutation.
struct NativeLayoutProof {
    generation: u64,
    frame: Frame,
    foreground: isize,
    foreground_pid: u32,
    layout: native_layout::Snapshot,
}

fn clear_native_layout() {
    foreground_visual::clear_context_focus();
    LAST_NATIVE_LAYOUT.with(|cache| *cache.borrow_mut() = None);
}

unsafe fn remember_native_layout(generation: u64, frame: Frame, badge: HWND) {
    let foreground = GetForegroundWindow();
    let foreground_pid = crate::placement::pid(foreground);
    let captured = native_layout::capture(frame.geometry.shell as HWND, badge)
        .filter(|_| {
            !foreground.is_null()
                && foreground_pid != 0
                && foreground == GetForegroundWindow()
                && frame.matches(PanelGeometry::current())
                && generation == EPOCH.load(Ordering::Acquire)
                && !DIRTY_GEOMETRY.load(Ordering::Acquire)
                && LAST_FRAME.get() == Some(frame)
        })
        .map(|layout| NativeLayoutProof {
            generation,
            frame,
            foreground: foreground as isize,
            foreground_pid,
            layout,
        });
    let receipt_fg = captured
        .as_ref()
        .map_or(null_mut(), |p| p.foreground as HWND);
    LAST_NATIVE_LAYOUT.with(|cache| *cache.borrow_mut() = captured);
    foreground_visual::remember_receipt(frame.geometry.shell as HWND, receipt_fg);
}

unsafe fn same_native_layout(generation: u64, frame: Frame, badge: HWND, fg: HWND) -> bool {
    let Some(actual) = native_layout::capture(frame.geometry.shell as HWND, badge) else {
        return false;
    };
    if GetForegroundWindow() != fg {
        return false;
    }
    let foreground_pid = crate::placement::pid(fg);
    LAST_NATIVE_LAYOUT.with(|cache| {
        cache.borrow().as_ref().is_some_and(|prior| {
            prior.generation == generation
                && prior.frame == frame
                && prior.foreground == fg as isize
                && prior.foreground_pid == foreground_pid
                && prior.layout == actual
        })
    })
}

unsafe fn native_visual_geometry_current(generation: u64, frame: Frame, badge: HWND) -> bool {
    let shell = frame.geometry.shell as HWND;
    !DIRTY_GEOMETRY.load(Ordering::Acquire)
        && EPOCH.load(Ordering::Acquire) == generation
        && LAST_FRAME.get() == Some(frame)
        && BUTTON_HANDLE.load(Ordering::Acquire) == badge as isize
        && IsWindowVisible(badge) != 0
        && badge_child::matches(badge, shell, frame.slot, frame.geometry.dpi)
        && frame.matches(PanelGeometry::current())
        && crate::placement::panel_overlays(shell, frame.geometry.panel).is_some_and(|windows| {
            windows.iter().all(|(other, bounds)| {
                *other == badge as isize || !bounds.intersects(frame.protected())
            })
        })
}

unsafe fn native_visual_geometry_live(
    generation: u64,
    frame: Frame,
    badge: HWND,
    fg: HWND,
) -> bool {
    native_visual_geometry_current(generation, frame, badge)
        && !fg.is_null()
        && fg == GetForegroundWindow()
}
unsafe fn native_visual_live(generation: u64, frame: Frame, badge: HWND, fg: HWND) -> bool {
    native_visual_geometry_live(generation, frame, badge, fg)
        && !crate::placement::foreground_blocks_taskbar(fg, frame.geometry.shell as HWND)
}

unsafe fn visual_mouse_mode(badge: HWND, passive: bool) -> bool {
    BUTTON_HANDLE.load(Ordering::Acquire) == badge as isize
        && badge_child::local(badge)
        && taskbar_frame::pass_mouse(badge, passive)
        && SetWindowPos(
            badge,
            null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        ) != 0
}

unsafe fn hide_uncertain_visual(badge: HWND) {
    if BUTTON_HANDLE.load(Ordering::Acquire) == badge as isize && badge_child::local(badge) {
        // Do not restore an uncertain input surface before it is hidden.
        SetWindowPos(
            badge,
            null_mut(),
            0,
            0,
            0,
            0,
            SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        if IsWindowVisible(badge) == 0 {
            visual_mouse_mode(badge, false);
        }
    }
}

unsafe fn unchanged_parent_order(shell: HWND) -> bool {
    // All input belongs to the GUI thread. Reentrant actions are rejected while
    // we have the exact own child temporarily in pass-through mode.
    if NATIVE_VISUAL_CHECK.replace(true) {
        return false;
    }
    let unchanged = (|| {
        let Some(frame) = LAST_FRAME.get() else {
            return false;
        };
        let generation = EPOCH.load(Ordering::Acquire);
        let badge = BUTTON_HANDLE.load(Ordering::Acquire) as HWND;
        let fg = GetForegroundWindow();
        let idle = STATE.with(|state| {
            state.try_borrow().is_ok_and(|state| {
                state.as_ref().is_some_and(|state| {
                    !state.probing
                        && !state.exiting
                        && state.pending.is_none()
                        && state.authorized == Some((generation, frame.slot))
                        && state.button == badge
                })
            })
        });
        let mut cursor = POINT::default();
        if !idle
            || !surface::idle()
            || ARM.get()
            || GetAsyncKeyState(VK_LBUTTON as i32) < 0
            || GetAsyncKeyState(VK_RBUTTON as i32) < 0
            || GetCursorPos(&mut cursor) == 0
            || WindowFromPoint(cursor) == badge
            || frame.geometry.shell != shell as isize
            || GetWindowLongPtrW(badge, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT != 0
            || !native_visual_live(generation, frame, badge, fg)
            || !native_layout::badge_hits(badge, frame.slot)
            || !same_native_layout(generation, frame, badge, fg)
        {
            return false;
        }
        // Unlike a hit on our own opaque pixels, pass-through independently
        // exposes every sampled Explorer backing point. If it cannot be
        // proved exactly, the caller hides and runs the normal full UIA worker.
        let passive = visual_mouse_mode(badge, true)
            && native_visual_live(generation, frame, badge, fg)
            && crate::placement::explorer_backing(shell, frame.protected()) == Some(frame.backing)
            && same_native_layout(generation, frame, badge, fg);
        if !passive {
            hide_uncertain_visual(badge);
            return false;
        }
        if !visual_mouse_mode(badge, false)
            || !native_visual_live(generation, frame, badge, fg)
            || !native_layout::badge_hits(badge, frame.slot)
            || !same_native_layout(generation, frame, badge, fg)
            || !frame.matches(PanelGeometry::current())
            || GetForegroundWindow() != fg
            || EPOCH.load(Ordering::Acquire) != generation
            || DIRTY_GEOMETRY.load(Ordering::Acquire)
        {
            hide_uncertain_visual(badge);
            return false;
        }
        true
    })();
    NATIVE_VISUAL_CHECK.set(false);
    unchanged
}

unsafe extern "system" fn remember_taskbar_child(hwnd: HWND, _: LPARAM) -> windows_sys::core::BOOL {
    let shell = SHELL_HWND.load(Ordering::Acquire) as HWND;
    if !crate::placement::foreign_taskbar_child(hwnd, shell) {
        TASKBAR_CHILDREN.with(|children| {
            children
                .borrow_mut()
                .insert(hwnd as isize, crate::placement::window_bounds(hwnd));
        });
    }
    1
}
unsafe extern "system" fn win_event(
    _: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    obj: i32,
    child: i32,
    source_thread: u32,
    _: u32,
) {
    let shell = SHELL_HWND.load(Ordering::Acquire) as HWND;
    if event == EVENT_SYSTEM_FOREGROUND {
        let live = FindWindowW(w("Shell_TrayWnd").as_ptr(), null());
        if live != shell || crate::placement::pid(live) != SHELL_PID.get() {
            // A missed or delayed TaskbarCreated is recoverable on a real
            // foreground transition, even after we exhausted startup retries.
            if !DIRTY_GEOMETRY.load(Ordering::Acquire) {
                request_recheck();
            }
            return;
        }
    }
    if shell.is_null() || IsWindow(shell) == 0 {
        if LAST_FRAME.get().is_some() || (!shell.is_null() && hwnd == shell) {
            // The old shell was destroyed. Never retain its image and start
            // the same bounded reconnect used for TaskbarCreated.
            request_recheck();
        }
        return;
    }
    let external_hint = event == EVENT_OBJECT_REORDER
        && hwnd == shell
        && obj == OBJID_CLIENT
        && child == CHILDID_SELF as i32;
    if external_reorder::settling() && !external_hint {
        // A settle is not a general debounce. Other real taskbar mutations or
        // a different foreground invalidate immediately; only exact matching
        // external CLIENT hints may coalesce through the narrow gate below.
        let taskbar_event = matches!(
            event,
            EVENT_OBJECT_FOCUS
                | EVENT_OBJECT_CREATE
                | EVENT_OBJECT_DESTROY
                | EVENT_OBJECT_SHOW
                | EVENT_OBJECT_HIDE
                | EVENT_OBJECT_REORDER
                | EVENT_OBJECT_LOCATIONCHANGE
        ) && (hwnd == shell
            || hwnd == TRAY_HWND.load(Ordering::Acquire) as HWND
            || (!hwnd.is_null() && GetAncestor(hwnd, GA_ROOT) == shell));
        if taskbar_event
            || (event == EVENT_SYSTEM_FOREGROUND && external_reorder::foreground_changed())
        {
            request_recheck();
            return;
        }
    }
    if event == EVENT_SYSTEM_FOREGROUND {
        // Out-of-context WinEvents can describe a window that already lost focus.
        let foreground = GetForegroundWindow();
        let changed = LAST_FOREGROUND.replace(foreground as isize) != foreground as isize;
        if changed {
            LAST_SHELL_FOCUS.set(None);
        }
        let covering = crate::placement::foreground_blocks_taskbar(foreground, shell);
        let previous_covering = FOREGROUND_COVERS_PANEL.load(Ordering::Acquire);
        // A genuine focus change requires either current visual-native
        // evidence or the ordinary invalidation. Do not retain a stale
        // foreground receipt (the next external CLIENT would hide it).
        if (changed || foreground_visual::active())
            && !previous_covering
            && LAST_FRAME.get().is_some()
        {
            if foreground_visual::handle(shell, foreground, hwnd) {
                FOREGROUND_COVERS_PANEL.store(false, Ordering::Release);
            } else {
                FOREGROUND_COVERS_PANEL.store(covering, Ordering::Release);
                request_recheck();
            }
            return;
        }
        let previous = FOREGROUND_COVERS_PANEL.swap(covering, Ordering::AcqRel);
        if !taskbar_frame::foreground_requires_proof(
            covering,
            previous,
            changed,
            LAST_FRAME.get().is_some(),
        ) {
            // Focus can restack Explorer without changing layout. For a valid
            // picture only, try the guarded visual repair instead of UIA.
            if !covering {
                post_restore_badge_order();
            }
            return;
        }
    } else {
        if event == EVENT_OBJECT_FOCUS && GetAncestor(hwnd, GA_ROOT) == shell {
            if obj == OBJID_CLIENT || child != 0 {
                if foreground_visual::active() {
                    request_recheck();
                    return;
                }
                if !foreground_visual::retain_context_focus(shell, hwnd, obj, child, source_thread)
                {
                    clear_native_layout();
                }
            } else {
                foreground_visual::clear_context_focus();
            }
            let focus = (hwnd as isize, obj, child);
            if LAST_SHELL_FOCUS.replace(Some(focus)) != Some(focus)
                && LAST_FRAME.get().is_none()
                && !crate::placement::foreground_blocks_taskbar(GetForegroundWindow(), shell)
            {
                // RESTORE cannot recover an absent frame. A real new shell
                // focus can recover a failed proof even when geometry is unchanged.
                request_recheck();
            } else {
                post_restore_badge_order();
            }
            return;
        }
        if hwnd.is_null()
            || !matches!(obj, OBJID_WINDOW | OBJID_CLIENT)
            || !matches!(
                event,
                EVENT_OBJECT_CREATE
                    | EVENT_OBJECT_DESTROY
                    | EVENT_OBJECT_SHOW
                    | EVENT_OBJECT_HIDE
                    | EVENT_OBJECT_REORDER
                    | EVENT_OBJECT_LOCATIONCHANGE
            )
        {
            return;
        }
        if event == EVENT_OBJECT_REORDER && obj == OBJID_WINDOW && hwnd == GetDesktopWindow() {
            post_restore_badge_order();
            return;
        }
        // The approved visual-only compatibility exception is scoped to an
        // independently identified external GUI thread and the exact native
        // Shell parent-client reorder. All other semantic events fail closed.
        if external_hint {
            let retained = if foreground_visual::active() {
                foreground_visual::coalesce_source(shell, source_thread)
            } else {
                external_reorder::unchanged_external_client(shell, source_thread)
            };
            if !retained {
                request_recheck();
            }
            return;
        }
        let tray = TRAY_HWND.load(Ordering::Acquire) as HWND;
        // The ordinary native parent duplicate proof applies only to WINDOW/SELF.
        if native_layout::parent_reorder(event, obj, child, hwnd, shell) {
            if foreground_visual::active() {
                if !foreground_visual::coalesce_parent_order(shell) {
                    request_recheck();
                }
                return;
            }
            if unchanged_parent_order(shell) {
                return;
            }
        }
        if (obj == OBJID_CLIENT || child != 0)
            && (hwnd == shell || hwnd == tray || GetAncestor(hwnd, GA_ROOT) == shell)
        {
            if foreground_visual::active() {
                request_recheck();
                return;
            }
            clear_native_layout();
        }
        // An identical native window-location notification does not change the
        // verified candidate. Client/child events can describe different UIA content.
        if event == EVENT_OBJECT_LOCATIONCHANGE
            && obj == OBJID_WINDOW
            && child == 0
            && (hwnd == shell || hwnd == tray)
        {
            if let Some(frame) = LAST_FRAME
                .get()
                .filter(|f| f.matches(PanelGeometry::current()))
            {
                let button = BUTTON_HANDLE.load(Ordering::Acquire) as HWND;
                let (x, y, w, h) = frame.slot;
                let missing = IsWindowVisible(button) == 0
                    || !badge_child::matches(button, shell, frame.slot, frame.geometry.dpi)
                    || WindowFromPoint(POINT {
                        x: x + w / 2,
                        y: y + h / 2,
                    }) != button;
                if missing {
                    request_recheck();
                }
                return;
            }
        }
        // GA_ROOT (not GA_ROOTOWNER) deliberately excludes Explorer tooltips
        // and unrelated Explorer windows. Foreign children remain obstructions.
        let root = GetAncestor(hwnd, GA_ROOT);
        if foreground_visual::active() && (hwnd == shell || hwnd == tray || root == shell) {
            request_recheck();
            return;
        }
        let taskbar_change = TASKBAR_CHILDREN.with(|children| {
            let mut children = children.borrow_mut();
            if root == shell
                && hwnd != shell
                && !crate::placement::foreign_taskbar_child(hwnd, shell)
            {
                if event == EVENT_OBJECT_DESTROY {
                    return Some(child_bounds_affect_badge(
                        children.remove(&(hwnd as isize)).flatten(),
                        None,
                    ));
                }
                let current = crate::placement::window_bounds(hwnd);
                let previous = children.insert(hwnd as isize, current).flatten();
                // A native child clips its content. Changes wholly outside the
                // badge cannot invalidate the proven hit area.
                let unchanged = event == EVENT_OBJECT_LOCATIONCHANGE
                    && obj == OBJID_WINDOW
                    && child == 0
                    && current.is_some()
                    && current == previous;
                Some(
                    !unchanged
                        && (current.is_none() || child_bounds_affect_badge(previous, current)),
                )
            } else if event == EVENT_OBJECT_DESTROY && root.is_null() {
                // Out-of-context delivery can happen after the HWND is gone. Still
                // invalidate if it was a known taskbar child, not for foreign tooltips.
                children
                    .remove(&(hwnd as isize))
                    .map(|previous| child_bounds_affect_badge(previous, None))
            } else {
                None
            }
        });
        let changed = taskbar_change.unwrap_or_else(|| {
            hwnd == shell
                || hwnd == tray
                || (obj == OBJID_WINDOW && overlay_changed(event, hwnd, shell))
        });
        if !changed {
            if matches!(event, EVENT_OBJECT_SHOW | EVENT_OBJECT_HIDE)
                && (root == shell || GetWindow(root, GW_OWNER) == shell)
            {
                post_restore_badge_order();
            }
            return;
        }
    }
    request_recheck();
}

unsafe fn child_bounds_affect_badge(before: Option<Rect>, after: Option<Rect>) -> bool {
    (before.is_none() && after.is_none())
        || [before, after]
            .into_iter()
            .flatten()
            .any(|b| overlay_touches_badge(b))
}

unsafe fn post_restore_badge_order() {
    let host = MAIN.load(Ordering::Acquire) as HWND;
    if !host.is_null() {
        PostMessageW(host, RESTORE_BADGE_ORDER, 0, 0);
    }
}

unsafe fn overlay_changed(event: u32, hwnd: HWND, shell: HWND) -> bool {
    PANEL_OVERLAYS.with(|overlays| {
        let mut overlays = overlays.borrow_mut();
        let key = hwnd as isize;
        let old = overlays.remove(&key);
        let blocked = old.is_some_and(|entry| entry.blocks_placement);
        let current = if matches!(event, EVENT_OBJECT_HIDE | EVENT_OBJECT_DESTROY) {
            None
        } else {
            crate::placement::window_bounds(shell)
                .and_then(|panel| crate::placement::overlay_bounds(hwnd, shell, panel))
        };
        // A disappearing window needs a recheck only when it may have changed
        // the chosen slot. Unrelated tooltips can appear and disappear freely.
        let Some(bounds) = current else {
            return blocked;
        };
        if let Some(entry) = old.filter(|entry| entry.bounds == bounds) {
            overlays.insert(key, entry);
            return false;
        }
        let touches_slot = overlay_touches_badge(bounds);
        overlays.insert(
            key,
            PanelOverlay {
                bounds,
                blocks_placement: blocked || touches_slot,
            },
        );
        touches_slot
    })
}

unsafe fn overlay_touches_badge(bounds: Rect) -> bool {
    if let Some(frame) = LAST_FRAME.get() {
        return frame.protected().intersects(bounds);
    }
    let button = BUTTON_HANDLE.load(Ordering::Acquire) as HWND;
    let mut r = RECT::default();
    if IsWindowVisible(button) == 0 || GetWindowRect(button, &mut r) == 0 {
        return true;
    }
    let padding = crate::placement::slot_padding(GetDpiForWindow(button).max(72) as i32);
    bounds.intersects(Rect {
        left: r.left - padding,
        top: r.top,
        right: r.right + padding,
        bottom: r.bottom,
    })
}

unsafe fn request_recheck() {
    foreground_visual::cancel();
    external_reorder::cancel();
    EPOCH.fetch_add(1, Ordering::AcqRel);
    let posted = DIRTY_GEOMETRY.swap(true, Ordering::AcqRel);
    LAST_FRAME.set(None);
    clear_native_layout();
    let button = BUTTON_HANDLE.load(Ordering::Acquire) as HWND;
    if badge_child::local(button) && IsWindowVisible(button) != 0 {
        ShowWindow(button, SW_HIDE);
    }
    let h = MAIN.load(Ordering::Acquire) as HWND;
    if !h.is_null() && !posted && PostMessageW(h, RECHECK, 0, 0) == 0 {
        DEFER.set(DEFER.get() | (1 << 2));
        SetTimer(h, RETRY_MESSAGES_TIMER, 50, None);
    }
}
impl State {
    unsafe fn connect_shell(&mut self) {
        foreground_visual::cancel();
        external_reorder::cancel();
        // A late TaskbarCreated can be preceded by a rebind from place().
        // An old menu or queued command is not transferable to a new Explorer.
        EPOCH.fetch_add(1, Ordering::AcqRel);
        surface::close();
        self.authorized = None;
        self.pending = None;
        LAST_FRAME.set(None);
        clear_native_layout();
        if !self.shell_hook.is_null() {
            UnhookWinEvent(self.shell_hook);
            self.shell_hook = null_mut()
        }
        let h = FindWindowW(w("Shell_TrayWnd").as_ptr(), null());
        // Never reparent the old HWND. A new taskbar needs a fresh proof and
        // a new child window. Destroy only this process's own badge.
        self.retire_badge();
        SHELL_HWND.store(h as isize, Ordering::Release);
        SHELL_PID.set(crate::placement::pid(h));
        TASKBAR_CHILDREN.with(|children| children.borrow_mut().clear());
        PANEL_OVERLAYS.with(|overlays| {
            let windows = crate::placement::window_bounds(h)
                .and_then(|panel| crate::placement::panel_overlays(h, panel))
                .unwrap_or_default();
            *overlays.borrow_mut() = windows
                .into_iter()
                .map(|(hwnd, bounds)| {
                    (
                        hwnd,
                        PanelOverlay {
                            bounds,
                            blocks_placement: true,
                        },
                    )
                })
                .collect();
        });
        let tray = if h.is_null() {
            null_mut()
        } else {
            FindWindowExW(h, null_mut(), w("TrayNotifyWnd").as_ptr(), null())
        };
        TRAY_HWND.store(tray as isize, Ordering::Release);
        if h.is_null() {
            return;
        }
        EnumChildWindows(h, Some(remember_taskbar_child), 0);
        let foreground = GetForegroundWindow();
        LAST_FOREGROUND.set(foreground as isize);
        LAST_SHELL_FOCUS.set(None);
        FOREGROUND_COVERS_PANEL.store(
            crate::placement::foreground_blocks_taskbar(foreground, h),
            Ordering::Release,
        );
        self.shell_hook = SetWinEventHook(
            EVENT_OBJECT_CREATE,
            EVENT_OBJECT_LOCATIONCHANGE,
            null_mut(),
            Some(win_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        if self.shell_hook.is_null() || self.fg_hook.is_null() || SHELL_MSG.get() == 0 {
            self.set_placement_status(PlacementStatus::Notifications);
        }
    }
    unsafe fn open(&mut self) {
        if ui::add_app::is_open() {
            ui::add_app::focus();
            return;
        }
        if !self.ready {
            self.ready = true;
            self.init_ui();
            self.refresh();
            self.layout();
        }
        if IsWindowVisible(self.host) == 0 {
            ShowWindow(
                self.host,
                if self.editor_maximized {
                    SW_SHOWMAXIMIZED
                } else {
                    SW_SHOWNORMAL
                },
            );
        } else if IsIconic(self.host) != 0 {
            ShowWindow(self.host, SW_RESTORE);
        }
        let dpi = GetDpiForWindow(self.host).max(96);
        if dpi != self.dpi {
            self.dpi = dpi;
            self.set_font();
        }
        self.refresh_startup_status();
        self.layout();
        SetForegroundWindow(self.host);
    }
    unsafe fn remember_editor(&mut self) {
        if let Some(maximized) = editor_placement::remember(self.host, &self.path) {
            self.editor_maximized = maximized;
        }
    }
    unsafe fn retry_transient(&mut self, reason: &str) {
        if !self.needs_probe {
            if let Some(ms) = taskbar_frame::retry_delay(reason, self.retry_attempt) {
                self.retry_attempt += 1;
                if SetTimer(self.host, PLACEMENT_TIMER, ms, None) == 0 {
                    self.set_placement_status(PlacementStatus::Failed);
                }
            }
        }
    }
    unsafe fn place(&mut self) {
        if external_reorder::settling() || foreground_visual::active() {
            request_recheck();
            return;
        }
        if self.exiting || self.fg_hook.is_null() || SHELL_MSG.get() == 0 {
            self.pending = None;
            return;
        }
        if self.probing {
            self.needs_probe = true;
            return;
        }
        self.needs_probe = false;
        if self.authorized.take().is_some() {
            EPOCH.fetch_add(1, Ordering::AcqRel);
            self.pending = None;
            surface::begin_recheck();
        }
        // Explorer can broadcast TaskbarCreated before its HWND/tray/provider is usable.
        let live = FindWindowW(w("Shell_TrayWnd").as_ptr(), null());
        if live as isize != SHELL_HWND.load(Ordering::Acquire)
            || crate::placement::pid(live) != SHELL_PID.get()
            || self.shell_hook.is_null()
        {
            self.connect_shell();
        }
        // Even a transparent layered window can be reported by UI Automation.
        // Never ask a worker to prove a slot through our own visible pixels.
        if badge_child::local(self.button) {
            ShowWindow(self.button, SW_HIDE);
            if IsWindowVisible(self.button) != 0 {
                self.retire_badge();
            }
        }
        if live.is_null() || self.shell_hook.is_null() {
            self.pending = None;
            self.retry_transient("shell");
            return;
        }
        if SetTimer(self.host, PROOF_TIMER, 100, None) == 0 {
            self.pending = None;
            self.set_placement_status(PlacementStatus::Failed);
            return;
        }
        self.probing = true;
        self.probe_geometry = PanelGeometry::current();
        let host = self.host as isize;
        let generation = EPOCH.load(Ordering::Acquire);
        let placement = self.config.widget_placement;
        match std::thread::Builder::new()
            .name("taskbar-proof".into())
            .spawn(move || {
                let slot = probe_process::probe(placement);
                if let Ok(mut p) = PROOF.lock() {
                    *p = Some((generation, slot));
                }
                PostMessageW(host as HWND, GEOMETRY_READY, 0, 0);
            }) {
            Ok(worker) => self.proof_worker = Some(worker),
            Err(_) => {
                self.pending = None;
                self.set_placement_status(PlacementStatus::Failed);
                self.probing = false;
                KillTimer(self.host, PROOF_TIMER);
            }
        }
    }
    unsafe fn retire_badge(&mut self) {
        BUTTON_HANDLE.store(0, Ordering::Release);
        let old = std::mem::replace(&mut self.button, null_mut());
        if badge_child::local(old) {
            ShowWindow(old, SW_HIDE);
            DestroyWindow(old);
        }
    }

    unsafe fn prepare_child(&mut self, frame: Frame) -> bool {
        let shell = frame.geometry.shell as HWND;
        if !frame.matches(PanelGeometry::current()) {
            return false;
        }
        if !badge_child::attached(self.button, shell, frame.geometry.dpi) {
            self.retire_badge();
            // No queued command transfers to a different badge HWND.
            self.pending = None;
            surface::close();
            self.button = badge_child::create(shell);
            if !badge_child::attached(self.button, shell, frame.geometry.dpi) {
                self.retire_badge();
                return false;
            }
            BUTTON_HANDLE.store(self.button as isize, Ordering::Release);
        }
        badge_child::position(self.button, shell, frame.slot, frame.geometry.dpi)
            && frame.matches(PanelGeometry::current())
            && crate::placement::explorer_backing(shell, frame.protected()) == Some(frame.backing)
    }
    unsafe fn accept_proof(&mut self) {
        let value = PROOF.lock().ok().and_then(|mut p| p.take());
        let Some((generation, slot)) = value else {
            return;
        };
        KillTimer(self.host, PROOF_TIMER);
        self.probing = false;
        if !DIRTY_GEOMETRY.load(Ordering::Acquire) && EPOCH.load(Ordering::Acquire) == generation {
            let result = slot.and_then(|(slot, dpi)| {
                self.probe_geometry
                    .take()
                    .filter(|g| {
                        g.dpi == dpi
                            && g.shell == SHELL_HWND.load(Ordering::Acquire)
                            && Some(*g) == PanelGeometry::current()
                    })
                    .and_then(|geometry| {
                        let backing = crate::placement::explorer_backing(
                            geometry.shell as HWND,
                            Frame::footprint(slot, dpi),
                        )?;
                        Some(Frame {
                            geometry,
                            slot,
                            backing,
                        })
                    })
                    .ok_or_else(|| "changed".to_owned())
            });
            match result {
                Ok(frame) => {
                    let (x, y, w, h) = frame.slot;
                    let shell = frame.geometry.shell as HWND;
                    LAST_FRAME.set(None);
                    clear_native_layout();
                    if self.prepare_child(frame)
                        && EPOCH.load(Ordering::Acquire) == generation
                        && !DIRTY_GEOMETRY.load(Ordering::Acquire)
                        && taskbar_frame::pass_mouse(self.button, false)
                        && badge::pixels(self.button, frame.slot, frame.geometry.dpi, false)
                        && badge_child::matches(self.button, shell, frame.slot, frame.geometry.dpi)
                        && !crate::placement::foreground_blocks_taskbar(
                            GetForegroundWindow(),
                            shell,
                        )
                        && crate::placement::panel_overlays(shell, frame.geometry.panel)
                            .is_some_and(|windows| {
                                windows.iter().all(|(other, bounds)| {
                                    *other == self.button as isize
                                        || !bounds.intersects(frame.protected())
                                })
                            })
                        && SetWindowPos(
                            self.button,
                            HWND_TOP,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE
                                | SWP_NOSIZE
                                | SWP_NOACTIVATE
                                | SWP_SHOWWINDOW
                                | SWP_FRAMECHANGED,
                        ) != 0
                        && IsWindowVisible(self.button) != 0
                        && badge_child::matches(self.button, shell, frame.slot, frame.geometry.dpi)
                        && WindowFromPoint(POINT {
                            x: x + w / 2,
                            y: y + h / 2,
                        }) == self.button
                        && frame.matches(PanelGeometry::current())
                        && !crate::placement::foreground_blocks_taskbar(
                            GetForegroundWindow(),
                            shell,
                        )
                        && EPOCH.load(Ordering::Acquire) == generation
                        && !DIRTY_GEOMETRY.load(Ordering::Acquire)
                    {
                        let placement = (generation, (x, y, w, h));
                        LAST_FRAME.set(Some(frame));
                        FOREGROUND_COVERS_PANEL.store(false, Ordering::Release);
                        self.set_placement_status(PlacementStatus::Ready);
                        self.authorized = Some(placement);
                        self.retry_attempt = 0;
                        remember_native_layout(generation, frame, self.button);
                        surface::finish_recheck(self.authorized);
                        if let Some((profile, guard)) = self
                            .pending
                            .take()
                            .filter(|_| {
                                !crate::placement::foreground_blocks_taskbar(
                                    GetForegroundWindow(),
                                    shell,
                                ) && EPOCH.load(Ordering::Acquire) == generation
                                    && !DIRTY_GEOMETRY.load(Ordering::Acquire)
                            })
                            .and_then(|selection| selection.confirm(placement, frame))
                        {
                            self.dispatch_admitted(profile, guard);
                        } else if badge_under_cursor(self.button) {
                            // A recheck can restore the badge under a stationary
                            // pointer after Windows canceled the old mouse tracking.
                            PostMessageW(self.button, WM_MOUSEMOVE, 0, 0);
                        }
                    } else {
                        LAST_FRAME.set(None);
                        clear_native_layout();
                        if badge_child::local(self.button) {
                            ShowWindow(self.button, SW_HIDE);
                        }
                        self.set_placement_status(PlacementStatus::Failed);
                        self.pending = None;
                        surface::finish_recheck(None);
                        // A valid scan can be followed by failed HWND publication
                        // while Explorer changes focus/Z-order. Retry only within
                        // the same bounded recovery budget, never grant stale input.
                        if EPOCH.load(Ordering::Acquire) == generation
                            && !DIRTY_GEOMETRY.load(Ordering::Acquire)
                        {
                            self.retry_transient("changed");
                        }
                    }
                }
                Err(reason) => {
                    LAST_FRAME.set(None);
                    clear_native_layout();
                    self.set_placement_status(PlacementStatus::hidden(&reason));
                    self.pending = None;
                    surface::finish_recheck(None);
                    let live_nonblocking = reason == "foreground"
                        && PanelGeometry::current().is_some_and(|geometry| {
                            !crate::placement::foreground_blocks_taskbar(
                                GetForegroundWindow(),
                                geometry.shell as HWND,
                            )
                        });
                    let (retry_reason, proven_block) =
                        taskbar_frame::proof_rejection_recovery(&reason, live_nonblocking);
                    if proven_block {
                        FOREGROUND_COVERS_PANEL.store(true, Ordering::Release);
                    }
                    self.retry_transient(retry_reason);
                }
            }
        } else {
            self.pending = None;
        }
        if self.needs_probe {
            self.place()
        }
    }
    unsafe fn select_profile(&mut self, id: u64, guard: Option<RunGuard<'static>>) {
        let (Some(placement), Some(frame), Some(profile)) = (
            self.authorized,
            LAST_FRAME.get(),
            saved_profile(&self.config, id).cloned(),
        ) else {
            return;
        };
        if self.probing
            || self.pending.is_some()
            || placement != (EPOCH.load(Ordering::Acquire), frame.slot)
            || !badge_anchor_current(self.button)
        {
            return;
        }
        // The real row gesture already attempted the shared gate. Never turn
        // a rejected busy gesture into a later launch after posting/proof.
        let Some(guard) = self.admit_held(guard) else {
            return;
        };
        if EPOCH.load(Ordering::Acquire) != placement.0 || !badge_anchor_current(self.button) {
            return;
        }
        // The picker already consumed its verified gesture. Its row is not a
        // new source of input while the independently bounded proof runs.
        self.authorized = None;
        self.pending = Some(PendingSelection {
            placement,
            frame,
            profile,
            guard,
        });
        self.place();
    }
    unsafe fn restore_badge_order(&mut self) {
        if external_reorder::settling() || foreground_visual::active() {
            return;
        }
        if DIRTY_GEOMETRY.load(Ordering::Acquire) || self.probing {
            return;
        }
        let Some((generation, (x, y, width, height))) = self.authorized else {
            // A real shell notification can arrive once earlier attempts
            // have failed. Use the existing finite retry budget; never poll
            // a blocked slot or a placement already busy with a selection.
            if self.pending.is_none()
                && PanelGeometry::current().is_some_and(|geometry| {
                    !crate::placement::foreground_blocks_taskbar(
                        GetForegroundWindow(),
                        geometry.shell as HWND,
                    )
                })
            {
                self.retry_transient("changed");
            }
            return;
        };
        let Some(frame) = LAST_FRAME.get() else {
            request_recheck();
            return;
        };
        let shell = frame.geometry.shell as HWND;
        if generation != EPOCH.load(Ordering::Acquire)
            || IsWindowVisible(self.button) == 0
            || !frame.matches(PanelGeometry::current())
            || !badge_child::matches(self.button, shell, frame.slot, frame.geometry.dpi)
            || crate::placement::foreground_blocks_taskbar(GetForegroundWindow(), shell)
            || WindowFromPoint(POINT {
                x: x + width / 2,
                y: y + height / 2,
            }) != self.button
        {
            // No passive repositioning of a visible, stale child. Hide our
            // own window and let the existing fresh proof position it.
            request_recheck();
        }
    }
    unsafe fn dispatch(&mut self, p: Profile) {
        if self.exiting {
            return;
        }
        if p.apps.is_empty() {
            self.set_status(tr!(
                "Профиль пуст. Добавьте приложение.",
                "This profile is empty. Add an application."
            ));
            self.open();
            return;
        }
        if let Some(guard) = self.reserve_launch() {
            self.dispatch_admitted(p, guard);
        }
    }
    unsafe fn reserve_launch(&mut self) -> Option<RunGuard<'static>> {
        self.admit_held(GATE.try_enter())
    }
    unsafe fn admit_held(&mut self, guard: Option<RunGuard<'static>>) -> Option<RunGuard<'static>> {
        let Some(guard) = guard else {
            self.set_status(tr!(
                "Профиль уже запускается.",
                "A profile is already launching."
            ));
            return None;
        };
        let Some(guard) = admit_report(&REPORT, guard) else {
            // The UI's deferred-message path retries a failed wake after this call.
            DEFER.set(DEFER.get() | (1 << 4));
            self.set_status(tr!(
                "Ожидается показ итогов. Повторите запуск.",
                "Waiting to show launch results. Try again."
            ));
            return None;
        };
        Some(guard)
    }
    unsafe fn dispatch_admitted(&mut self, p: Profile, guard: RunGuard<'static>) {
        if self.exiting {
            return;
        }
        if p.apps.is_empty() {
            self.set_status(tr!(
                "Профиль пуст. Добавьте приложение.",
                "This profile is empty. Add an application."
            ));
            self.open();
            return;
        }
        let h = self.host as isize;
        self.set_status(&trf!("Запуск: {}", "Launching: {}", p.name));
        let r = std::thread::Builder::new()
            .name("profile-launch".into())
            .spawn(move || {
                let result = run_profile_with(&p, launch::dispatch);
                publish_batch(
                    &REPORT,
                    guard,
                    (p.name, result),
                    || PostMessageW(h as HWND, DONE, 0, 0) != 0,
                    || {
                        // Cross-thread SendNotifyMessage is asynchronous and does not
                        // require a slot in the ordinary posted-message queue.
                        SendNotifyMessageW(h as HWND, DONE, 0, 0);
                    },
                );
            });
        match r {
            Ok(worker) => self.launch_worker = Some(worker),
            Err(e) => error(self.host, &e.to_string()),
        }
    }
    unsafe fn dispatch_saved(&mut self, id: u64) {
        if let Some(profile) = saved_profile(&self.config, id).cloned() {
            self.dispatch(profile);
        }
    }

    unsafe fn request_exit(&mut self) {
        if self.exiting {
            if launch_finished(self.launch_worker.as_ref())
                || confirm(self.host, tr!("Запуск профиля ещё не завершён. Выйти сейчас и пропустить оставшиеся приложения?", "The profile is still launching. Exit now and skip the remaining applications?"))
            {
                KillTimer(self.host, EXIT_TIMER);
                PostQuitMessage(0);
            }
            return;
        }
        if launch_finished(self.launch_worker.as_ref()) {
            PostQuitMessage(0);
            return;
        }
        if SetTimer(self.host, EXIT_TIMER, 50, None) == 0 {
            error(
                self.host,
                tr!(
                    "Не удалось дождаться завершения запуска. Повторите выход.",
                    "Could not wait for the launch to finish. Try exiting again."
                ),
            );
            return;
        }
        self.exiting = true;
        self.set_status(tr!(
            "Ожидание запуска. Для немедленного выхода выберите «Выход» ещё раз.",
            "Waiting for launch to finish. Choose Exit again to quit immediately."
        ));
    }
    unsafe fn show_surface(&mut self, menu: bool, keyboard: bool) {
        let Some((generation, (x, y, w, h))) = self.authorized else {
            return;
        };
        if generation != EPOCH.load(Ordering::Acquire)
            || DIRTY_GEOMETRY.load(Ordering::Acquire)
            || !badge_anchor_current(self.button)
        {
            return;
        }
        let hit = if keyboard {
            WindowFromPoint(POINT {
                x: x + w / 2,
                y: y + h / 2,
            }) == self.button
        } else {
            (!menu
                || (GetAsyncKeyState(VK_RBUTTON as i32) >= 0
                    && GetAsyncKeyState(VK_LBUTTON as i32) >= 0))
                && badge_under_cursor(self.button)
        };
        if !hit {
            return;
        }
        surface::open(
            self.button,
            &self.config,
            self.profile_layout,
            menu,
            keyboard,
        );
    }
    unsafe fn selected(&mut self, queued: surface::QueuedAction) {
        let action = queued.action;
        let keyboard = queued.keyboard;
        if self
            .authorized
            .is_none_or(|(g, _)| g != EPOCH.load(Ordering::Acquire))
            || DIRTY_GEOMETRY.load(Ordering::Acquire)
            || !badge_anchor_current(self.button)
        {
            return;
        }
        match action {
            surface::Action::Profiles => {
                self.open();
                self.show_profiles();
            }
            surface::Action::About => about::show(self.host, self.button, self.config.theme),
            surface::Action::ContextMenu
            | surface::Action::PlacementMenu
            | surface::Action::LayoutMenu
            | surface::Action::Picker => {
                if self.authorized.is_some() && IsWindowVisible(self.button) != 0 {
                    surface::open_menu_page(
                        self.button,
                        &self.config,
                        self.profile_layout,
                        action,
                        keyboard,
                    );
                }
            }
            surface::Action::Placement(placement) => self.set_widget_placement(placement),
            surface::Action::Layout(layout) => self.set_profile_layout(layout),
            surface::Action::Exit => {
                if self.exiting || self.may_close() {
                    self.request_exit();
                }
            }
            surface::Action::Profile(id) => {
                self.select_profile(id, queued.guard);
            }
        }
    }
}
unsafe extern "system" fn editor_proc(h: HWND, m: u32, wp: usize, lp: isize) -> isize {
    let shell_rebuilt = SHELL_MSG.get() != 0 && m == SHELL_MSG.get();
    let deferred = if shell_rebuilt {
        Some(0)
    } else {
        match m {
            WM_SETTINGCHANGE => Some(1),
            WM_DISPLAYCHANGE | RECHECK => Some(2),
            WM_TIMER if wp == PLACEMENT_TIMER => Some(2),
            ACT => Some(3),
            DONE => Some(4),
            GEOMETRY_READY => Some(5),
            _ => None,
        }
    };
    if let Some(i) = deferred {
        if STATE.with(|v| v.try_borrow().is_err()) {
            if i <= 2 {
                foreground_visual::cancel();
                external_reorder::cancel();
                EPOCH.fetch_add(1, Ordering::AcqRel);
                DIRTY_GEOMETRY.store(true, Ordering::Release);
                LAST_FRAME.set(None);
                clear_native_layout();
                let b = BUTTON_HANDLE.load(Ordering::Acquire) as HWND;
                if badge_child::local(b) {
                    ShowWindow(b, SW_HIDE);
                }
                if m == WM_TIMER {
                    KillTimer(h, PLACEMENT_TIMER);
                }
            }
            DEFER.set(DEFER.get() | (1 << i));
            return 0;
        }
    }
    match m {
        ADD_APPLICATION => {
            surface::close();
            ui::add_application(h);
            0
        }
        MENU | HOVER | SELECT if ui::add_app::is_open() => {
            surface::take_action();
            0
        }
        ACT => {
            surface::close();
            with(|s| s.open());
            0
        }
        MENU | HOVER => {
            if lp as u64 == EPOCH.load(Ordering::Acquire) {
                with(|s| s.show_surface(m == MENU, m == MENU && wp != 0));
            }
            0
        }
        SELECT => {
            if let Some(queued) = surface::take_action() {
                with(|s| s.selected(queued))
            }
            0
        }
        WM_DRAWITEM => ui::draw_item(lp),
        WM_MEASUREITEM => ui::menu::measure(lp),
        GEOMETRY_READY => {
            with(|s| s.accept_proof());
            0
        }
        RESTORE_BADGE_ORDER => {
            with(|s| s.restore_badge_order());
            // Explorer may finish restacking just after the focus notification.
            SetTimer(h, RESTORE_ORDER_TIMER, 60, None);
            0
        }
        WM_TIMER if wp == RETRY_MESSAGES_TIMER => {
            KillTimer(h, RETRY_MESSAGES_TIMER);
            with(|_| {});
            0
        }
        WM_TIMER if wp == EXTERNAL_SETTLE_TIMER => {
            external_reorder::settle_timer();
            0
        }
        WM_TIMER if wp == FOREGROUND_STAGE_TIMER => {
            foreground_visual::timer();
            0
        }
        WM_TIMER if wp == PROOF_TIMER => {
            with(|s| s.accept_proof());
            0
        }
        WM_TIMER if wp == EXIT_TIMER => {
            with(|s| {
                if s.exiting && launch_finished(s.launch_worker.as_ref()) {
                    KillTimer(h, EXIT_TIMER);
                    PostQuitMessage(0);
                }
            });
            0
        }
        WM_TIMER if wp == RESTORE_ORDER_TIMER => {
            KillTimer(h, RESTORE_ORDER_TIMER);
            with(|s| s.restore_badge_order());
            0
        }
        _ if shell_rebuilt || matches!(m, RECHECK | WM_DISPLAYCHANGE | WM_SETTINGCHANGE) => {
            foreground_visual::cancel();
            external_reorder::cancel();
            DIRTY_GEOMETRY.store(false, Ordering::Release);
            EPOCH.fetch_add(1, Ordering::AcqRel);
            if m == RECHECK {
                surface::begin_recheck();
            } else {
                surface::close();
            }
            with(|s| {
                s.authorized = None;
                s.pending = None;
                LAST_FRAME.set(None);
                clear_native_layout();
                s.retry_attempt = 0;
                if badge_child::local(s.button) {
                    ShowWindow(s.button, SW_HIDE);
                }
                if shell_rebuilt {
                    s.connect_shell();
                }
                KillTimer(h, PLACEMENT_TIMER);
                if SetTimer(h, PLACEMENT_TIMER, 125, None) == 0 {
                    surface::close();
                    s.set_placement_status(PlacementStatus::Failed);
                }
                if m == WM_SETTINGCHANGE && s.ready {
                    s.apply_theme()
                }
            });
            0
        }
        WM_TIMER if wp == PLACEMENT_TIMER => {
            KillTimer(h, PLACEMENT_TIMER);
            with(|s| s.place());
            0
        }
        WM_MOVE => {
            ui::add_app::place(h);
            DefWindowProcW(h, m, wp, lp)
        }
        WM_SIZE => {
            if wp == SIZE_MINIMIZED as usize {
                ui::clear_sidebar();
            }
            with(|s| {
                if s.ready {
                    s.layout()
                }
            });
            ui::add_app::place(h);
            0
        }
        // Initial placement already uses the destination monitor's DPI.
        WM_DPICHANGED if MAIN.load(Ordering::Acquire) as HWND != h => 0,
        WM_DPICHANGED => {
            surface::close();
            if lp != 0 {
                let r = *(lp as *const RECT);
                SetWindowPos(
                    h,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
            with(|s| {
                s.dpi = GetDpiForWindow(h).max(96);
                if s.ready {
                    s.set_font();
                    s.layout()
                }
            });
            PostMessageW(h, RECHECK, 0, 0);
            0
        }
        WM_GETMINMAXINFO => {
            let mm = &mut *(lp as *mut MINMAXINFO);
            let dpi = GetDpiForWindow(h).max(96) as i32;
            mm.ptMinTrackSize = POINT {
                x: editor_placement::MIN_WIDTH * dpi / 96,
                y: editor_placement::MIN_HEIGHT * dpi / 96,
            };
            0
        }
        WM_COMMAND => {
            if !ui::add_app::is_open() {
                with(|s| s.command(wp & 0xffff, (wp >> 16) & 0xffff));
            }
            0
        }
        WM_CLOSE => {
            if ui::add_app::is_open() {
                ui::add_app::focus();
                return 0;
            }
            with(|s| {
                if s.may_close() {
                    s.remember_editor();
                    ui::clear_sidebar();
                    s.reset_draft();
                    ShowWindow(h, SW_HIDE);
                }
            });
            0
        }
        WM_ENDSESSION if wp != 0 => {
            PostQuitMessage(0);
            0
        }
        DONE => {
            // Drain the snapshot: deferred DONE messages may coalesce. Never hold
            // the lock while showing a modal dialog or reentering the window proc.
            let batches = std::mem::take(&mut *report_queue(&REPORT));
            with(|s| {
                for (name, steps) in batches {
                    let accepted = steps.iter().filter(|step| step.error.is_none()).count();
                    let status = trf!(
                        "{name}: Windows приняла {accepted} из {} команд запуска.",
                        "{name}: Windows accepted {accepted} of {} launch requests.",
                        steps.len()
                    );
                    s.set_status(&status);
                    if accepted < steps.len() {
                        let mut details = status;
                        for (index, step) in steps.iter().enumerate() {
                            if let Some(reason) = &step.error {
                                details.push_str(&format!(
                                    "\n\n{}. {}\n{}",
                                    index + 1,
                                    step.name,
                                    reason
                                ));
                            }
                        }
                        details.push_str(tr!(
                            "\n\nПроверьте путь или ярлык в редакторе профилей.",
                            "\n\nCheck the path or shortcut in the profile editor."
                        ));
                        MessageBoxW(
                            s.host,
                            w(&details).as_ptr(),
                            w(tr!("Результат запуска", "Launch result")).as_ptr(),
                            MB_OK | MB_ICONWARNING,
                        );
                    }
                }
            });
            0
        }
        WM_ERASEBKGND | WM_CTLCOLORSTATIC | WM_CTLCOLORLISTBOX | WM_CTLCOLOREDIT => {
            ui::colors(h, m, wp, lp)
        }
        _ => DefWindowProcW(h, m, wp, lp),
    }
}
thread_local! {
    static ARM: Cell<bool> = const { Cell::new(false) };
}

unsafe fn badge_is_current(hwnd: HWND) -> bool {
    BUTTON_HANDLE.load(Ordering::Acquire) == hwnd as isize
        && IsWindowVisible(hwnd) != 0
        && LAST_FRAME.get().is_some_and(|frame| {
            frame.matches(PanelGeometry::current())
                && badge_child::matches(
                    hwnd,
                    frame.geometry.shell as HWND,
                    frame.slot,
                    frame.geometry.dpi,
                )
        })
}
unsafe fn badge_under_cursor(hwnd: HWND) -> bool {
    let mut pt = POINT::default();
    badge_is_current(hwnd) && GetCursorPos(&mut pt) != 0 && WindowFromPoint(pt) == hwnd
}

// A visible icon is a hover anchor, not launch authorization. Check its
// protected slot again before opening or accepting an action from a flyout.
unsafe fn badge_anchor_current(hwnd: HWND) -> bool {
    if NATIVE_VISUAL_CHECK.get()
        || foreground_visual::active()
        || external_reorder::settling()
        || DIRTY_GEOMETRY.load(Ordering::Acquire)
        || !badge_is_current(hwnd)
        || GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT != 0
    {
        return false;
    }
    let Some(frame) = LAST_FRAME.get() else {
        return false;
    };
    let shell = frame.geometry.shell as HWND;
    let (x, y, width, height) = frame.slot;
    let foreground = GetForegroundWindow();
    !crate::placement::foreground_blocks_taskbar(foreground, shell)
        && !foreground_visual::switcher(shell, foreground)
        && WindowFromPoint(POINT {
            x: x + width / 2,
            y: y + height / 2,
        }) == hwnd
        && crate::placement::panel_overlays(shell, frame.geometry.panel).is_some_and(|windows| {
            windows.iter().all(|(other, bounds)| {
                *other == hwnd as isize || !bounds.intersects(frame.protected())
            })
        })
        && foreground == GetForegroundWindow()
}

unsafe extern "system" fn button_proc(h: HWND, m: u32, wp: usize, lp: isize) -> isize {
    let host = MAIN.load(Ordering::Acquire) as HWND;
    match m {
        WM_MOUSEMOVE => {
            if !ARM.get() && badge_anchor_current(h) && badge_under_cursor(h) {
                ARM.with(|a| {
                    if !a.get() {
                        a.set(true);
                        let mut track = TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_HOVER | TME_LEAVE,
                            hwndTrack: h,
                            dwHoverTime: 170,
                        };
                        if TrackMouseEvent(&mut track) == 0 {
                            a.set(false);
                        } else {
                            badge::hover(h, true);
                        }
                    }
                });
            }
            0
        }
        WM_MOUSEHOVER => {
            if ARM.get()
                && GetAsyncKeyState(VK_LBUTTON as i32) >= 0
                && GetAsyncKeyState(VK_RBUTTON as i32) >= 0
                && badge_anchor_current(h)
                && badge_under_cursor(h)
            {
                PostMessageW(host, HOVER, 0, EPOCH.load(Ordering::Acquire) as isize);
            }
            0
        }
        WM_MOUSELEAVE => {
            foreground_visual::clear_context_press();
            if ARM.replace(false) {
                badge::hover(h, false);
            }
            0
        }
        WM_SHOWWINDOW if wp == 0 => {
            foreground_visual::clear_context_press();
            ARM.set(false);
            DefWindowProcW(h, m, wp, lp)
        }
        // Left-click, including double-click, is deliberately a no-op.
        // Never translate it into a profile or editor command.
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_CANCELMODE => {
            foreground_visual::clear_context_press();
            0
        }
        WM_RBUTTONDOWN => {
            foreground_visual::context_down(h, lp);
            0
        }
        WM_RBUTTONUP => {
            if foreground_visual::context_up(h, lp) {
                PostMessageW(host, MENU, 0, EPOCH.load(Ordering::Acquire) as isize);
            }
            0
        }
        WM_RBUTTONDBLCLK | WM_CAPTURECHANGED => {
            foreground_visual::clear_context_press();
            DefWindowProcW(h, m, wp, lp)
        }
        WM_NCDESTROY => {
            foreground_visual::clear_context_press();
            ARM.set(false);
            if BUTTON_HANDLE
                .compare_exchange(h as isize, 0, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
                && !host.is_null()
            {
                request_recheck();
            }
            DefWindowProcW(h, m, wp, lp)
        }
        WM_CONTEXTMENU => {
            // The mouse route is the real logical-secondary UP above. Never
            // duplicate it with a synthesized pointer context notification.
            if lp == -1 && badge_anchor_current(h) {
                foreground_visual::clear_context_press();
                PostMessageW(host, MENU, 1, EPOCH.load(Ordering::Acquire) as isize);
            }
            0
        }
        WM_MOUSEACTIVATE => {
            // LMB never activates or dispatches anything. A genuine RMB on
            // the verified child may use normal Windows activation to open
            // its context menu. This permits delivery, not a launch or menu
            // while foreground is NULL.
            let shell = SHELL_HWND.load(Ordering::Acquire) as HWND;
            let hit = lp as u32 & 0xffff;
            let message = (lp as u32 >> 16) & 0xffff;
            let foreground = GetForegroundWindow();
            if message != WM_RBUTTONDOWN
                || shell.is_null()
                || wp != shell as usize
                || hit != HTCLIENT
                || NATIVE_VISUAL_CHECK.get()
                || DIRTY_GEOMETRY.load(Ordering::Acquire)
                || GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT != 0
                || !badge_under_cursor(h)
                || (!foreground.is_null()
                    && crate::placement::foreground_blocks_taskbar(foreground, shell))
            {
                foreground_visual::clear_context_press();
                MA_NOACTIVATEANDEAT as isize
            } else if foreground.is_null() {
                MA_ACTIVATE as isize
            } else {
                DefWindowProcW(h, m, wp, lp)
            }
        }
        WM_PAINT => {
            ValidateRect(h, null());
            0
        }
        _ => DefWindowProcW(h, m, wp, lp),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn config_cleanup_recognizes_only_launcher_temp_names() {
        assert!(super::is_config_temp_name(".applauncher-42-0.tmp"));
        for name in [
            ".applauncher-backup.tmp",
            ".applauncher--0.tmp",
            ".applauncher-42-.tmp",
            ".applauncher-42-0-1.tmp",
            ".applauncher-42-0.json",
        ] {
            assert!(!super::is_config_temp_name(name));
        }
    }

    #[test]
    fn truncated_ico_returns_an_owned_fallback_icon() {
        let image = super::icon_from_ico(&[], 32);
        assert!(!image.is_null());
        assert_ne!(unsafe { super::DestroyIcon(image) }, 0);
    }

    use super::*;

    #[test]
    fn coalesced_reports_preserve_errors_fifo_and_release_the_gate_before_fallback() {
        let gate = RunGate::new();
        let reports = Reports::default();
        for n in 0..REPORT_CAPACITY {
            let guard = admit_report(&reports, gate.try_enter().unwrap()).unwrap();
            let batch = (
                n.to_string(),
                vec![StepReport {
                    name: "fixture".into(),
                    error: Some(n.to_string()),
                }],
            );
            let mut retried = false;
            publish_batch(
                &reports,
                guard,
                batch,
                || n != 0,
                || {
                    assert!(
                        gate.try_enter().is_some(),
                        "UI wake must not hold launch gate"
                    );
                    retried = true;
                },
            );
            assert_eq!(retried, n == 0);
        }
        assert!(admit_report(&reports, gate.try_enter().unwrap()).is_none());
        assert!(gate.try_enter().is_some());
        let batches = std::mem::take(&mut *report_queue(&reports));
        for (n, (name, steps)) in batches.into_iter().enumerate() {
            assert_eq!(name, n.to_string());
            assert_eq!(steps[0].error.as_ref().unwrap(), &name);
        }
        assert!(admit_report(&reports, gate.try_enter().unwrap()).is_some());
    }

    #[test]
    fn shutdown_waits_for_the_active_launch_worker() {
        let (finish, pending) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            pending.recv().unwrap();
        });
        assert!(!launch_finished(Some(&worker)));
        finish.send(()).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while !launch_finished(Some(&worker)) && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(launch_finished(Some(&worker)));
        worker.join().unwrap();
    }

    #[test]
    fn dispatch_lookup_prefers_the_saved_order_and_ignores_new_drafts() {
        let profile = Profile {
            id: 1,
            name: "Saved".into(),
            icon: ProfileIcon::Default,
            apps: ["A", "B"]
                .map(|name| AppEntry {
                    name: name.into(),
                    path: PathBuf::from(format!(r"C:\{name}.exe")),
                })
                .to_vec(),
        };
        let config = Config {
            primary: Some(1),
            profiles: vec![profile.clone()],
            ..Config::default()
        };
        let mut draft = profile;
        draft.apps.reverse();
        assert_eq!(saved_profile(&config, draft.id).unwrap().apps[0].name, "A");
        assert_eq!(draft.apps[0].name, "B");
        assert!(saved_profile(&config, 2).is_none());
        assert_eq!(next_profile_id(&config, &Config::default()), 2);
        assert_eq!(next_profile_id(&Config::default(), &config), 2);
        assert_eq!(next_profile_id(&config, &config), 2);
    }

    #[test]
    fn pending_selection_confirms_only_the_original_frame_and_generation() {
        let profile = Profile {
            id: 2,
            name: "Second".into(),
            icon: ProfileIcon::Default,
            apps: Vec::new(),
        };
        let frame = taskbar_frame::test_frame();
        let placement = (7, frame.slot);
        let gate = RunGate::new();
        let selection = || PendingSelection {
            placement,
            frame,
            profile: profile.clone(),
            guard: gate.try_enter().unwrap(),
        };
        let selected = selection();
        assert!(gate.try_enter().is_none());
        let (profile, guard) = selected.confirm(placement, frame).unwrap();
        assert_eq!(profile.id, 2);
        assert!(gate.try_enter().is_none());
        drop(guard);
        assert!(selection().confirm((8, frame.slot), frame).is_none());
        let mut changed = frame;
        changed.backing[0] += 1;
        assert!(selection().confirm(placement, changed).is_none());
        assert!(gate.try_enter().is_some());
    }
}
