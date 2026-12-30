//! An overlay is never a child of Explorer. Incomplete/changed shell evidence means no button.
use crate::native::w;
use applauncher::{verified_widget_slot, Rect, WidgetPlacement};
use std::{
    collections::HashSet,
    ptr::{null, null_mut},
};
use windows::{
    core::{Interface, BSTR},
    Win32::{
        System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
        UI::Accessibility::*,
    },
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{
        Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS},
        Gdi::*,
    },
    System::{
        Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED},
        Threading::GetCurrentProcessId,
    },
    UI::{HiDpi::*, Shell::*, WindowsAndMessaging::*},
};
fn decode_uia_string(value: BSTR) -> Option<String> {
    // Malformed UTF-16 is unknown Explorer evidence, not a class or ID.
    String::try_from(value).ok()
}

pub(crate) fn r(a: RECT) -> Rect {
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
pub(crate) unsafe fn pid(h: HWND) -> u32 {
    let mut p = 0;
    GetWindowThreadProcessId(h, &mut p);
    p
}
pub(crate) unsafe fn window_bounds(hwnd: HWND) -> Option<Rect> {
    winrect(hwnd).filter(|b| b.valid())
}

unsafe fn popup_passes_mouse(hwnd: HWND) -> bool {
    let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    if style & WS_EX_LAYERED == 0 {
        return false;
    }
    if style & WS_EX_TRANSPARENT != 0 {
        return true;
    }
    let mut alpha = u8::MAX;
    let mut flags = 0;
    GetLayeredWindowAttributes(hwnd, null_mut(), &mut alpha, &mut flags) != 0
        && flags & LWA_ALPHA != 0
        && alpha == 0
}

unsafe fn popup_bounds(hwnd: HWND, shell: HWND, panel: Rect, owner_pid: u32) -> Option<Rect> {
    if hwnd == GetShellWindow()
        || hwnd == GetDesktopWindow()
        || pid(hwnd) == owner_pid
        || IsWindowVisible(hwnd) == 0
        || IsIconic(hwnd) != 0
        || GetAncestor(hwnd, GA_ROOT) != hwnd
    {
        return None;
    }
    let b = frame_bounds(hwnd).filter(|b| b.valid() && b.intersects(panel))?;
    // Click-through layers can span the whole screen. Explorer still has to
    // own every sampled point, and the UIA proof still checks the candidate.
    if popup_passes_mouse(hwnd) {
        return None;
    }
    let mut cloaked = 0u32;
    if DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED as u32,
        (&mut cloaked as *mut u32).cast(),
        size_of::<u32>() as u32,
    ) >= 0
        && cloaked != 0
    {
        return None;
    }
    if pid(hwnd) == pid(shell) {
        let mut class = [0; 32];
        let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) as usize;
        if class[..len].iter().copied().eq("WorkerW".encode_utf16()) {
            return None;
        }
    }
    Some(b)
}

unsafe fn windows_above(shell: HWND) -> Option<HashSet<isize>> {
    if IsWindow(shell) == 0 {
        return None;
    }
    let mut above = HashSet::new();
    let mut current = shell;
    // Bound the walk. Z order can change while another process is enumerating it.
    for _ in 0..512 {
        current = GetWindow(current, GW_HWNDPREV);
        if current.is_null() {
            return Some(above);
        }
        if current == shell || !above.insert(current as isize) {
            return None;
        }
    }
    None
}

pub(crate) unsafe fn foreign_taskbar_child(hwnd: HWND, shell: HWND) -> bool {
    hwnd != shell && GetAncestor(hwnd, GA_ROOT) == shell && pid(hwnd) != pid(shell)
}

unsafe fn foreign_child_bounds(hwnd: HWND, shell: HWND, panel: Rect) -> Option<Rect> {
    if IsWindowVisible(hwnd) == 0 || !foreign_taskbar_child(hwnd, shell) {
        return None;
    }
    window_bounds(hwnd).filter(|b| b.intersects(panel))
}

pub(crate) unsafe fn overlay_bounds(hwnd: HWND, shell: HWND, panel: Rect) -> Option<Rect> {
    if foreign_taskbar_child(hwnd, shell) {
        return foreign_child_bounds(hwnd, shell, panel);
    }
    let bounds = popup_bounds(hwnd, shell, panel, GetCurrentProcessId())?;
    windows_above(shell)
        .is_none_or(|above| above.contains(&(hwnd as isize)))
        .then_some(bounds)
}

pub(crate) unsafe fn panel_overlays(shell: HWND, panel: Rect) -> Option<Vec<(isize, Rect)>> {
    panel_overlays_for(shell, panel, GetCurrentProcessId())
}

unsafe fn panel_overlays_for(
    shell: HWND,
    panel: Rect,
    owner_pid: u32,
) -> Option<Vec<(isize, Rect)>> {
    struct Scan {
        shell: HWND,
        panel: Rect,
        found: Vec<(isize, Rect)>,
    }
    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> windows_sys::core::BOOL {
        let scan = &mut *(data as *mut Scan);
        if let Some(b) = foreign_child_bounds(hwnd, scan.shell, scan.panel) {
            scan.found.push((hwnd as isize, b));
        }
        1
    }
    let mut scan = Scan {
        shell,
        panel,
        found: windows_above(shell)?
            .into_iter()
            .filter_map(|h| {
                popup_bounds(h as HWND, shell, panel, owner_pid).map(|bounds| (h, bounds))
            })
            .collect(),
    };
    EnumChildWindows(shell, Some(visit), (&mut scan as *mut Scan) as LPARAM);
    (IsWindow(shell) != 0).then_some(scan.found)
}
// Extended frame bounds exclude the usual invisible resize border.
unsafe fn frame_bounds(hwnd: HWND) -> Option<Rect> {
    let mut bounds = RECT::default();
    if DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS as u32,
        (&mut bounds as *mut RECT).cast(),
        size_of::<RECT>() as u32,
    ) >= 0
    {
        Some(r(bounds))
    } else {
        winrect(hwnd)
    }
}

pub(crate) unsafe fn foreground_blocks_taskbar(hwnd: HWND, shell: HWND) -> bool {
    if hwnd.is_null() || IsWindow(shell) == 0 {
        return true;
    }
    if GetAncestor(hwnd, GA_ROOT) == shell || hwnd == GetShellWindow() {
        return false;
    }
    let monitor = MonitorFromWindow(shell, MONITOR_DEFAULTTONULL);
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if monitor.is_null() || GetMonitorInfoW(monitor, &mut info) == 0 {
        return true;
    }
    // Reserve panel-wide blocking for fullscreen. Ordinary overlap is checked
    // against candidate slots, so a safe adjacent space remains available.
    winrect(hwnd).is_none_or(|bounds| !bounds.valid() || bounds.contains(r(info.rcMonitor)))
}
pub(crate) type Slot = (i32, i32, i32, i32);
pub(crate) type Proof = Result<(Slot, i32), &'static str>;
pub(crate) const FOREGROUND_TRANSITION: &str = "foreground-transition";
pub(crate) fn slot_padding(dpi: i32) -> i32 {
    (6 * dpi + 48) / 96
}

pub(crate) fn probe_for(placement: WidgetPlacement, owner_pid: u32) -> Proof {
    unsafe {
        if CoInitializeEx(null(), COINIT_MULTITHREADED as u32) < 0 {
            return Err("com");
        }
        let mut reason = "shell";
        let result = inspect(placement, &mut reason, owner_pid);
        CoUninitialize();
        result
            .map(|(b, dpi)| ((b.left, b.top, b.right - b.left, b.bottom - b.top), dpi))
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
fn protected_slot(slot: Rect, padding: i32) -> Rect {
    Rect {
        left: slot.left - padding,
        right: slot.right + padding,
        ..slot
    }
}

fn sample_points(rect: Rect) -> [POINT; 9] {
    let xs = [
        rect.left,
        rect.left + (rect.right - rect.left) / 2,
        rect.right - 1,
    ];
    let ys = [
        rect.top,
        rect.top + (rect.bottom - rect.top) / 2,
        rect.bottom - 1,
    ];
    std::array::from_fn(|i| POINT {
        x: xs[i / 3],
        y: ys[i % 3],
    })
}

/// A visual-only restack must still see the same Explorer windows at all
/// nine points as the last unobstructed scan. This is not a UIA input proof.
pub(crate) unsafe fn explorer_backing(shell: HWND, protected: Rect) -> Option<[isize; 9]> {
    let explorer = pid(shell);
    let mut hits = [0; 9];
    for (i, pt) in sample_points(protected).into_iter().enumerate() {
        let h = WindowFromPoint(pt);
        if h.is_null() || explorer == 0 || GetAncestor(h, GA_ROOT) != shell || pid(h) != explorer {
            return None;
        }
        hits[i] = h as isize;
    }
    Some(hits)
}

unsafe fn native_slot(
    shell: HWND,
    panel: Rect,
    group: Rect,
    tray: Rect,
    (size, padding): (i32, i32),
    occupied: &mut Vec<Rect>,
    placement: WidgetPlacement,
) -> Result<Rect, &'static str> {
    let mut reason = "no-gap";
    for _ in 0..8 {
        let slot = verified_widget_slot(panel, group, tray, occupied, size, padding, placement)
            .ok_or(reason)?;
        let protected = protected_slot(slot, padding);
        let hit = sample_points(protected).into_iter().find_map(|p| {
            let h = WindowFromPoint(p);
            (h.is_null() || GetAncestor(h, GA_ROOT) != shell).then_some((h, p))
        });
        let Some((h, p)) = hit else {
            return Ok(slot);
        };
        reason = "native-hit";
        // A window can receive input in an invisible resize border beyond its
        // DWM frame. Treat the observed input bounds as an obstruction.
        let bounds = window_bounds(h).ok_or(reason)?;
        if !(bounds.left <= p.x && p.x < bounds.right && bounds.top <= p.y && p.y < bounds.bottom) {
            return Err(reason);
        }
        occupied.push(bounds);
    }
    Err(reason)
}

fn prefer_large_slot(
    size: i32,
    compact: i32,
    mut find: impl FnMut(i32) -> Result<Rect, &'static str>,
) -> Result<Rect, &'static str> {
    // Narrow gaps and resize borders can leave room only for the compact square.
    find(size).or_else(|why| {
        if size > compact {
            find(compact)
        } else {
            Err(why)
        }
    })
}

pub(crate) unsafe fn taskbar_monitor(shell: HWND) -> Option<MONITORINFO> {
    let monitor = MonitorFromWindow(shell, MONITOR_DEFAULTTONULL);
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    (!monitor.is_null() && GetMonitorInfoW(monitor, &mut info) != 0).then_some(info)
}

fn reserves_bottom_strip(panel: Rect, monitor: &MONITORINFO) -> bool {
    let screen = r(monitor.rcMonitor);
    let work = r(monitor.rcWork);
    monitor.dwFlags & MONITORINFOF_PRIMARY != 0
        && panel.valid()
        && work.valid()
        && work.left == screen.left
        && work.right == screen.right
        && work.top == screen.top
        && panel
            == (Rect {
                top: work.bottom,
                ..screen
            })
}

unsafe fn inspect(
    placement: WidgetPlacement,
    reason: &mut &'static str,
    owner_pid: u32,
) -> Option<(Rect, i32)> {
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
    let mut ab = APPBARDATA {
        hWnd: shell,
        cbSize: size_of::<APPBARDATA>() as u32,
        ..Default::default()
    };
    *reason = "appbar-auto-hide";
    if SHAppBarMessage(ABM_GETSTATE, &mut ab) & ABS_AUTOHIDE as usize != 0 {
        return None;
    }
    let mut position = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        ..Default::default()
    };
    let position_unavailable = SHAppBarMessage(ABM_GETTASKBARPOS, &mut position) == 0;
    if !position_unavailable {
        *reason = "appbar-other-edge";
        if position.uEdge != ABE_BOTTOM {
            return None;
        }
        *reason = "appbar-geometry-mismatch";
        if r(position.rc) != panel {
            return None;
        }
    }
    *reason = "monitor";
    let mi = taskbar_monitor(shell)?;
    let screen = r(mi.rcMonitor);
    if mi.dwFlags & MONITORINFOF_PRIMARY == 0
        || panel.left != screen.left
        || panel.right != screen.right
        || panel.bottom != screen.bottom
        || panel.top != mi.rcWork.bottom
    {
        return None;
    }
    // Explorer can expose its HWND and reserved work area when the AppBar
    // query fails. Auto-hide leaves the work area extending to the bottom.
    *reason = "appbar-position-unverified";
    if position_unavailable && !reserves_bottom_strip(panel, &mi) {
        return None;
    }
    let foreground = GetForegroundWindow();
    *reason = FOREGROUND_TRANSITION;
    if foreground.is_null() {
        return None;
    }
    *reason = "foreground";
    if foreground_blocks_taskbar(foreground, shell) {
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
    let walker = ui.RawViewWalker().ok()?;
    *reason = "native-windows";
    let mut occupied: Vec<_> = panel_overlays_for(shell, panel, owner_pid)?
        .into_iter()
        .map(|(_, b)| b)
        .collect();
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
        let class = decode_uia_string(el.CachedClassName().ok()?)?;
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
        // Known inert full-panel panes. A composition bridge must belong to
        // this exact Explorer window in both the native and raw UIA trees.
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
                "Windows.UI.Composition.DesktopWindowContentBridge" => {
                    let hwnd = el.CachedNativeWindowHandle().ok()?.0;
                    hwnd != shell
                        && GetAncestor(hwnd, GA_ROOT) == shell
                        && el.CachedAutomationId().ok()?.is_empty()
                        && ui
                            .CompareElements(&walker.GetParentElement(&el).ok()?, &root)
                            .ok()?
                            .as_bool()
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
    let group = Rect {
        left: buttons.iter().map(|r| r.left).min()?,
        top: buttons.iter().map(|r| r.top).min()?,
        bottom: buttons.iter().map(|r| r.bottom).max()?,
        ..last
    };
    let dpi = GetDpiForWindow(shell) as i32;
    if !(72..=480).contains(&dpi) {
        return None;
    }
    let compact = (34 * dpi + 48) / 96;
    let inset_y = (4 * dpi + 48) / 96;
    let size = (panel.bottom - panel.top - 2 * inset_y).clamp(compact, 256);
    let pad = slot_padding(dpi);
    let slot = match prefer_large_slot(size, compact, |size| {
        native_slot(
            shell,
            panel,
            group,
            tray,
            (size, pad),
            &mut occupied,
            placement,
        )
    }) {
        Ok(slot) => slot,
        Err(why) => {
            *reason = why;
            return None;
        }
    };
    let padded = protected_slot(slot, pad);
    let mut root_backed = false;
    let mut backing = None;
    for POINT { x, y } in sample_points(padded) {
        *reason = "native-hit";
        let h = WindowFromPoint(POINT { x, y });
        if h.is_null() || GetAncestor(h, GA_ROOT) != shell {
            return None;
        }
        *reason = "automation-hit";
        let desktop = ui.ElementFromPoint(windows::Win32::Foundation::POINT { x, y });
        let e = match desktop {
            Ok(element) if element.CurrentProcessId().ok() == Some(explorer_pid as i32) => element,
            // Desktop UIA can see an invisible window above the taskbar.
            // A direct hit on the specific Shell HWND allows us to use its
            // own provider. The full raw subtree is still checked below.
            _ if h == shell => root.clone(),
            _ => return None,
        };
        if e.CurrentProcessId().ok()? != explorer_pid as i32
            || !neutral(e.CurrentControlType().ok()?)
        {
            return None;
        }
        *reason = "unknown-backing";
        let cl = decode_uia_string(e.CurrentClassName().ok()?)?;
        let id = decode_uia_string(e.CurrentAutomationId().ok()?)?;
        let shell_back = h == shell
            && cl == "Shell_TrayWnd"
            && ui.CompareElements(&root, &e).ok()?.as_bool()
            && ur(e.CurrentBoundingRectangle().ok()?) == panel;
        // The taskbar window itself can take focus. Focusable controls inside
        // its verified subtree are still treated as occupied or unknown.
        if !shell_back && e.CurrentIsKeyboardFocusable().ok()?.as_bool() {
            *reason = "automation-hit";
            return None;
        }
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
    *reason = "backing-ancestry";
    let mut ancestry = vec![backing?];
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
    let foreground = GetForegroundWindow();
    *reason = FOREGROUND_TRANSITION;
    if foreground.is_null() {
        return None;
    }
    *reason = "changed";
    if foreground_blocks_taskbar(foreground, shell)
        || IsWindowVisible(shell) == 0
        || GetDpiForWindow(shell) != dpi as u32
        || winrect(shell)? != panel
        || winrect(tray_hwnd)? != tray
        || (position_unavailable && !reserves_bottom_strip(panel, &taskbar_monitor(shell)?))
        || panel_overlays_for(shell, panel, owner_pid)?
            .iter()
            .any(|(_, b)| b.intersects(padded))
    {
        return None;
    }
    Some((slot, dpi))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uia_strings_preserve_valid_and_empty_utf16() {
        let class = "Taskbar.TaskListButton";
        assert_eq!(decode_uia_string(BSTR::from(class)).as_deref(), Some(class));
        let id = "Taskbar.\u{1f4c1}";
        assert_eq!(decode_uia_string(BSTR::from(id)).as_deref(), Some(id));
        assert_eq!(decode_uia_string(BSTR::new()).as_deref(), Some(""));
    }

    #[test]
    fn malformed_uia_strings_cannot_provide_placement_evidence() {
        assert_eq!(decode_uia_string(BSTR::from_wide(&[0xD800])), None);
    }

    #[test]
    fn resize_border_falls_back_to_the_verified_compact_slot() {
        let panel = Rect {
            left: 0,
            top: 100,
            right: 1000,
            bottom: 148,
        };
        let group = Rect {
            left: 390,
            right: 510,
            ..panel
        };
        let tray = Rect { left: 850, ..panel };
        let border = Rect {
            top: 0,
            bottom: 109,
            ..panel
        };
        let find = |size| {
            verified_widget_slot(
                panel,
                group,
                tray,
                &[border],
                size,
                6,
                WidgetPlacement::NextToIcons,
            )
            .ok_or("no-gap")
        };
        assert_eq!(
            prefer_large_slot(40, 34, find),
            Ok(Rect {
                left: 516,
                top: 109,
                right: 550,
                bottom: 143
            })
        );
    }

    #[test]
    fn missing_appbar_position_requires_the_entire_reserved_strip() {
        let screen = RECT {
            left: 0,
            top: 0,
            right: 3440,
            bottom: 1440,
        };
        let mut monitor = MONITORINFO {
            rcMonitor: screen,
            rcWork: RECT {
                bottom: 1392,
                ..screen
            },
            dwFlags: MONITORINFOF_PRIMARY,
            ..Default::default()
        };
        let panel = Rect {
            top: 1392,
            ..r(screen)
        };
        assert!(reserves_bottom_strip(panel, &monitor));
        assert!(!reserves_bottom_strip(
            Rect {
                right: 3439,
                ..panel
            },
            &monitor
        ));
        monitor.dwFlags = 0;
        assert!(!reserves_bottom_strip(panel, &monitor));
        monitor.dwFlags = MONITORINFOF_PRIMARY;
        monitor.rcWork.left = 20;
        assert!(!reserves_bottom_strip(panel, &monitor));
        monitor.rcWork = screen;
        assert!(!reserves_bottom_strip(panel, &monitor));
    }

    #[test]
    fn only_click_through_or_fully_transparent_layers_are_ignored() {
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED,
                w("STATIC").as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            assert!(!hwnd.is_null());
            let unknown_alpha = popup_passes_mouse(hwnd);
            assert_ne!(SetLayeredWindowAttributes(hwnd, 0, 0, LWA_COLORKEY), 0);
            let color_key_only = popup_passes_mouse(hwnd);
            assert_ne!(SetLayeredWindowAttributes(hwnd, 0, 64, LWA_ALPHA), 0);
            let translucent = popup_passes_mouse(hwnd);
            assert_ne!(SetLayeredWindowAttributes(hwnd, 0, 0, LWA_ALPHA), 0);
            let invisible = popup_passes_mouse(hwnd);
            SetWindowLongPtrW(
                hwnd,
                GWL_EXSTYLE,
                (WS_EX_LAYERED | WS_EX_TRANSPARENT) as isize,
            );
            assert_ne!(SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA), 0);
            let click_through = popup_passes_mouse(hwnd);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, WS_EX_TRANSPARENT as isize);
            let non_layered = popup_passes_mouse(hwnd);
            DestroyWindow(hwnd);

            assert!(!unknown_alpha);
            assert!(!color_key_only);
            assert!(!translucent);
            assert!(invisible);
            assert!(click_through);
            assert!(!non_layered);
        }
    }
}
