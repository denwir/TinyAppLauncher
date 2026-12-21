mod about;
mod badge;
mod corners;
mod editor_placement;
mod launch;
mod layered;
mod profile_icons;
mod surface;
mod typography;
mod ui;
use crate::placement::{Proof, Slot};
use applauncher::*;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::PathBuf,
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
const CLICK: u32 = WM_APP + 4;
const MENU: u32 = WM_APP + 5;
const HOVER: u32 = WM_APP + 7;
const SELECT: u32 = WM_APP + 8;
const ADD_APPLICATION: u32 = WM_APP + 9;
const RESTORE_BADGE_ORDER: u32 = WM_APP + 10;
const RESTORE_ORDER_TIMER: usize = 74;
const PLACEMENT_TIMER: usize = 73;
const FOREGROUND_RETRIES: u8 = 3;
const SURFACE: &str = "Denwir.AppLauncher.Flyout.v1";
type Batch = (String, Vec<StepReport>);
static REPORT: std::sync::Mutex<Option<(RunGuard<'static>, Batch)>> = std::sync::Mutex::new(None);
static PROOF: std::sync::Mutex<Option<(u64, Proof)>> = std::sync::Mutex::new(None);
static EPOCH: AtomicU64 = AtomicU64::new(1);
const GEOMETRY_READY: u32 = WM_APP + 6;
static BUTTON_HANDLE: AtomicIsize = AtomicIsize::new(0);
static MAIN: AtomicIsize = AtomicIsize::new(0);
static SHELL_HWND: AtomicIsize = AtomicIsize::new(0);
static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
static FOREGROUND_COVERS_PANEL: AtomicBool = AtomicBool::new(false);
static DIRTY_GEOMETRY: AtomicBool = AtomicBool::new(false);
static GATE: RunGate = RunGate::new();
thread_local! {static DEFER:Cell<u32>=const{Cell::new(0)};static STATE:RefCell<Option<State>>=const{RefCell::new(None)};static SHELL_MSG:Cell<u32>=const{Cell::new(0)};}
struct State {
    ready: bool,
    probing: bool,
    needs_probe: bool,
    foreground_retries: u8,
    visible: Option<(u64, Slot)>,
    pending: Option<(u64, Slot)>,
    host: HWND,
    button: HWND,
    icon16: HICON,
    icon32: HICON,
    path: PathBuf,
    config: Config,
    draft: Config,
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
                    if bits & (1 << i) != 0 && *msg != 0 {
                        PostMessageW(h, *msg, 0, 0);
                    }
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
    let ico = include_bytes!("../../assets/AppLauncher.ico");
    let n = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let e = ico[6..6 + n * 16]
        .as_chunks::<16>()
        .0
        .iter()
        .min_by_key(|e| (if e[0] == 0 { 256 } else { e[0] as i32 } - px).abs())
        .unwrap();
    let off = u32::from_le_bytes(e[12..16].try_into().unwrap()) as usize;
    let len = u32::from_le_bytes(e[8..12].try_into().unwrap()) as usize;
    unsafe {
        CreateIconFromResourceEx(
            ico[off..off + len].as_ptr(),
            len as u32,
            1,
            0x30000,
            px,
            px,
            LR_DEFAULTCOLOR,
        )
    }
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
unsafe fn create_badge() -> HWND {
    CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_LAYERED,
        w(BUTTON).as_ptr(),
        w("AppLauncher").as_ptr(),
        WS_POPUP,
        0,
        0,
        1,
        1,
        null_mut(),
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    )
}

pub fn run() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let args: Option<Vec<_>> = std::env::args_os()
            .skip(1)
            .map(|s| s.into_string().ok())
            .collect();
        let mode = args.map(startup_mode).unwrap_or(StartupMode::Invalid);
        match mode {
            StartupMode::Invalid => return,
            StartupMode::Diagnose => {
                let placement = config_path()
                    .and_then(|path| load_config(&path).ok())
                    .map_or_else(WidgetPlacement::default, |config| config.widget_placement);
                match crate::placement::probe(placement) {
                    Ok(((x, y, w, h), _)) => {
                        println!("placement=available x={x} y={y} w={w} h={h}")
                    }
                    Err(reason) => println!("placement=hidden reason={reason}"),
                }
                return;
            }
            _ => {}
        }
        let background = mode == StartupMode::Resident;
        let mutex = CreateMutexW(
            null(),
            0,
            w("Local\\Denwir.AppLauncher.Singleton.v1").as_ptr(),
        );
        let last = GetLastError();
        if mutex.is_null() {
            error(null_mut(), "Не удалось открыть блокировку экземпляра.");
            return;
        }
        if last == ERROR_ALREADY_EXISTS {
            if !background {
                for _ in 0..30 {
                    let h = FindWindowW(w(HOST).as_ptr(), null());
                    if !h.is_null() {
                        let mut pid = 0;
                        GetWindowThreadProcessId(h, &mut pid);
                        AllowSetForegroundWindow(pid);
                        PostMessageW(h, ACT, 0, 0);
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(45));
                }
            }
            CloseHandle(mutex);
            return;
        }
        let _com = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let Some(path) = config_path() else {
            error(null_mut(), "Не задана папка LOCALAPPDATA.");
            CloseHandle(mutex);
            return;
        };
        let (config, load_error) = match load_config(&path) {
            Ok(c) => (c, None),
            Err(e) => (Config::default(), Some(e)),
        };
        let inst = GetModuleHandleW(null());
        let ic = icon(32);
        let small = icon(20);
        if !register(HOST, Some(editor_proc), ic, inst)
            || !register(BUTTON, Some(button_proc), small, inst)
            || !register(SURFACE, Some(surface::proc), small, inst)
        {
            error(null_mut(), "Не удалось зарегистрировать окна Windows.");
            CloseHandle(mutex);
            return;
        }
        let host = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            w(HOST).as_ptr(),
            w("AppLauncher • Профили запуска").as_ptr(),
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
            error(null_mut(), "Не удалось создать окно настроек.");
            CloseHandle(mutex);
            return;
        }
        let btn = create_badge();
        BUTTON_HANDLE.store(btn as isize, Ordering::Release);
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
            foreground_retries: FOREGROUND_RETRIES,
            visible: None,
            pending: None,
            host,
            button: btn,
            icon16: small,
            icon32: ic,
            path,
            draft: config.clone(),
            config,
            sel,
            load_error,
            font: null_mut(),
            dpi,
            editor_maximized,
            fg_hook: fg,
            shell_hook: null_mut(),
            status: String::new(),
        };
        s.connect_shell();
        STATE.with(|v| *v.borrow_mut() = Some(s));
        if !background {
            with(|s| s.open())
        }
        PostMessageW(host, RECHECK, 0, 0);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if surface::pretranslate(&msg) {
                continue;
            }
            if IsWindowVisible(host) != 0 && (msg.hwnd == host || IsChild(host, msg.hwnd) != 0) {
                if msg.message == WM_KEYDOWN && msg.wParam == VK_ESCAPE as usize {
                    SendMessageW(host, WM_CLOSE, 0, 0);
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
            if !s.button.is_null() {
                DestroyWindow(s.button);
            }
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
    static TASKBAR_CHILDREN: RefCell<HashMap<isize, Option<Rect>>> = RefCell::new(HashMap::new());
    static PANEL_OVERLAYS: RefCell<HashMap<isize, PanelOverlay>> = RefCell::new(HashMap::new());
}
#[derive(Clone, Copy)]
struct PanelOverlay {
    bounds: Rect,
    blocks_placement: bool,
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
    _: i32,
    _: u32,
    _: u32,
) {
    let shell = SHELL_HWND.load(Ordering::Acquire) as HWND;
    if shell.is_null() {
        // With no shell attached the badge is already hidden. TaskbarCreated
        // reconnects it, including after an Explorer restart.
        return;
    }
    if event == EVENT_SYSTEM_FOREGROUND {
        let covering = crate::placement::foreground_blocks_taskbar(hwnd, shell);
        let previous = FOREGROUND_COVERS_PANEL.swap(covering, Ordering::AcqRel);
        if !covering && !previous {
            // Focus can raise Explorer over a separate topmost popup without
            // changing taskbar layout. Keep the current placement proof.
            post_restore_badge_order();
            return;
        }
    } else {
        if event == EVENT_OBJECT_FOCUS && GetAncestor(hwnd, GA_ROOT) == shell {
            post_restore_badge_order();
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
        let tray = TRAY_HWND.load(Ordering::Acquire) as HWND;
        // An owned popup is not a taskbar descendant. GA_ROOT (not GA_ROOTOWNER)
        // deliberately excludes Explorer tooltips and unrelated Explorer windows.
        let root = GetAncestor(hwnd, GA_ROOT);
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
    EPOCH.fetch_add(1, Ordering::AcqRel);
    let h = MAIN.load(Ordering::Acquire) as HWND;
    if !h.is_null() && !DIRTY_GEOMETRY.swap(true, Ordering::AcqRel) {
        PostMessageW(h, RECHECK, 0, 0);
    }
}
impl State {
    unsafe fn connect_shell(&mut self) {
        if !self.shell_hook.is_null() {
            UnhookWinEvent(self.shell_hook);
            self.shell_hook = null_mut()
        }
        let h = FindWindowW(w("Shell_TrayWnd").as_ptr(), null());
        if IsWindow(self.button) == 0 {
            self.button = create_badge();
            BUTTON_HANDLE.store(self.button as isize, Ordering::Release);
        }
        SHELL_HWND.store(h as isize, Ordering::Release);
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
        FOREGROUND_COVERS_PANEL.store(
            crate::placement::foreground_blocks_taskbar(GetForegroundWindow(), h),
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
        self.layout();
        SetForegroundWindow(self.host);
    }
    unsafe fn remember_editor(&mut self) {
        if let Some(maximized) = editor_placement::remember(self.host, &self.path) {
            self.editor_maximized = maximized;
        }
    }
    unsafe fn place(&mut self) {
        if self.button.is_null() || self.fg_hook.is_null() || self.shell_hook.is_null() {
            return;
        }
        if self.probing {
            self.needs_probe = true;
            return;
        }
        self.probing = true;
        self.needs_probe = false;
        let host = self.host as isize;
        let generation = EPOCH.load(Ordering::Acquire);
        let placement = self.config.widget_placement;
        if std::thread::Builder::new()
            .name("taskbar-proof".into())
            .spawn(move || {
                let started = std::time::Instant::now();
                let slot = crate::placement::probe(placement);
                let slot = if started.elapsed() <= std::time::Duration::from_secs(2) {
                    slot
                } else {
                    Err("timeout")
                };
                if let Ok(mut p) = PROOF.lock() {
                    *p = Some((generation, slot));
                }
                PostMessageW(host as HWND, GEOMETRY_READY, 0, 0);
            })
            .is_err()
        {
            self.probing = false;
        }
    }
    unsafe fn accept_proof(&mut self) {
        let value = PROOF.lock().ok().and_then(|mut p| p.take());
        let Some((generation, slot)) = value else {
            return;
        };
        self.probing = false;
        if !DIRTY_GEOMETRY.load(Ordering::Acquire) && EPOCH.load(Ordering::Acquire) == generation {
            if let Ok(((x, y, w, h), dpi)) = slot {
                let shell = SHELL_HWND.load(Ordering::Acquire) as HWND;
                if IsWindow(shell) != 0 && GetWindow(self.button, GW_OWNER) != shell {
                    // This stays a top-level window. Ownership keeps it above
                    // Explorer while Explorer activates its taskbar.
                    SetWindowLongPtrW(self.button, GWLP_HWNDPARENT, shell as isize);
                }
                if badge::pixels(self.button, (x, y, w, h), dpi, false)
                    && SetWindowPos(
                        self.button,
                        HWND_TOPMOST,
                        x,
                        y,
                        w,
                        h,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    ) != 0
                {
                    self.visible = Some((generation, (x, y, w, h)));
                    surface::finish_recheck(self.visible);
                    if self.pending.take() == self.visible {
                        self.primary();
                    } else if badge_under_cursor(self.button) {
                        // A recheck can restore the badge under a stationary
                        // pointer after Windows canceled the old mouse tracking.
                        PostMessageW(self.button, WM_MOUSEMOVE, 0, 0);
                    }
                } else {
                    surface::finish_recheck(None);
                }
            } else {
                self.pending = None;
                surface::finish_recheck(None);
                // Focus may briefly be unset when the popup releases it.
                // Retry a bounded number of times without exposing an unproven slot.
                if matches!(slot, Err(crate::placement::FOREGROUND_TRANSITION))
                    && self.foreground_retries > 0
                    && !self.needs_probe
                {
                    self.foreground_retries -= 1;
                    SetTimer(self.host, PLACEMENT_TIMER, 125, None);
                }
            }
        }
        if self.needs_probe {
            self.place()
        }
    }
    unsafe fn clicked(&mut self) {
        let Some((g, slot)) = self.visible else {
            return;
        };
        if DIRTY_GEOMETRY.load(Ordering::Acquire)
            || EPOCH.load(Ordering::Acquire) != g
            || !badge_under_cursor(self.button)
        {
            return;
        }
        self.visible = None;
        self.pending = Some((g, slot));
        ShowWindow(self.button, SW_HIDE);
        self.place();
    }
    unsafe fn restore_badge_order(&self) {
        let Some((generation, (x, y, width, height))) = self.visible else {
            return;
        };
        if generation != EPOCH.load(Ordering::Acquire)
            || DIRTY_GEOMETRY.load(Ordering::Acquire)
            || IsWindowVisible(self.button) == 0
        {
            return;
        }
        let shell = SHELL_HWND.load(Ordering::Acquire) as HWND;
        let hit = WindowFromPoint(POINT {
            x: x + width / 2,
            y: y + height / 2,
        });
        if hit.is_null()
            || hit == self.button
            || IsWindowVisible(shell) == 0
            || crate::placement::foreground_blocks_taskbar(GetForegroundWindow(), shell)
        {
            return;
        }
        if GetAncestor(hit, GA_ROOT) != shell || crate::placement::foreign_taskbar_child(hit, shell)
        {
            request_recheck();
            return;
        }
        let pad = crate::placement::slot_padding(GetDpiForWindow(self.button).max(72) as i32);
        let protected = Rect {
            left: x - pad,
            top: y,
            right: x + width + pad,
            bottom: y + height,
        };
        let Some(panel) = crate::placement::window_bounds(shell) else {
            return;
        };
        if !panel.contains(protected)
            || crate::placement::panel_overlays(shell, panel)
                .is_none_or(|windows| windows.iter().any(|(_, b)| b.intersects(protected)))
        {
            return;
        }
        SetWindowPos(
            self.button,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
    unsafe fn dispatch(&mut self, p: Profile) {
        if p.apps.is_empty() {
            self.set_status("Профиль пуст. Добавьте приложение.");
            self.open();
            return;
        }
        let Some(guard) = GATE.try_enter() else {
            self.set_status("Профиль уже запускается.");
            return;
        };
        let h = self.host as isize;
        self.set_status(&format!("Запуск: {}", p.name));
        let r = std::thread::Builder::new()
            .name("profile-launch".into())
            .spawn(move || {
                let result = run_profile_with(&p, launch::dispatch);
                if let Ok(mut m) = REPORT.lock() {
                    *m = Some((guard, (p.name, result)));
                }
                PostMessageW(h as HWND, DONE, 0, 0);
            });
        if let Err(e) = r {
            error(self.host, &e.to_string())
        }
    }
    unsafe fn primary(&mut self) {
        if let Some(p) = self
            .config
            .profiles
            .iter()
            .find(|p| Some(p.id) == self.config.primary)
            .cloned()
        {
            self.dispatch(p)
        } else {
            self.open()
        }
    }
    unsafe fn show_surface(&mut self, menu: bool, keyboard: bool) {
        let Some((generation, (x, y, w, h))) = self.visible else {
            return;
        };
        if generation != EPOCH.load(Ordering::Acquire)
            || DIRTY_GEOMETRY.load(Ordering::Acquire)
            || IsWindowVisible(self.button) == 0
        {
            return;
        }
        let hit = if keyboard {
            WindowFromPoint(POINT {
                x: x + w / 2,
                y: y + h / 2,
            }) == self.button
        } else {
            badge_under_cursor(self.button)
        };
        if !hit {
            return;
        }
        surface::open(self.button, &self.config, menu, keyboard);
    }
    unsafe fn selected(&mut self, action: surface::Action, keyboard: bool) {
        match action {
            surface::Action::Profiles => {
                self.open();
                self.show_profiles();
            }
            surface::Action::About => about::show(self.host, self.button, self.config.theme),
            surface::Action::ContextMenu | surface::Action::PlacementMenu => {
                if self.visible.is_some() && IsWindowVisible(self.button) != 0 {
                    surface::open_menu_page(
                        self.button,
                        &self.config,
                        matches!(action, surface::Action::PlacementMenu),
                        keyboard,
                    );
                }
            }
            surface::Action::Placement(placement) => self.set_widget_placement(placement),
            surface::Action::Exit => {
                if self.may_close() {
                    PostQuitMessage(0);
                }
            }
            surface::Action::Profile(id) => {
                if let Some(profile) = self.config.profiles.iter().find(|p| p.id == id).cloned() {
                    self.dispatch(profile);
                }
            }
        }
    }
}
unsafe extern "system" fn editor_proc(h: HWND, m: u32, wp: usize, lp: isize) -> isize {
    let deferred = if SHELL_MSG.get() != 0 && m == SHELL_MSG.get() {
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
                EPOCH.fetch_add(1, Ordering::AcqRel);
                DIRTY_GEOMETRY.store(true, Ordering::Release);
                let b = BUTTON_HANDLE.load(Ordering::Acquire) as HWND;
                if !b.is_null() {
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
    if SHELL_MSG.get() != 0 && m == SHELL_MSG.get() {
        surface::close();
        with(|s| s.connect_shell());
        PostMessageW(h, RECHECK, 0, 0);
        return 0;
    }
    match m {
        ADD_APPLICATION => {
            surface::close();
            ui::add_application(h);
            0
        }
        CLICK | MENU | HOVER | SELECT if ui::add_app::is_open() => {
            surface::take_action();
            0
        }
        ACT => {
            surface::close();
            with(|s| s.open());
            0
        }
        CLICK => {
            if wp as u64 == EPOCH.load(Ordering::Acquire) {
                surface::close();
                with(|s| s.clicked());
            }
            0
        }
        MENU | HOVER => {
            with(|s| s.show_surface(m == MENU, m == MENU && wp != 0));
            0
        }
        SELECT => {
            if let Some((action, keyboard)) = surface::take_action() {
                with(|s| s.selected(action, keyboard))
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
        WM_TIMER if wp == RESTORE_ORDER_TIMER => {
            KillTimer(h, RESTORE_ORDER_TIMER);
            with(|s| s.restore_badge_order());
            0
        }
        RECHECK | WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            DIRTY_GEOMETRY.store(false, Ordering::Release);
            EPOCH.fetch_add(1, Ordering::AcqRel);
            if m == RECHECK {
                surface::begin_recheck();
            } else {
                surface::close();
            }
            with(|s| {
                s.visible = None;
                s.pending = None;
                s.foreground_retries = FOREGROUND_RETRIES;
                ShowWindow(s.button, SW_HIDE);
                KillTimer(h, PLACEMENT_TIMER);
                if SetTimer(h, PLACEMENT_TIMER, 125, None) == 0 {
                    surface::close();
                    s.set_status("Кнопка скрыта: Windows не подтвердила свободное место.");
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
            let batch = REPORT.lock().ok().and_then(|mut m| m.take());
            let Some((_guard, (name, steps))) = batch else {
                return 0;
            };
            with(|s| {
                let errors: Vec<_> = steps
                    .iter()
                    .filter_map(|x| x.error.as_ref().map(|e| format!("{}: {}", x.name, e)))
                    .collect();
                let status = format!(
                    "{name}: передано Windows {}/{}.",
                    steps.len() - errors.len(),
                    steps.len()
                );
                s.set_status(&status);
                if !errors.is_empty() {
                    error(s.host, &format!("{}\n\n{}", status, errors.join("\n")));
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
const SINGLE_CLICK_TIMER: usize = 1;
thread_local! {
    static ARM: Cell<bool> = const { Cell::new(false) };
    static LEFT_PRESSED: Cell<bool> = const { Cell::new(false) };
    static SINGLE_CLICK: Cell<Option<u64>> = const { Cell::new(None) };
}

unsafe fn cancel_badge_click(h: HWND) {
    KillTimer(h, SINGLE_CLICK_TIMER);
    SINGLE_CLICK.set(None);
    LEFT_PRESSED.set(false);
}
unsafe fn badge_under_cursor(hwnd: HWND) -> bool {
    let mut pt = POINT::default();
    IsWindowVisible(hwnd) != 0 && GetCursorPos(&mut pt) != 0 && WindowFromPoint(pt) == hwnd
}

unsafe extern "system" fn button_proc(h: HWND, m: u32, wp: usize, lp: isize) -> isize {
    let host = MAIN.load(Ordering::Acquire) as HWND;
    match m {
        WM_MOUSEMOVE => {
            ARM.with(|a| {
                if !a.get() && badge_under_cursor(h) {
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
            0
        }
        WM_MOUSEHOVER => {
            PostMessageW(host, HOVER, 0, 0);
            0
        }
        WM_MOUSELEAVE => {
            if ARM.replace(false) {
                badge::hover(h, false);
            }
            0
        }
        WM_SHOWWINDOW if wp == 0 => {
            ARM.set(false);
            cancel_badge_click(h);
            DefWindowProcW(h, m, wp, lp)
        }
        WM_LBUTTONDOWN => {
            LEFT_PRESSED.set(true);
            0
        }
        WM_LBUTTONDBLCLK | WM_CANCELMODE | WM_NCDESTROY => {
            cancel_badge_click(h);
            DefWindowProcW(h, m, wp, lp)
        }
        WM_LBUTTONUP => {
            if LEFT_PRESSED.replace(false)
                && SetTimer(h, SINGLE_CLICK_TIMER, GetDoubleClickTime(), None) != 0
            {
                SINGLE_CLICK.set(Some(EPOCH.load(Ordering::Acquire)));
            }
            0
        }
        WM_TIMER if wp == SINGLE_CLICK_TIMER => {
            KillTimer(h, SINGLE_CLICK_TIMER);
            if let Some(generation) = SINGLE_CLICK.take() {
                if generation == EPOCH.load(Ordering::Acquire)
                    && !DIRTY_GEOMETRY.load(Ordering::Acquire)
                    && badge_under_cursor(h)
                {
                    PostMessageW(host, CLICK, generation as usize, 0);
                }
            }
            0
        }
        // DefWindowProc translates a real WM_RBUTTONUP into WM_CONTEXTMENU.
        // Consume only the latter so a single gesture cannot enqueue two menus.
        WM_CONTEXTMENU => {
            cancel_badge_click(h);
            PostMessageW(host, MENU, usize::from(lp == -1), 0);
            0
        }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_PAINT => {
            ValidateRect(h, null());
            0
        }
        _ => DefWindowProcW(h, m, wp, lp),
    }
}
