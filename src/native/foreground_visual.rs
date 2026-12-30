//! Visual-only foreground receipt refresh. A fast Explorer focus transition
//! can retain only the old picture; no new launch authority is inferred.
use super::*;
use std::{
    io::Write,
    time::{Duration, Instant},
};
const LIMIT: Duration = Duration::from_millis(250);
// An observed, independently verified empty Explorer staging HWND can
// remain foreground for ~453 ms even after the physical Alt release.
const FOCUS_LIMIT: Duration = Duration::from_millis(600);
const QUIET: Duration = Duration::from_millis(20);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Stage,
    Switcher,
    Ordinary,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Observed {
    hwnd: isize,
    pid: u32,
    kind: Kind,
}
// Context-only intent, either actual logical secondary DOWN or that
// physical button held on the exact badge during the verified Shell focus
// transition. This is not a profile press or a queued action.
#[derive(Clone, Copy, PartialEq, Eq)]
struct ContextPress {
    generation: u64,
    frame: Frame,
    badge: isize,
    foreground: Observed,
}
// An actual direct taskbar context activation is followed by a short
// sequence of native Explorer client-SELF focus notifications. Their
// strictly unchanged native receipt may survive only this same activation.
#[derive(Clone, Copy, PartialEq, Eq)]
struct ContextFocus {
    press: ContextPress,
    deadline: Instant,
}
impl ContextFocus {
    fn matches(
        self,
        live: ContextPress,
        emitter: u32,
        object: i32,
        child: i32,
        now: Instant,
    ) -> bool {
        self.press == live
            && now < self.deadline
            && emitter != 0
            && live.foreground.pid == emitter
            && live.foreground.hwnd == live.frame.geometry.shell
            && live
                .frame
                .backing
                .iter()
                .all(|&h| h == live.foreground.hwnd)
            && object == OBJID_CLIENT
            && child == CHILDID_SELF as i32
    }
}
fn logical_mouse_keys(swapped: bool) -> (i32, i32) {
    if swapped {
        (VK_RBUTTON as i32, VK_LBUTTON as i32)
    } else {
        (VK_LBUTTON as i32, VK_RBUTTON as i32)
    }
}
unsafe fn mouse_buttons() -> (bool, bool) {
    let (primary, secondary) = logical_mouse_keys(GetSystemMetrics(SM_SWAPBUTTON) != 0);
    (
        GetAsyncKeyState(primary) < 0,
        GetAsyncKeyState(secondary) < 0,
    )
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ContextTrigger {
    Foreground(isize),
    ButtonDown,
    // Constructed only after a genuine current release of a saved press.
    ButtonUp,
}
impl ContextTrigger {
    fn current_buttons(self, buttons: (bool, bool)) -> bool {
        !buttons.0 && (self != Self::ButtonUp || !buttons.1)
    }
}
fn direct_context(
    frame: Frame,
    explorer: u32,
    actual: Observed,
    trigger: ContextTrigger,
    buttons: (bool, bool),
) -> bool {
    explorer != 0
        && actual.kind == Kind::Ordinary
        && actual.pid == explorer
        && actual.hwnd == frame.geometry.shell
        && match trigger {
            ContextTrigger::Foreground(event) => event == actual.hwnd && buttons == (false, true),
            ContextTrigger::ButtonDown => buttons == (false, true),
            ContextTrigger::ButtonUp => buttons == (false, false),
        }
        && frame.backing.iter().all(|&h| h == actual.hwnd)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ContextReceipt {
    Current,
    Rebind { prior: isize, pid: u32 },
    Missing,
}
fn context_receipt(now: ContextPress, cached: Option<(u64, Frame, isize, u32)>) -> ContextReceipt {
    match cached {
        Some((g, frame, fg, pid))
            if g == now.generation && frame == now.frame && fg != 0 && pid != 0 =>
        {
            if fg == now.foreground.hwnd && pid == now.foreground.pid {
                ContextReceipt::Current
            } else if fg != now.foreground.hwnd
                && now.foreground.hwnd == frame.geometry.shell
                && frame.backing.iter().all(|&h| h == now.foreground.hwnd)
            {
                ContextReceipt::Rebind { prior: fg, pid }
            } else {
                ContextReceipt::Missing
            }
        }
        _ => ContextReceipt::Missing,
    }
}
fn release_matches(old: ContextPress, now: ContextPress, receipt: ContextReceipt) -> bool {
    if old.generation != now.generation || old.frame != now.frame || old.badge != now.badge {
        return false;
    }
    match receipt {
        ContextReceipt::Current => old.foreground == now.foreground,
        ContextReceipt::Rebind { prior, pid } => {
            old.foreground == now.foreground
                || (old.foreground.hwnd == prior && old.foreground.pid == pid)
        }
        ContextReceipt::Missing => false,
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct FocusHold {
    receipt: u64,
    generation: u64,
    frame: Frame,
    badge: isize,
    deadline: Instant,
    quiet_until: Instant,
    observed: Observed,
}
impl FocusHold {
    fn new(generation: u64, frame: Frame, badge: isize, observed: Observed, now: Instant) -> Self {
        Self {
            receipt: generation,
            generation,
            frame,
            badge,
            deadline: now + FOCUS_LIMIT,
            quiet_until: now + QUIET,
            observed,
        }
    }
    fn record(self, actual: Observed, now: Instant) -> Option<Self> {
        if now >= self.deadline {
            return None;
        }
        Some(if actual == self.observed {
            self
        } else {
            Self {
                observed: actual,
                quiet_until: now + QUIET,
                ..self
            }
        })
    }
    fn due(self) -> Instant {
        if self.observed.kind == Kind::Stage {
            self.deadline
        } else {
            self.quiet_until.min(self.deadline)
        }
    }
    fn ready(self, now: Instant) -> bool {
        now < self.deadline && self.observed.kind != Kind::Stage && now >= self.quiet_until
    }
    fn may_publish(
        self,
        active: Option<Self>,
        now: Instant,
        epoch: u64,
        dirty: bool,
        observed: Observed,
    ) -> bool {
        active == Some(self)
            && self.ready(now)
            && epoch == self.generation
            && !dirty
            && observed == self.observed
    }
    fn shell(self) -> HWND {
        self.frame.geometry.shell as HWND
    }
    fn button(self) -> HWND {
        self.badge as HWND
    }
    fn valid_receipt(self, p: &NativeLayoutProof) -> bool {
        p.generation == self.receipt
            && p.frame == self.frame
            && p.foreground != 0
            && p.foreground_pid != 0
    }
    unsafe fn geometry(self) -> bool {
        Instant::now() < self.deadline
            && native_visual_geometry_current(self.generation, self.frame, self.button())
            && native_layout::badge_hits(self.button(), self.frame.slot)
            && GetWindowLongPtrW(self.button(), GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT == 0
    }
    unsafe fn candidate(self) -> Result<Observed, &'static str> {
        // Observe actual safe foreground before and after the independent
        // geometry/overlay/hits/metadata check, not one transient HWND twice.
        observe(self.shell(), GetForegroundWindow())?;
        if !self.geometry() {
            return Err("hold-frame-or-hits");
        }
        let meta = native_layout::capture_metadata(self.shell(), self.button())?;
        let same = LAST_NATIVE_LAYOUT.with(|c| {
            c.try_borrow().is_ok_and(|c| {
                c.as_ref()
                    .is_some_and(|p| self.valid_receipt(p) && p.layout.same_visual_metadata(&meta))
            })
        });
        if !same || !self.geometry() {
            return Err("hold-native-change");
        }
        observe(self.shell(), GetForegroundWindow())
    }
}
thread_local! {
    static HOLD:Cell<Option<FocusHold>>=const{Cell::new(None)};
    static CONTEXT_PRESS:Cell<Option<ContextPress>>=const{Cell::new(None)};
    static CONTEXT_FOCUS:Cell<Option<ContextFocus>>=const{Cell::new(None)};
    static LAST_SWITCHER:Cell<Option<(isize,u32)>>=const{Cell::new(None)};
    static TRACE:RefCell<Option<(std::fs::File,u32)>>=RefCell::new(std::env::var_os("TAL_FOREGROUND_VISUAL_TRACE").map(PathBuf::from).filter(|p|p.is_absolute()).and_then(|p|std::fs::OpenOptions::new().create_new(true).write(true).open(p).ok()).map(|f|(f,0)));
}
fn trace(msg: impl FnOnce() -> String) {
    TRACE.with(|v| {
        if let Ok(mut v) = v.try_borrow_mut() {
            if let Some((f, n)) = v.as_mut().filter(|(_, n)| *n < 1024) {
                *n += 1;
                let _ = writeln!(
                    f,
                    "{} {}",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis(),
                    msg()
                );
            }
        }
    });
}
pub(super) fn active() -> bool {
    HOLD.get().is_some()
}
unsafe fn clear_hold(label: &str) {
    if HOLD.take().is_some() {
        KillTimer(MAIN.load(Ordering::Acquire) as HWND, FOREGROUND_STAGE_TIMER);
        trace(|| label.into());
    }
}
pub(super) fn clear_context_focus() {
    CONTEXT_FOCUS.set(None);
}
pub(super) fn clear_context_press() {
    CONTEXT_PRESS.set(None);
    clear_context_focus();
}
pub(super) unsafe fn cancel() {
    clear_context_press();
    clear_hold("stage-cancel");
    LAST_SWITCHER.set(None);
}

unsafe fn shell_identity(shell: HWND, h: HWND, class: &str) -> bool {
    if h.is_null()
        || shell.is_null()
        || IsWindow(h) == 0
        || IsWindow(shell) == 0
        || GetAncestor(h, GA_ROOT) != h
    {
        return false;
    }
    let explorer = crate::placement::pid(shell);
    if explorer == 0 || explorer != SHELL_PID.get() || crate::placement::pid(h) != explorer {
        return false;
    }
    let mut name = [0u16; 64];
    let n = GetClassNameW(h, name.as_mut_ptr(), name.len() as i32);
    if n <= 0
        || !name[..(n as usize).min(name.len())]
            .iter()
            .copied()
            .eq(class.encode_utf16())
    {
        return false;
    }
    let monitor = MonitorFromWindow(shell, MONITOR_DEFAULTTONEAREST);
    !monitor.is_null() && MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) == monitor
}
fn staging_shape(rect: RECT, style: u32, visible: bool, iconic: bool, cloak: Option<u32>) -> bool {
    !visible
        && !iconic
        && cloak == Some(0)
        && style & (WS_POPUP | WS_CHILD | WS_VISIBLE) == WS_POPUP
        && rect.left == rect.right
        && rect.top == rect.bottom
}
unsafe fn staging_identity(shell: HWND, h: HWND) -> bool {
    if !shell_identity(shell, h, "ForegroundStaging") {
        return false;
    }
    let mut rect = RECT::default();
    if GetWindowRect(h, &mut rect) == 0 {
        return false;
    }
    let mut cloak = 0u32;
    let cloaked = (DwmGetWindowAttribute(
        h,
        DWMWA_CLOAKED as u32,
        (&mut cloak as *mut u32).cast(),
        std::mem::size_of::<u32>() as u32,
    ) >= 0)
        .then_some(cloak);
    staging_shape(
        rect,
        GetWindowLongPtrW(h, GWL_STYLE) as u32,
        IsWindowVisible(h) != 0,
        IsIconic(h) != 0,
        cloaked,
    )
}
pub(super) unsafe fn switcher(shell: HWND, fg: HWND) -> bool {
    GetForegroundWindow() == fg && shell_identity(shell, fg, "XamlExplorerHostIslandWindow")
}
fn safe_kind(staging: bool, covering: bool, switcher: bool) -> Option<Kind> {
    if staging {
        Some(Kind::Stage)
    } else if covering {
        None
    } else if switcher {
        Some(Kind::Switcher)
    } else {
        Some(Kind::Ordinary)
    }
}
unsafe fn classify(shell: HWND, h: HWND) -> Result<Observed, &'static str> {
    if h.is_null() || IsWindow(h) == 0 {
        return Err("focus-unknown");
    }
    let pid = crate::placement::pid(h);
    if pid == 0 {
        return Err("focus-unknown");
    }
    let staging = staging_identity(shell, h);
    let covering = crate::placement::foreground_blocks_taskbar(h, shell);
    let kind = safe_kind(
        staging,
        covering,
        !covering && shell_identity(shell, h, "XamlExplorerHostIslandWindow"),
    )
    .ok_or("focus-covered")?;
    Ok(Observed {
        hwnd: h as isize,
        pid,
        kind,
    })
}
unsafe fn observe(shell: HWND, first: HWND) -> Result<Observed, &'static str> {
    // Out-of-context delivery may straddle two short-lived HWNDs. Every
    // observed one must be independently harmless; NULL/unknown/cover fail.
    let seen = classify(shell, first)?;
    let latest = GetForegroundWindow();
    if latest == first {
        Ok(seen)
    } else {
        classify(shell, latest)
    }
}
/// Only the exact native focus sequence after the verified physical RMB
/// activation. This neither changes the cached layout nor admits a gesture.
pub(super) unsafe fn retain_context_focus(
    shell: HWND,
    target: HWND,
    object: i32,
    child: i32,
    source_thread: u32,
) -> bool {
    let Some(hold) = CONTEXT_FOCUS.get() else {
        return false;
    };
    if NATIVE_VISUAL_CHECK.replace(true) {
        return false;
    }
    let result = (|| {
        let press = hold.press;
        let badge = press.badge as HWND;
        let explorer = SHELL_PID.get();
        let mut target_pid = 0;
        let target_tid = GetWindowThreadProcessId(target, &mut target_pid);
        let source = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, source_thread);
        if source.is_null() {
            return false;
        }
        let emitter = GetProcessIdOfThread(source);
        CloseHandle(source);
        let check = || {
            hold.matches(
                ContextPress {
                    generation: EPOCH.load(Ordering::Acquire),
                    frame: press.frame,
                    badge: BUTTON_HANDLE.load(Ordering::Acquire),
                    foreground: Observed {
                        hwnd: GetForegroundWindow() as isize,
                        pid: explorer,
                        kind: Kind::Ordinary,
                    },
                },
                emitter,
                object,
                child,
                Instant::now(),
            ) && CONTEXT_FOCUS.get() == Some(hold)
                && explorer == target_pid
                && target_tid != 0
                && IsWindow(target) != 0
                && GetAncestor(target, GA_ROOT) == shell
                && shell_identity(shell, shell, "Shell_TrayWnd")
                && native_visual_live(press.generation, press.frame, badge, shell)
                && native_layout::badge_hits(badge, press.frame.slot)
                && GetWindowLongPtrW(badge, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT == 0
        };
        if !check()
            || !STATE.with(|s| {
                s.try_borrow().is_ok_and(|s| {
                    s.as_ref().is_some_and(|s| {
                        !s.probing
                            && !s.exiting
                            && s.pending.is_none()
                            && s.button == badge
                            && s.authorized == Some((press.generation, press.frame.slot))
                    })
                })
            })
        {
            return false;
        }
        let Ok(layout) = native_layout::capture_reorder(shell, badge) else {
            return false;
        };
        let mut last_pid = 0;
        GetWindowThreadProcessId(target, &mut last_pid) == target_tid
            && last_pid == explorer
            && (target == shell
                || layout.contains_native_child(target as isize, explorer, target_tid))
            && LAST_NATIVE_LAYOUT.with(|cache| {
                cache.try_borrow().is_ok_and(|cache| {
                    cache.as_ref().is_some_and(|p| {
                        p.generation == press.generation
                            && p.frame == press.frame
                            && p.foreground == shell as isize
                            && p.foreground_pid == explorer
                            && p.layout == layout
                    })
                })
            })
            && check()
    })();
    NATIVE_VISUAL_CHECK.set(false);
    if result {
        trace(|| {
            format!(
                "context-focus-retained epoch={} target={:#x} tid={source_thread}",
                hold.press.generation, target as isize
            )
        });
    } else {
        clear_context_focus();
    }
    result
}
unsafe fn current_context(badge: HWND, lp: LPARAM) -> Option<ContextPress> {
    let frame = LAST_FRAME.get()?;
    let generation = EPOCH.load(Ordering::Acquire);
    let foreground = classify(frame.geometry.shell as HWND, GetForegroundWindow()).ok()?;
    // DOWN/UP carry client coordinates for the actual mouse message.
    let mut event = POINT {
        x: lp as i16 as i32,
        y: (lp >> 16) as i16 as i32,
    };
    (foreground.kind == Kind::Ordinary
        && ClientToScreen(badge, &mut event) != 0
        && WindowFromPoint(event) == badge
        && badge_under_cursor(badge)
        && badge_anchor_current(badge)
        && foreground.hwnd == GetForegroundWindow() as isize
        && EPOCH.load(Ordering::Acquire) == generation
        && LAST_FRAME.get() == Some(frame))
    .then_some(ContextPress {
        generation,
        frame,
        badge: badge as isize,
        foreground,
    })
}
fn cached_context(now: ContextPress) -> ContextReceipt {
    if now.foreground.hwnd != now.frame.geometry.shell {
        // Unchanged ordinary-foreground context route, not a Shell rebind.
        return ContextReceipt::Current;
    }
    let cached = LAST_NATIVE_LAYOUT.with(|c| {
        c.try_borrow().ok().and_then(|c| {
            c.as_ref()
                .map(|p| (p.generation, p.frame, p.foreground, p.foreground_pid))
        })
    });
    context_receipt(now, cached)
}
unsafe fn rebind_context_message(
    now: ContextPress,
    lp: LPARAM,
    trigger: ContextTrigger,
) -> Option<ContextPress> {
    let shell = now.frame.geometry.shell as HWND;
    if previous_switcher(shell) != Ok(false) || NATIVE_VISUAL_CHECK.replace(true) {
        request_recheck();
        return None;
    }
    clear_context_press();
    let result = if EPOCH.load(Ordering::Acquire) == now.generation
        && LAST_FRAME.get() == Some(now.frame)
        && BUTTON_HANDLE.load(Ordering::Acquire) == now.badge
        && GetForegroundWindow() == shell
        && !DIRTY_GEOMETRY.load(Ordering::Acquire)
        && matches!(cached_context(now), ContextReceipt::Rebind { .. })
    {
        ordinary(shell, now.foreground, trigger)
    } else {
        Err("context-message-interrupted")
    };
    NATIVE_VISUAL_CHECK.set(false);
    if let Err(why) = result {
        trace(|| format!("context-message-denied {trigger:?} {why}"));
        request_recheck();
        return None;
    }
    // Publish has already updated LAST_FOREGROUND. A late duplicate Shell
    // WinEvent is not another activation or another epoch.
    LAST_SHELL_FOCUS.set(None);
    FOREGROUND_COVERS_PANEL.store(false, Ordering::Release);
    let press = CONTEXT_PRESS.take()?;
    (Some(press) == current_context(now.badge as HWND, lp)).then_some(press)
}
unsafe fn acknowledge_current_context(now: ContextPress) -> bool {
    // The full native receipt already records Shell; do not make a new
    // epoch merely because the foreground hook observed it late or not at all.
    if EPOCH.load(Ordering::Acquire) != now.generation
        || LAST_FRAME.get() != Some(now.frame)
        || DIRTY_GEOMETRY.load(Ordering::Acquire)
        || GetForegroundWindow() as isize != now.foreground.hwnd
    {
        return false;
    }
    if now.foreground.hwnd == now.frame.geometry.shell {
        if LAST_FOREGROUND.replace(now.foreground.hwnd) != now.foreground.hwnd {
            LAST_SHELL_FOCUS.set(None);
        }
        FOREGROUND_COVERS_PANEL.store(false, Ordering::Release);
    }
    true
}
pub(super) unsafe fn context_down(badge: HWND, lp: LPARAM) {
    let old = CONTEXT_PRESS.take();
    let Some(now) = current_context(badge, lp) else {
        return;
    };
    let buttons = mouse_buttons();
    // If UP was physically released before its queued DOWN was delivered,
    // preserve only an already-proved exact held Shell context press.
    if buttons == (false, false) && old == Some(now) {
        CONTEXT_PRESS.set(old);
    } else if buttons == (false, true) {
        match cached_context(now) {
            ContextReceipt::Current => {
                if acknowledge_current_context(now) {
                    CONTEXT_PRESS.set(Some(now));
                }
            }
            ContextReceipt::Rebind { .. } => {
                CONTEXT_PRESS.set(rebind_context_message(now, lp, ContextTrigger::ButtonDown))
            }
            ContextReceipt::Missing => request_recheck(),
        }
    }
}
pub(super) unsafe fn context_up(badge: HWND, lp: LPARAM) -> bool {
    let Some(old) = CONTEXT_PRESS.take() else {
        return false;
    };
    if mouse_buttons() != (false, false) {
        return false;
    }
    let Some(now) = current_context(badge, lp) else {
        return false;
    };
    let receipt = cached_context(now);
    if !release_matches(old, now, receipt) {
        if receipt == ContextReceipt::Missing
            && old.generation == now.generation
            && old.frame == now.frame
            && old.badge == now.badge
        {
            request_recheck();
        }
        return false;
    }
    match receipt {
        ContextReceipt::Current => acknowledge_current_context(now),
        ContextReceipt::Rebind { .. } => {
            rebind_context_message(now, lp, ContextTrigger::ButtonUp).is_some()
                && mouse_buttons() == (false, false)
        }
        ContextReceipt::Missing => false,
    }
}
pub(super) unsafe fn remember_receipt(shell: HWND, fg: HWND) {
    LAST_SWITCHER.set(if switcher(shell, fg) {
        Some((fg as isize, crate::placement::pid(fg)))
    } else {
        None
    });
}
unsafe fn previous_switcher(shell: HWND) -> Result<bool, &'static str> {
    let cached = LAST_NATIVE_LAYOUT.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|c| c.as_ref().map(|p| (p.foreground, p.foreground_pid)))
    });
    let Some((h, pid)) = cached else {
        return Ok(false);
    };
    let verified = pid != 0
        && pid == SHELL_PID.get()
        && shell_identity(shell, h as HWND, "XamlExplorerHostIslandWindow");
    if LAST_SWITCHER.get() == Some((h, pid)) && !verified {
        return Err("prior-switcher-missing");
    }
    Ok(verified)
}
fn receipt_matches(generation: u64, frame: Frame, layout: &native_layout::Snapshot) -> bool {
    LAST_NATIVE_LAYOUT.with(|c| {
        c.try_borrow().is_ok_and(|c| {
            c.as_ref().is_some_and(|p| {
                p.generation == generation
                    && p.frame == frame
                    && p.foreground != 0
                    && p.foreground_pid != 0
                    && p.layout == *layout
            })
        })
    })
}
unsafe fn publish(
    receipt: u64,
    generation: u64,
    frame: Frame,
    layout: native_layout::Snapshot,
    observed: Observed,
) -> Result<(), &'static str> {
    LAST_NATIVE_LAYOUT.with(|c| {
        let mut c = c.try_borrow_mut().map_err(|_| "foreground-native-busy")?;
        let p = c
            .as_mut()
            .filter(|p| p.generation == receipt && p.frame == frame && p.layout == layout)
            .ok_or("foreground-native-change")?;
        p.generation = generation;
        p.foreground = observed.hwnd;
        p.foreground_pid = observed.pid;
        p.layout = layout;
        Ok(())
    })?;
    LAST_SWITCHER.set((observed.kind == Kind::Switcher).then_some((observed.hwnd, observed.pid)));
    LAST_FOREGROUND.set(observed.hwnd);
    Ok(())
}
unsafe fn arm(h: FocusHold) -> bool {
    let now = Instant::now();
    if now >= h.deadline {
        return false;
    }
    let remaining = h.due().saturating_duration_since(now);
    SetTimer(
        MAIN.load(Ordering::Acquire) as HWND,
        FOREGROUND_STAGE_TIMER,
        (remaining.as_millis() as u32).max(1),
        None,
    ) != 0
}
unsafe fn advance(h: FocusHold, actual: Observed, always_arm: bool) -> Result<(), &'static str> {
    if HOLD.get() != Some(h)
        || EPOCH.load(Ordering::Acquire) != h.generation
        || DIRTY_GEOMETRY.load(Ordering::Acquire)
    {
        return Err("hold-interrupted");
    }
    let new = h.record(actual, Instant::now()).ok_or("stage-expired")?;
    HOLD.set(Some(new));
    if (always_arm || new != h) && !arm(new) {
        return Err("stage-timer");
    }
    if new != h {
        trace(|| {
            format!(
                "stage-continue fg={:#x} pid={} epoch={} kind={:?} ttl-ms=600",
                actual.hwnd, actual.pid, h.generation, actual.kind
            )
        });
    }
    Ok(())
}
unsafe fn retry_quiet(h: FocusHold, actual: Observed) -> Result<(), &'static str> {
    let now = Instant::now();
    if HOLD.get() != Some(h)
        || EPOCH.load(Ordering::Acquire) != h.generation
        || DIRTY_GEOMETRY.load(Ordering::Acquire)
    {
        return Err("hold-interrupted");
    }
    let mut next = h.record(actual, now).ok_or("stage-expired")?;
    // Even if focus returned to the original HWND during the observation,
    // any interrupted proof must wait a genuinely new quiet interval.
    next.quiet_until = now + QUIET;
    HOLD.set(Some(next));
    if !arm(next) {
        return Err("stage-timer");
    }
    trace(|| {
        format!(
            "focus-proof-retry fg={:#x} pid={} epoch={} kind={:?}",
            actual.hwnd, actual.pid, h.generation, actual.kind
        )
    });
    Ok(())
}
unsafe fn begin(shell: HWND, observed: Observed, started: Instant) -> Result<(), &'static str> {
    STATE.with(|state| {
        let mut state = state.try_borrow_mut().map_err(|_| "foreground-busy")?;
        let s = state.as_mut().ok_or("foreground-no-state")?;
        let frame = LAST_FRAME
            .get()
            .filter(|f| f.geometry.shell == shell as isize)
            .ok_or("foreground-no-frame")?;
        let old = EPOCH.load(Ordering::Acquire);
        let badge = s.button;
        if s.probing
            || s.exiting
            || s.pending.is_some()
            || s.authorized != Some((old, frame.slot))
            || !surface::can_reset_intent()
        {
            return Err("foreground-busy");
        }
        let seed = FocusHold::new(old, frame, badge as isize, observed, started);
        let actual = seed.candidate()?;
        let next = old.checked_add(1).ok_or("foreground-epoch")?;
        if EPOCH
            .compare_exchange(old, next, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err("hold-interrupted");
        }
        s.authorized = None;
        surface::close();
        if ARM.replace(false) {
            badge::hover(badge, false);
        }
        let mut hold = FocusHold {
            generation: next,
            ..seed.record(actual, Instant::now()).ok_or("stage-expired")?
        };
        HOLD.set(Some(hold));
        let actual = hold.candidate()?;
        if HOLD.get() != Some(hold) {
            return Err("hold-interrupted");
        }
        hold = hold.record(actual, Instant::now()).ok_or("stage-expired")?;
        HOLD.set(Some(hold));
        if !arm(hold) {
            return Err("stage-timer");
        }
        trace(|| {
            format!(
                "stage-start fg={:#x} pid={} epoch={next} kind={:?} ttl-ms=600",
                actual.hwnd, actual.pid, actual.kind
            )
        });
        Ok(())
    })
}

/// The ordinary previous candidate's synchronous rebind is unchanged in
/// scope: outside a verified switch transition, an uncertain focus hides.
unsafe fn ordinary(
    shell: HWND,
    actual: Observed,
    trigger: ContextTrigger,
) -> Result<(), &'static str> {
    let started = Instant::now();
    let fg = actual.hwnd as HWND;
    STATE.with(|state| {
        let mut state = state.try_borrow_mut().map_err(|_| "foreground-busy")?;
        let s = state.as_mut().ok_or("foreground-no-state")?;
        let frame = LAST_FRAME
            .get()
            .filter(|f| f.geometry.shell == shell as isize)
            .ok_or("foreground-no-frame")?;
        let old = EPOCH.load(Ordering::Acquire);
        let badge = s.button;
        if s.probing || s.exiting || s.pending.is_some() || s.authorized != Some((old, frame.slot))
        {
            return Err("foreground-busy");
        }
        let live = |e| native_visual_live(e, frame, badge, fg);
        if !live(old)
            || !native_layout::badge_hits(badge, frame.slot)
            || GetWindowLongPtrW(badge, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT != 0
        {
            return Err("foreground-frame-or-hit");
        }
        // A real physical context gesture can be observed at the Shell
        // foreground callback or our actual DOWN/UP when that callback is
        // missing. Only verified Explorer ROOT backing may be retained while
        // held; a genuine completed UP receives fresh backing instead.
        let context = direct_context(frame, SHELL_PID.get(), actual, trigger, mouse_buttons())
            && badge_under_cursor(badge)
            && shell_identity(shell, fg, "Shell_TrayWnd")
            && LAST_NATIVE_LAYOUT.with(|cache| {
                cache.try_borrow().is_ok_and(|cache| {
                    cache.as_ref().is_some_and(|p| {
                        p.generation == old
                            && p.frame == frame
                            && p.foreground != 0
                            && p.foreground != actual.hwnd
                            && p.foreground_pid != 0
                    })
                })
            });
        if !context && !matches!(trigger, ContextTrigger::Foreground(_)) {
            return Err("context-message-scope");
        }
        let before = native_layout::capture_reorder(shell, badge)?;
        if !receipt_matches(old, frame, &before)
            || EPOCH.load(Ordering::Acquire) != old
            || DIRTY_GEOMETRY.load(Ordering::Acquire)
        {
            return Err("foreground-native-change");
        }
        if !surface::can_reset_intent() {
            return Err("foreground-surface-busy");
        }
        let keep_surface = surface::owns_active_foreground(fg);
        let next = old.checked_add(1).ok_or("foreground-epoch")?;
        if EPOCH
            .compare_exchange(old, next, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err("foreground-interrupted");
        }
        s.authorized = None;
        if keep_surface {
            if !surface::pause_for_native_settle(old, frame.slot, badge, started + LIMIT) {
                return Err("foreground-surface-changed");
            }
        } else {
            surface::close();
        }
        if ARM.replace(false) {
            badge::hover(badge, false);
        }
        let mut cursor = POINT::default();
        if GetCursorPos(&mut cursor) == 0
            || (context
                && (WindowFromPoint(cursor) != badge || !trigger.current_buttons(mouse_buttons())))
            || (!context
                && (GetAsyncKeyState(VK_LBUTTON as i32) < 0
                    || GetAsyncKeyState(VK_RBUTTON as i32) < 0)
                && WindowFromPoint(cursor) == badge)
        {
            return Err("foreground-pointer");
        }
        if (!context || trigger == ContextTrigger::ButtonUp)
            && (!live(next)
                || !visual_mouse_mode(badge, true)
                || crate::placement::explorer_backing(shell, frame.protected())
                    != Some(frame.backing)
                || !live(next)
                || !visual_mouse_mode(badge, false))
        {
            hide_uncertain_visual(badge);
            return Err("foreground-backing");
        }
        let after = native_layout::capture_reorder(shell, badge)?;
        if !receipt_matches(old, frame, &after)
            || !live(next)
            || !native_layout::badge_hits(badge, frame.slot)
            || (context
                && (!badge_under_cursor(badge)
                    || !trigger.current_buttons(mouse_buttons())
                    || GetWindowLongPtrW(badge, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT != 0))
            || EPOCH.load(Ordering::Acquire) != next
            || DIRTY_GEOMETRY.load(Ordering::Acquire)
            || LAST_FRAME.get() != Some(frame)
            || observe(shell, GetForegroundWindow())? != actual
        {
            return Err("foreground-interrupted");
        }
        publish(old, next, frame, after, actual)?;
        if EPOCH.load(Ordering::Acquire) != next
            || DIRTY_GEOMETRY.load(Ordering::Acquire)
            || LAST_FRAME.get() != Some(frame)
            || GetForegroundWindow() != fg
        {
            return Err("foreground-interrupted");
        }
        s.authorized = Some((next, frame.slot));
        if keep_surface {
            surface::finish_recheck(s.authorized);
        }
        trace(|| {
            format!(
                "foreground-rebound fg={:#x} pid={} epoch={next} passive=false",
                actual.hwnd, actual.pid
            )
        });
        if context {
            // No menu is opened here. Only the subsequent real UP at the
            // current verified anchor may consume this new context intent.
            let press = ContextPress {
                generation: next,
                frame,
                badge: badge as isize,
                foreground: actual,
            };
            CONTEXT_PRESS.set(Some(press));
            CONTEXT_FOCUS.set(Some(ContextFocus {
                press,
                deadline: Instant::now() + LIMIT,
            }));
            trace(|| format!("context-activation-rebound epoch={next} trigger={trigger:?}"));
        } else if surface::idle() && badge_under_cursor(badge) {
            PostMessageW(badge, WM_MOUSEMOVE, 0, 0);
        }
        Ok(())
    })
}

pub(super) unsafe fn handle(shell: HWND, sampled: HWND, event_hwnd: HWND) -> bool {
    let started = Instant::now();
    clear_context_press();
    if NATIVE_VISUAL_CHECK.replace(true) {
        return false;
    }
    let result = (|| -> Result<(), &'static str> {
        let first = classify(shell, sampled)?;
        let current = GetForegroundWindow();
        let observed = if current == sampled {
            first
        } else {
            classify(shell, current)?
        };
        if let Some(h) = HOLD.get() {
            if h.shell() != shell {
                return Err("hold-shell-changed");
            }
            let actual = h.candidate()?;
            return advance(h, actual, false);
        }
        let stage_seen = first.kind == Kind::Stage
            || observed.kind == Kind::Stage
            || staging_identity(shell, event_hwnd);
        let prior_switcher = if stage_seen {
            false
        } else {
            previous_switcher(shell)?
        };
        if stage_seen
            || first.kind == Kind::Switcher
            || observed.kind == Kind::Switcher
            || prior_switcher
        {
            begin(shell, observed, started)
        } else {
            ordinary(
                shell,
                observed,
                ContextTrigger::Foreground(event_hwnd as isize),
            )
        }
    })();
    NATIVE_VISUAL_CHECK.set(false);
    if let Err(why) = result {
        trace(|| format!("foreground-denied {why}"));
        false
    } else {
        true
    }
}

/// Keep a real, specifically attributed, disjoint source reorder in a focus
/// hold only with its existing full native order proof. No source event is
/// treated as a fresh semantic receipt, and order races here fail closed.
unsafe fn coalesce_order(shell: HWND, source: Option<(u32, u32)>) -> Result<(), &'static str> {
    let h = HOLD
        .get()
        .filter(|h| h.shell() == shell)
        .ok_or("hold-shell-changed")?;
    h.candidate()?;
    let now = native_layout::capture_reorder(shell, h.button())?;
    LAST_NATIVE_LAYOUT.with(|c| {
        let mut c = c.try_borrow_mut().map_err(|_| "hold-native-busy")?;
        let p = c
            .as_mut()
            .filter(|p| h.valid_receipt(p))
            .ok_or("hold-native-receipt")?;
        if let Some((pid, tid)) = source {
            p.layout
                .compatible_foreign_order(&now, pid, tid, h.frame.protected())?;
        } else if p.layout != now {
            return Err("hold-parent-order-changed");
        }
        p.layout = now;
        Ok(())
    })?;
    let actual = h.candidate()?;
    advance(h, actual, false)?;
    trace(|| {
        format!(
            "focus-source-coalesced source={source:?} epoch={}",
            h.generation
        )
    });
    Ok(())
}
pub(super) unsafe fn coalesce_source(shell: HWND, tid: u32) -> bool {
    if NATIVE_VISUAL_CHECK.replace(true) {
        return false;
    }
    let r = external_reorder::source_pid(tid)
        .ok_or("not-external")
        .and_then(|pid| coalesce_order(shell, Some((pid, tid))));
    NATIVE_VISUAL_CHECK.set(false);
    if let Err(why) = r {
        trace(|| format!("foreground-denied {why}"));
        false
    } else {
        true
    }
}
pub(super) unsafe fn coalesce_parent_order(shell: HWND) -> bool {
    if NATIVE_VISUAL_CHECK.replace(true) {
        return false;
    }
    let r = coalesce_order(shell, None);
    NATIVE_VISUAL_CHECK.set(false);
    if let Err(why) = r {
        trace(|| format!("foreground-denied {why}"));
        false
    } else {
        true
    }
}

/// A stable focus needs the full reciprocal native receipt and independent
/// live backing. If focus itself moves to another verified state during
/// checks, restore the hit-test style and defer within the same hold.
unsafe fn stable_proof(h: FocusHold) -> Result<Option<native_layout::Snapshot>, &'static str> {
    let target = h.observed;
    let shell = h.shell();
    let badge = h.button();
    if h.candidate()? != target {
        return Ok(None);
    }
    let before = native_layout::capture_reorder(shell, badge);
    let actual = h.candidate()?;
    match before {
        Ok(layout) if !receipt_matches(h.receipt, h.frame, &layout) => {
            return Err("foreground-native-change")
        }
        Err("native-order-race") if actual != target => return Ok(None),
        Err(reason) => return Err(reason),
        _ => (),
    }
    if actual != target {
        return Ok(None);
    }
    if !visual_mouse_mode(badge, true) {
        hide_uncertain_visual(badge);
        return Err("foreground-backing-style");
    }
    let backing = crate::placement::explorer_backing(shell, h.frame.protected());
    // Always restore before reclassifying. A benign focus change is not a
    // reason to leave a transparent or stale input surface behind.
    if !visual_mouse_mode(badge, false) {
        hide_uncertain_visual(badge);
        return Err("foreground-backing-style");
    }
    let observed = h.candidate()?;
    if observed != target {
        return Ok(None);
    }
    if backing != Some(h.frame.backing) {
        return Err("foreground-backing");
    }
    let after = native_layout::capture_reorder(shell, badge);
    let actual = h.candidate()?;
    let after = match after {
        Ok(layout) if receipt_matches(h.receipt, h.frame, &layout) => layout,
        Ok(_) => return Err("foreground-native-change"),
        Err("native-order-race") if actual != target => return Ok(None),
        Err(reason) => return Err(reason),
    };
    if actual != target {
        return Ok(None);
    }
    Ok(Some(after))
}
pub(super) unsafe fn timer() {
    let Some(h) = HOLD.get() else {
        return;
    };
    KillTimer(MAIN.load(Ordering::Acquire) as HWND, FOREGROUND_STAGE_TIMER);
    if Instant::now() >= h.deadline || NATIVE_VISUAL_CHECK.replace(true) {
        request_recheck();
        return;
    }
    let result = STATE.with(|state| -> Result<(), &'static str> {
        let mut state = state.try_borrow_mut().map_err(|_| "hold-busy")?;
        let s = state.as_mut().ok_or("hold-busy")?;
        if s.probing
            || s.exiting
            || s.pending.is_some()
            || s.authorized.is_some()
            || s.button != h.button()
        {
            return Err("hold-busy");
        }
        let actual = h.candidate()?;
        if actual != h.observed || !h.ready(Instant::now()) {
            return advance(h, actual, true);
        }
        let Some(layout) = stable_proof(h)? else {
            return retry_quiet(h, h.candidate()?);
        };
        let observed = observe(h.shell(), GetForegroundWindow())?;
        if observed != h.observed {
            return retry_quiet(h, h.candidate()?);
        }
        let may = || {
            h.may_publish(
                HOLD.get(),
                Instant::now(),
                EPOCH.load(Ordering::Acquire),
                DIRTY_GEOMETRY.load(Ordering::Acquire),
                observed,
            )
        };
        if !may() {
            return Err("hold-interrupted");
        }
        publish(h.receipt, h.generation, h.frame, layout, observed)?;
        if !may() || GetForegroundWindow() != observed.hwnd as HWND {
            return Err("hold-interrupted");
        }
        clear_hold("stage-end");
        s.authorized = Some((h.generation, h.frame.slot));
        let passive = observed.kind == Kind::Switcher;
        trace(|| {
            format!(
                "foreground-rebound fg={:#x} pid={} epoch={} passive={passive}",
                observed.hwnd, observed.pid, h.generation
            )
        });
        if !passive && surface::idle() && badge_under_cursor(s.button) {
            ARM.set(false);
            PostMessageW(s.button, WM_MOUSEMOVE, 0, 0);
        }
        Ok(())
    });
    NATIVE_VISUAL_CHECK.set(false);
    if let Err(why) = result {
        trace(|| format!("foreground-denied {why}"));
        request_recheck();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_real_invisible_zero_popup_shape_can_be_staging() {
        let zero = RECT::default();
        assert!(staging_shape(zero, WS_POPUP, false, false, Some(0)));
        let mut r = zero;
        r.right = 10;
        assert!(!staging_shape(r, WS_POPUP, false, false, Some(0)));
        r.right = -1;
        assert!(!staging_shape(r, WS_POPUP, false, false, Some(0)));
        assert!(!staging_shape(zero, WS_POPUP, true, false, Some(0)));
        assert!(!staging_shape(zero, WS_POPUP, false, false, None));
        assert!(!staging_shape(zero, WS_POPUP, false, false, Some(1)));
        assert!(!staging_shape(
            zero,
            WS_POPUP | WS_CHILD,
            false,
            false,
            Some(0)
        ));
    }
    #[test]
    fn covering_switcher_is_never_an_exception_without_exact_empty_stage() {
        assert_eq!(safe_kind(false, true, true), None);
        assert_eq!(safe_kind(false, true, false), None);
        assert_eq!(safe_kind(false, false, true), Some(Kind::Switcher));
        assert_eq!(safe_kind(true, true, false), Some(Kind::Stage));
    }
    #[test]
    fn only_secondary_shell_focus_with_exact_root_backing_can_rebind_context() {
        let frame = taskbar_frame::test_frame();
        let actual = Observed {
            hwnd: frame.geometry.shell,
            pid: 9,
            kind: Kind::Ordinary,
        };
        assert!(direct_context(
            frame,
            9,
            actual,
            ContextTrigger::Foreground(actual.hwnd),
            (false, true)
        ));
        for buttons in [(false, false), (true, false), (true, true)] {
            assert!(!direct_context(
                frame,
                9,
                actual,
                ContextTrigger::Foreground(actual.hwnd),
                buttons
            ));
        }
        assert!(!direct_context(
            frame,
            9,
            actual,
            ContextTrigger::Foreground(actual.hwnd + 1),
            (false, true)
        ));
        assert!(!direct_context(
            frame,
            10,
            actual,
            ContextTrigger::Foreground(actual.hwnd),
            (false, true)
        ));
        assert!(!direct_context(
            frame,
            9,
            Observed {
                kind: Kind::Switcher,
                ..actual
            },
            ContextTrigger::Foreground(actual.hwnd),
            (false, true)
        ));
        assert!(!direct_context(
            Frame {
                backing: [55; 9],
                ..frame
            },
            9,
            actual,
            ContextTrigger::Foreground(actual.hwnd),
            (false, true)
        ));
        assert_eq!(
            logical_mouse_keys(false),
            (VK_LBUTTON as i32, VK_RBUTTON as i32)
        );
        assert_eq!(
            logical_mouse_keys(true),
            (VK_RBUTTON as i32, VK_LBUTTON as i32)
        );
        let press = ContextPress {
            generation: 18,
            frame,
            badge: 99,
            foreground: actual,
        };
        assert!(
            press
                != ContextPress {
                    generation: 19,
                    ..press
                }
        );
        assert!(
            press
                != ContextPress {
                    foreground: Observed { hwnd: 44, ..actual },
                    ..press
                }
        );
        assert!(
            press
                != ContextPress {
                    badge: 100,
                    ..press
                }
        );
    }
    #[test]
    fn actual_context_message_rebinds_only_a_stale_shell_receipt_and_matching_release() {
        let frame = taskbar_frame::test_frame();
        let shell = Observed {
            hwnd: frame.geometry.shell,
            pid: 9,
            kind: Kind::Ordinary,
        };
        let ordinary = Observed {
            hwnd: 44,
            pid: 8,
            kind: Kind::Ordinary,
        };
        let now = ContextPress {
            generation: 18,
            frame,
            badge: 99,
            foreground: shell,
        };
        let old = ContextPress {
            foreground: ordinary,
            ..now
        };
        let current = context_receipt(now, Some((18, frame, shell.hwnd, shell.pid)));
        assert_eq!(current, ContextReceipt::Current);
        assert!(release_matches(now, now, current));
        assert!(!release_matches(old, now, current));
        let stale = context_receipt(now, Some((18, frame, ordinary.hwnd, ordinary.pid)));
        assert_eq!(
            stale,
            ContextReceipt::Rebind {
                prior: ordinary.hwnd,
                pid: ordinary.pid
            }
        );
        assert!(release_matches(old, now, stale));
        assert!(release_matches(now, now, stale));
        assert!(!release_matches(
            ContextPress {
                generation: 17,
                ..old
            },
            now,
            stale
        ));
        assert!(!release_matches(
            ContextPress { badge: 98, ..old },
            now,
            stale
        ));
        assert!(!release_matches(
            ContextPress {
                foreground: Observed {
                    hwnd: 55,
                    ..ordinary
                },
                ..old
            },
            now,
            stale
        ));
        assert!(!release_matches(old, now, ContextReceipt::Missing));
        assert_eq!(context_receipt(now, None), ContextReceipt::Missing);
        assert_eq!(
            context_receipt(now, Some((19, frame, ordinary.hwnd, ordinary.pid))),
            ContextReceipt::Missing
        );
        assert!(direct_context(
            frame,
            9,
            shell,
            ContextTrigger::ButtonDown,
            (false, true)
        ));
        assert!(!direct_context(
            frame,
            9,
            shell,
            ContextTrigger::ButtonDown,
            (false, false)
        ));
        assert!(direct_context(
            frame,
            9,
            shell,
            ContextTrigger::ButtonUp,
            (false, false)
        ));
        assert!(!direct_context(
            frame,
            9,
            shell,
            ContextTrigger::ButtonUp,
            (false, true)
        ));
        assert!(!direct_context(
            frame,
            9,
            ordinary,
            ContextTrigger::ButtonDown,
            (false, true)
        ));
    }
    #[test]
    fn context_focus_marker_only_accepts_current_explorer_client_self_before_original_deadline() {
        let t = Instant::now();
        let frame = taskbar_frame::test_frame();
        let press = ContextPress {
            generation: 18,
            frame,
            badge: 99,
            foreground: Observed {
                hwnd: frame.geometry.shell,
                pid: 9,
                kind: Kind::Ordinary,
            },
        };
        let marker = ContextFocus {
            press,
            deadline: t + LIMIT,
        };
        assert!(marker.matches(press, 9, OBJID_CLIENT, 0, t));
        assert!(marker.matches(press, 9, OBJID_CLIENT, 0, t + Duration::from_millis(249)));
        assert!(!marker.matches(press, 9, OBJID_CLIENT, 0, t + LIMIT));
        assert!(!marker.matches(press, 8, OBJID_CLIENT, 0, t));
        assert!(!marker.matches(press, 9, OBJID_CLIENT, 1, t));
        assert!(!marker.matches(press, 9, OBJID_WINDOW, 0, t));
        assert!(!marker.matches(
            ContextPress {
                generation: 19,
                ..press
            },
            9,
            OBJID_CLIENT,
            0,
            t
        ));
        assert!(!marker.matches(ContextPress { badge: 98, ..press }, 9, OBJID_CLIENT, 0, t));
        assert!(!marker.matches(
            ContextPress {
                frame: Frame {
                    slot: (1, 1, 40, 40),
                    ..frame
                },
                ..press
            },
            9,
            OBJID_CLIENT,
            0,
            t
        ));
        assert!(!marker.matches(
            ContextPress {
                foreground: Observed {
                    hwnd: 44,
                    ..press.foreground
                },
                ..press
            },
            9,
            OBJID_CLIENT,
            0,
            t
        ));
    }
    #[test]
    fn staged_switches_never_extend_deadline_or_publish_early_stale_receipt() {
        let t = Instant::now();
        let frame = taskbar_frame::test_frame();
        let stage = Observed {
            hwnd: 10,
            pid: 3,
            kind: Kind::Stage,
        };
        let second = Observed { hwnd: 11, ..stage };
        let ordinary = Observed {
            hwnd: 12,
            pid: 4,
            kind: Kind::Ordinary,
        };
        let first = FocusHold::new(8, frame, 99, stage, t);
        let h = first
            .record(second, t + Duration::from_millis(146))
            .unwrap();
        assert_eq!(h.deadline, first.deadline);
        assert_eq!(h.due(), first.deadline);
        assert!(!h.ready(t + Duration::from_millis(147)));
        let h = h.record(ordinary, t + Duration::from_millis(150)).unwrap();
        assert_eq!(h.deadline, t + FOCUS_LIMIT);
        assert_eq!(h.due(), t + Duration::from_millis(170));
        assert!(!h.may_publish(Some(h), t + Duration::from_millis(169), 8, false, ordinary));
        assert!(h.may_publish(Some(h), t + Duration::from_millis(170), 8, false, ordinary));
        assert!(!h.may_publish(
            Some(first),
            t + Duration::from_millis(171),
            8,
            false,
            ordinary
        ));
        assert!(!h.may_publish(None, t + Duration::from_millis(171), 8, false, ordinary));
        assert!(!h.may_publish(Some(h), t + Duration::from_millis(171), 9, false, ordinary));
        assert!(!h.may_publish(Some(h), t + Duration::from_millis(171), 8, true, ordinary));
        assert!(!h.may_publish(Some(h), t + Duration::from_millis(171), 8, false, stage));
        assert!(!h.may_publish(Some(h), t + FOCUS_LIMIT, 8, false, ordinary));
        assert!(h.record(second, t + FOCUS_LIMIT).is_none());
        // Independently measured ~453 ms exact empty staging: still passive,
        // then allow only a verified stable ordinary observation within 600.
        let delayed = first
            .record(second, t + Duration::from_millis(430))
            .unwrap();
        assert!(!delayed.ready(t + Duration::from_millis(453)));
        let recovered = delayed
            .record(ordinary, t + Duration::from_millis(453))
            .unwrap();
        assert_eq!(recovered.deadline, first.deadline);
        assert!(!recovered.ready(t + Duration::from_millis(472)));
        assert!(recovered.ready(t + Duration::from_millis(473)));
        assert!(!recovered.ready(t + FOCUS_LIMIT));
    }
}
