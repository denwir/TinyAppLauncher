//! An overlay is never a child of Explorer. Incomplete/changed shell evidence means no button.
use crate::native::w;
use applauncher::{verified_slot_near_tray, Rect};
use std::ptr::{null, null_mut};
use windows::{
    core::Interface,
    Win32::{
        System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
        UI::Accessibility::*,
    },
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{
        Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS},
        Gdi::*,
    },
    System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED},
    UI::{HiDpi::*, Shell::*, WindowsAndMessaging::*},
};
fn r(a: RECT) -> Rect {
    Rect {
        left: a.left,
        top: a.top,
        right: a.right,
        bottom: a.bottom,
    }
}
fn ur(a: windows::Win32::Foundation::RECT) -> Rect {
    Rect {
        left: a.left,
        top: a.top,
        right: a.right,
        bottom: a.bottom,
    }
}
unsafe fn winrect(h: HWND) -> Option<Rect> {
    let mut a = RECT::default();
    (GetWindowRect(h, &mut a) != 0).then(|| r(a))
}
unsafe fn pid(h: HWND) -> u32 {
    let mut p = 0;
    GetWindowThreadProcessId(h, &mut p);
    p
}
/// A foreground window entirely above the work-area boundary cannot obstruct
/// the badge. Extended frame bounds exclude the usual invisible resize border.
pub(crate) unsafe fn foreground_covers_panel(hwnd: HWND, shell: HWND) -> bool {
    if hwnd.is_null() || IsWindow(shell) == 0 {
        return true;
    }
    if hwnd == shell || hwnd == GetShellWindow() {
        return false;
    }
    let Some(panel) = winrect(shell) else {
        return true;
    };
    let mut bounds = RECT::default();
    let rect = if DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS as u32,
        (&mut bounds as *mut RECT).cast(),
        size_of::<RECT>() as u32,
    ) >= 0
    {
        Some(r(bounds))
    } else {
        winrect(hwnd)
    };
    // Empty/error is not evidence that the window cannot cover the taskbar.
    rect.is_none_or(|visible| !visible.valid() || visible.intersects(panel))
}
type Slot = (i32, i32, i32, i32);
pub fn probe() -> Result<Slot, &'static str> {
    unsafe {
        if CoInitializeEx(null(), COINIT_MULTITHREADED as u32) < 0 {
            return Err("com");
        }
        let mut reason = "shell";
        let result = inspect(&mut reason);
        CoUninitialize();
        result
            .map(|b| (b.left, b.top, b.right - b.left, b.bottom - b.top))
            .ok_or(reason)
    }
}
struct Node {
    el: IUIAutomationElement,
    b: Rect,
    t: UIA_CONTROLTYPE_ID,
    class: String,
    structural: bool,
    repeater: bool,
    task_button: bool,
}
fn neutral(t: UIA_CONTROLTYPE_ID) -> bool {
    [
        UIA_PaneControlTypeId,
        UIA_GroupControlTypeId,
        UIA_CustomControlTypeId,
        UIA_WindowControlTypeId,
        UIA_ToolBarControlTypeId,
    ]
    .contains(&t)
}
unsafe fn inspect(reason: &mut &'static str) -> Option<Rect> {
    let shell = FindWindowW(w("Shell_TrayWnd").as_ptr(), null());
    let explorer_pid = pid(shell);
    if shell.is_null()
        || explorer_pid == 0
        || explorer_pid != pid(GetShellWindow())
        || IsWindowVisible(shell) == 0
    {
        return None;
    }
    let panel = winrect(shell)?;
    let mut ab: APPBARDATA = std::mem::zeroed();
    ab.cbSize = size_of::<APPBARDATA>() as u32;
    *reason = "appbar";
    if SHAppBarMessage(ABM_GETSTATE, &mut ab) & 1 != 0
        || SHAppBarMessage(ABM_GETTASKBARPOS, &mut ab) == 0
        || ab.uEdge != ABE_BOTTOM
        || r(ab.rc) != panel
    {
        return None;
    }
    *reason = "monitor";
    let monitor = MonitorFromWindow(shell, MONITOR_DEFAULTTONULL);
    if monitor.is_null() {
        return None;
    }
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(monitor, &mut mi) == 0 {
        return None;
    }
    let screen = r(mi.rcMonitor);
    if panel.left != screen.left
        || panel.right != screen.right
        || panel.bottom != screen.bottom
        || panel.top != mi.rcWork.bottom
    {
        return None;
    }
    *reason = "foreground";
    let fg = GetForegroundWindow();
    if fg.is_null() {
        return None;
    }
    if fg != GetShellWindow() && fg != shell && winrect(fg)?.contains(screen) {
        return None;
    }
    *reason = "tray";
    let tray_hwnd = FindWindowExW(shell, null_mut(), w("TrayNotifyWnd").as_ptr(), null());
    if tray_hwnd.is_null() || IsWindowVisible(tray_hwnd) == 0 || pid(tray_hwnd) != explorer_pid {
        return None;
    }
    let tray = winrect(tray_hwnd)?;
    *reason = "automation-unavailable";
    let ui: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
    let u2 = ui.cast::<IUIAutomation2>().ok()?;
    u2.SetConnectionTimeout(400).ok()?;
    u2.SetTransactionTimeout(500).ok()?;
    let root = ui
        .ElementFromHandle(windows::Win32::Foundation::HWND(shell))
        .ok()?;
    let cache = ui.CreateCacheRequest().ok()?;
    cache.SetTreeFilter(&ui.RawViewCondition().ok()?).ok()?;
    for p in [
        UIA_ControlTypePropertyId,
        UIA_ClassNamePropertyId,
        UIA_NativeWindowHandlePropertyId,
        UIA_AutomationIdPropertyId,
        UIA_IsKeyboardFocusablePropertyId,
        UIA_ProcessIdPropertyId,
        UIA_BoundingRectanglePropertyId,
        UIA_IsOffscreenPropertyId,
    ] {
        cache.AddProperty(p).ok()?;
    }
    let all = root
        .FindAllBuildCache(
            TreeScope_Descendants,
            &ui.CreateTrueCondition().ok()?,
            &cache,
        )
        .ok()?;
    *reason = "automation-tree";
    let count = all.Length().ok()?;
    if !(1..=768).contains(&count) {
        return None;
    }
    let mut nodes = Vec::new();
    let mut buttons = Vec::new();
    let mut occupied = Vec::new();
    for i in 0..count {
        let el = all.GetElement(i).ok()?;
        if el.CachedIsOffscreen().ok()?.as_bool() {
            continue;
        }
        let b = ur(el.CachedBoundingRectangle().ok()?);
        let t = el.CachedControlType().ok()?;
        if !b.valid() {
            if neutral(t) {
                continue;
            }
            *reason = "unknown-element-bounds";
            return None;
        }
        let class = el.CachedClassName().ok()?.to_string();
        let owner = el.CachedProcessId().ok()?;
        let task_button = owner == explorer_pid as i32
            && t == UIA_ButtonControlTypeId
            && (class.ends_with("TaskListButtonAutomationPeer")
                || class == "TaskListButton"
                || class == "Taskbar.TaskListButton"
                || class == "Taskbar.TaskListLabeledButton")
            && b.intersects(panel);
        if task_button {
            if !panel.contains(b) {
                return None;
            }
            buttons.push(b);
        }
        // Only the two inert full-panel panes observed for modern Explorer. Read their
        // properties from one cached snapshot, not from stale live child proxies.
        let structural = owner == explorer_pid as i32
            && t == UIA_PaneControlTypeId
            && b == panel
            && match class.as_str() {
                "Windows.UI.Input.InputSite.WindowClass" => {
                    el.CachedAutomationId().ok()?.is_empty()
                }
                "Taskbar.TaskbarFrameAutomationPeer" => {
                    el.CachedAutomationId().ok()? == "TaskbarFrame"
                }
                _ => false,
            }
            && !el.CachedIsKeyboardFocusable().ok()?.as_bool();
        let repeater = owner == explorer_pid as i32
            && t == UIA_GroupControlTypeId
            && class.is_empty()
            && panel.contains(b)
            && b.top == panel.top
            && b.bottom == panel.bottom
            && b.right == panel.right
            && b.contains(tray)
            && el.CachedAutomationId().ok()? == "TaskbarFrameRepeater"
            && el.CachedNativeWindowHandle().ok()?.0.is_null()
            && !el.CachedIsKeyboardFocusable().ok()?.as_bool();
        if !neutral(t) || owner != explorer_pid as i32 {
            occupied.push(b);
        }
        nodes.push(Node {
            el,
            b,
            t,
            class,
            structural,
            repeater,
            task_button,
        });
    }
    *reason = "task-buttons";
    let last = *buttons.iter().max_by_key(|r| r.right)?;
    let dpi = GetDpiForWindow(shell) as i32;
    if !(72..=480).contains(&dpi) {
        return None;
    }
    let sz = (34 * dpi + 48) / 96;
    let pad = (6 * dpi + 48) / 96;
    *reason = "no-gap";
    // Start next to the notification area (outside it), not in the strip immediately
    // adjacent to the task list: adjacent tools may already occupy that strip.
    let slot = verified_slot_near_tray(panel, last, tray, &occupied, sz, pad)?;
    let padded = Rect {
        left: slot.left - pad,
        right: slot.right + pad,
        ..slot
    };
    let xs = [
        padded.left,
        (padded.left + padded.right) / 2,
        padded.right - 1,
    ];
    let ys = [slot.top, (slot.top + slot.bottom) / 2, slot.bottom - 1];
    let mut root_backed = false;
    let mut backing = None;
    for x in xs {
        for y in ys {
            *reason = "native-hit";
            let h = WindowFromPoint(POINT { x, y });
            if h.is_null() || GetAncestor(h, GA_ROOT) != shell {
                return None;
            }
            *reason = "automation-hit";
            let e = ui
                .ElementFromPoint(windows::Win32::Foundation::POINT { x, y })
                .ok()?;
            if e.CurrentProcessId().ok()? != explorer_pid as i32
                || !neutral(e.CurrentControlType().ok()?)
                || e.CurrentIsKeyboardFocusable().ok()?.as_bool()
            {
                return None;
            }
            *reason = "unknown-backing";
            let cl = e.CurrentClassName().ok()?.to_string();
            let id = e.CurrentAutomationId().ok()?.to_string();
            let shell_back = h == shell
                && cl == "Shell_TrayWnd"
                && ui.CompareElements(&root, &e).ok()?.as_bool()
                && ur(e.CurrentBoundingRectangle().ok()?) == panel;
            if !shell_back
                && !matches!(
                    cl.as_str(),
                    "Taskbar.TaskbarFrame"
                        | "TaskbarFrame"
                        | "Taskbar.TaskbarFrameAutomationPeer"
                        | "Taskbar.TaskbarBackground"
                )
                && id != "TaskbarFrame"
            {
                return None;
            }
            if !ur(e.CurrentBoundingRectangle().ok()?).contains(padded) {
                return None;
            }
            if let Some(first) = &backing {
                if !ui.CompareElements(first, &e).ok()?.as_bool() {
                    return None;
                }
            } else {
                root_backed = shell_back;
                backing = Some(e)
            }
        }
    }
    *reason = "backing-ancestry";
    let mut ancestry = vec![backing?];
    let walker = ui.RawViewWalker().ok()?;
    for _ in 0..32 {
        let cur = ancestry.last()?;
        if ui.CompareElements(cur, &root).ok()?.as_bool() {
            break;
        }
        ancestry.push(walker.GetParentElement(cur).ok()?);
    }
    if !ui.CompareElements(ancestry.last()?, &root).ok()?.as_bool() {
        return None;
    }
    // Unknown children, including non-interactive text and unrelated containers, disqualify the slot.
    for n in nodes.iter().filter(|n| n.b.intersects(padded)) {
        *reason = "overlap-control";
        if !neutral(n.t) {
            return None;
        }
        // Every hit must independently prove the same exact Explorer root. Then the
        // two identified pane wrappers can coexist with that backing; children and
        // unrelated windows still cannot overlap it.
        if root_backed && n.structural {
            continue;
        }
        if n.repeater && buttons.iter().all(|b| n.b.contains(*b)) {
            // Bounds and type do not prove a group is merely a wrapper. Confirm this exact
            // provider element is an ancestor of an actual pinned/running task button.
            // Every non-wrapper descendant still goes through the normal rejection checks.
            *reason = "overlap-group-parent";
            let known = nodes
                .iter()
                .find(|task| task.task_button && task.b == last)?;
            let mut current = known.el.clone();
            for _ in 0..32 {
                if ui.CompareElements(&root, &current).ok()?.as_bool() {
                    return None;
                }
                current = walker.GetParentElement(&current).ok()?;
                if ui.CompareElements(&n.el, &current).ok()?.as_bool() {
                    break;
                }
            }
            if !ui.CompareElements(&n.el, &current).ok()?.as_bool() {
                return None;
            }
            *reason = "overlap-group-host";
            let parent = walker.GetParentElement(&current).ok()?;
            if parent.CurrentClassName().ok()? != "Taskbar.TaskbarFrameAutomationPeer"
                || parent.CurrentAutomationId().ok()? != "TaskbarFrame"
                || parent.CurrentProcessId().ok()? != explorer_pid as i32
                || parent.CurrentControlType().ok()? != UIA_PaneControlTypeId
                || parent.CurrentIsKeyboardFocusable().ok()?.as_bool()
                || ur(parent.CurrentBoundingRectangle().ok()?) != panel
            {
                return None;
            }
            if !root_backed {
                // In Explorer's frame-backed mode, the trusted hit-test ancestry must
                // contain the exact same frame owning this repeater, not merely a
                // separate node that happens to have the same class/ID/bounds.
                *reason = "overlap-group-backing";
                let mut same_frame = false;
                for hit_ancestor in &ancestry {
                    if ui.CompareElements(hit_ancestor, &parent).ok()?.as_bool() {
                        same_frame = true;
                        break;
                    }
                }
                if !same_frame {
                    return None;
                }
            }
            continue;
        }
        let mut ancestor = false;
        for a in &ancestry {
            *reason = "overlap-compare";
            if ui.CompareElements(a, &n.el).ok()?.as_bool() {
                ancestor = true;
                break;
            }
        }
        if !ancestor {
            *reason = match n.class.as_str() {
                "Windows.UI.Input.InputSite.WindowClass" => "overlap-input-pane",
                "Taskbar.TaskbarFrameAutomationPeer" => "overlap-frame-pane",
                "Windows.UI.Composition.DesktopWindowContentBridge" => "overlap-bridge",
                "" if n.t == UIA_GroupControlTypeId => "overlap-group-shape",
                _ => "overlap-unknown",
            };
            return None;
        }
    }
    *reason = "changed";
    if foreground_covers_panel(GetForegroundWindow(), shell)
        || winrect(shell)? != panel
        || winrect(tray_hwnd)? != tray
    {
        return None;
    }
    Some(slot)
}
