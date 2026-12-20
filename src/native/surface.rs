//! Taskbar flyouts are our own tool windows, never children of Explorer. Native button
//! children retain MSAA/UIA names even though their chrome is drawn by the app.
use super::*;
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED};
#[derive(Clone, Copy)]
pub(super) enum Action {
    Profiles,
    ContextMenu,
    PlacementMenu,
    Placement(WidgetPlacement),
    About,
    Exit,
    Profile(u64),
}
#[derive(Clone)]
struct Row {
    name: String,
    icon: &'static str,
    marker: Option<&'static str>,
    action: Action,
}
struct Fly {
    hwnd: HWND,
    badge: HWND,
    rows: Vec<Row>,
    start: usize,
    capacity: usize,
    menu: bool,
    gen: u64,
    anchor: Slot,
    recheck_deadline: Option<Instant>,
    dpi: i32,
    font: HFONT,
    header_font: HFONT,
    colors: Colors,
    symbols: HFONT,
    children: Vec<HWND>,
    outside: u8,
    hot: HWND,
    down: bool,
    hold: bool,
    was_active: bool,
    inactive_ticks: u8,
}
thread_local! {
    static FLY: RefCell<Option<Fly>> = const {RefCell::new(None)};
    static NEXT: Cell<Option<(Action, u64)>> = const {Cell::new(None)};
}
const FIRST: usize = 100;
const PREV: usize = 1;
const MORE: usize = 2;
fn px(n: i32, dpi: i32) -> i32 {
    (n * dpi + 48) / 96
}
fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | ((g as u32) << 8) | ((b as u32) << 16)
}
pub(super) unsafe fn contrast() -> bool {
    use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    let mut hc = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    SystemParametersInfoW(
        SPI_GETHIGHCONTRAST,
        hc.cbSize,
        (&mut hc as *mut HIGHCONTRASTW).cast(),
        0,
    ) != 0
        && hc.dwFlags & HCF_HIGHCONTRASTON != 0
}
#[derive(Clone, Copy)]
struct Colors {
    bg: u32,
    active: u32,
    text: u32,
    accent: u32,
    selected: u32,
    border: u32,
    muted: u32,
}
unsafe fn colors(theme: Theme) -> Colors {
    if contrast() {
        return Colors {
            bg: GetSysColor(COLOR_WINDOW),
            active: GetSysColor(COLOR_HIGHLIGHT),
            text: GetSysColor(COLOR_WINDOWTEXT),
            accent: GetSysColor(COLOR_WINDOWTEXT),
            selected: GetSysColor(COLOR_HIGHLIGHTTEXT),
            border: GetSysColor(COLOR_WINDOWTEXT),
            muted: GetSysColor(COLOR_WINDOWTEXT),
        };
    }
    let dark = match theme {
        Theme::Dark => true,
        Theme::Light => false,
        Theme::System => {
            use windows_sys::Win32::System::Registry::*;
            let mut value = 1u32;
            let mut len = 4;
            RegGetValueW(
                HKEY_CURRENT_USER,
                w(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize").as_ptr(),
                w("AppsUseLightTheme").as_ptr(),
                RRF_RT_REG_DWORD,
                null_mut(),
                (&mut value as *mut u32).cast(),
                &mut len,
            ) == 0
                && value == 0
        }
    };
    if dark {
        Colors {
            bg: rgb(26, 37, 54),
            active: rgb(41, 66, 74),
            text: rgb(234, 241, 250),
            accent: rgb(131, 234, 212),
            selected: rgb(222, 251, 245),
            border: rgb(83, 102, 124),
            muted: rgb(169, 189, 209),
        }
    } else {
        Colors {
            bg: rgb(245, 247, 251),
            active: rgb(220, 238, 234),
            text: rgb(24, 38, 60),
            accent: rgb(17, 115, 102),
            selected: rgb(24, 38, 60),
            border: rgb(203, 214, 229),
            muted: rgb(67, 86, 114),
        }
    }
}
unsafe fn rounded(dc: HDC, r: RECT, diameter: i32, color: u32, stroke: Option<u32>) {
    let b = CreateSolidBrush(color);
    let p = stroke.map(|c| CreatePen(PS_SOLID, 1, c));
    if b.is_null() || p.is_some_and(|p| p.is_null()) {
        if !b.is_null() {
            DeleteObject(b);
        }
        fill(dc, &r, color);
        return;
    }
    let last_p = SelectObject(
        dc,
        p.map(|p| p as HGDIOBJ)
            .unwrap_or_else(|| GetStockObject(NULL_PEN)),
    );
    let last_b = SelectObject(dc, b);
    RoundRect(dc, r.left, r.top, r.right, r.bottom, diameter, diameter);
    SelectObject(dc, last_b);
    SelectObject(dc, last_p);
    DeleteObject(b);
    if let Some(p) = p {
        DeleteObject(p);
    }
}
unsafe fn fill(dc: HDC, r: &RECT, color: u32) {
    let brush = CreateSolidBrush(color);
    if !brush.is_null() {
        FillRect(dc, r, brush);
        DeleteObject(brush);
    }
}
unsafe fn label(dc: HDC, text: &str, mut rect: RECT, font: HFONT, color: u32, flags: u32) {
    let old = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, color);
    DrawTextW(
        dc,
        w(text).as_ptr(),
        -1,
        &mut rect,
        flags | DT_NOPREFIX | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
    );
    SelectObject(dc, old);
}
unsafe fn font(face: &str, size: i32, weight: i32, dpi: i32) -> HFONT {
    CreateFontW(
        -px(size, dpi),
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,
        CLEARTYPE_QUALITY as u32,
        DEFAULT_PITCH as u32,
        w(face).as_ptr(),
    )
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Profiles,
    Context,
    Placement,
}

fn make_rows(c: &Config, page: Page) -> Vec<Row> {
    let r = |s: &str, i, a| Row {
        name: s.to_owned(),
        icon: i,
        action: a,
        marker: match a {
            Action::Profile(id) if Some(id) == c.primary => Some("Основной"),
            Action::Placement(p) if p == c.widget_placement => Some("Выбрано"),
            _ => None,
        },
    };
    if page == Page::Context {
        return vec![
            r("Профили", "\u{E8FD}", Action::Profiles),
            r("Положение виджета", "\u{E76C}", Action::PlacementMenu),
            r("О программе", "\u{E946}", Action::About),
            r("Выход", "\u{E8BB}", Action::Exit),
        ];
    }
    if page == Page::Placement {
        return std::iter::once(r("Назад", "\u{E72B}", Action::ContextMenu))
            .chain(ui::PLACEMENTS.map(|(placement, name)| {
                let icon = if placement == c.widget_placement {
                    "\u{E73E}"
                } else {
                    ""
                };
                r(name, icon, Action::Placement(placement))
            }))
            .collect();
    }
    if c.profiles.is_empty() {
        return vec![r("Создать профиль", "\u{E710}", Action::Profiles)];
    }
    c.profiles
        .iter()
        .map(|p| {
            r(
                &p.name,
                if c.primary == Some(p.id) {
                    "\u{E735}"
                } else {
                    "\u{E768}"
                },
                Action::Profile(p.id),
            )
        })
        .collect()
}
pub(super) unsafe fn close() {
    let old = FLY.with(|v| v.borrow_mut().take());
    if let Some(f) = old {
        KillTimer(f.hwnd, 1);
        DestroyWindow(f.hwnd);
        DeleteObject(f.font);
        DeleteObject(f.header_font);
        DeleteObject(f.symbols);
    }
}
pub(super) fn take_action() -> Option<Action> {
    let (action, generation) = NEXT.take()?;
    (EPOCH.load(Ordering::Acquire) == generation && !DIRTY_GEOMETRY.load(Ordering::Acquire))
        .then_some(action)
}

/// Keep only the context menu above the bar while checking the anchor again.
/// The badge is hidden by the host and all menu actions are blocked meanwhile.
pub(super) unsafe fn begin_recheck() {
    let keep = FLY.with(|v| {
        let mut state = v.borrow_mut();
        let Some(f) = state.as_mut().filter(|f| f.menu) else {
            return false;
        };
        let now = Instant::now();
        *f.recheck_deadline
            .get_or_insert(now + Duration::from_millis(1100))
            > now
    });
    if !keep {
        close();
    }
}

pub(super) unsafe fn finish_recheck(proof: Option<(u64, Slot)>) {
    let keep = FLY.with(|v| {
        let mut state = v.borrow_mut();
        let Some(f) = state.as_mut() else {
            return true;
        };
        let Some(deadline) = f.recheck_deadline else {
            return true;
        };
        let Some((generation, anchor)) = proof else {
            return false;
        };
        if deadline <= Instant::now()
            || anchor != f.anchor
            || generation != EPOCH.load(Ordering::Acquire)
            || DIRTY_GEOMETRY.load(Ordering::Acquire)
        {
            return false;
        }
        f.gen = generation;
        f.recheck_deadline = None;
        true
    });
    if !keep {
        close();
    }
}
unsafe fn add_button(h: HWND, id: usize, name: &str, r: RECT, font: HFONT) -> HWND {
    let b = CreateWindowExW(
        0,
        w("BUTTON").as_ptr(),
        w(name).as_ptr(),
        WS_TABSTOP | WS_CHILD | WS_VISIBLE | BS_OWNERDRAW as u32,
        r.left,
        r.top,
        r.right - r.left,
        r.bottom - r.top,
        h,
        id as HMENU,
        GetModuleHandleW(null()),
        null(),
    );
    if !b.is_null() {
        SendMessageW(b, WM_SETFONT, font as usize, 0);
    }
    b
}
// Number of live child controls is bounded by the current monitor work area.
unsafe fn children() {
    let prev = FLY.with(|v| {
        v.borrow_mut()
            .as_mut()
            .map(|f| std::mem::take(&mut f.children))
    });
    for b in prev.into_iter().flatten() {
        DestroyWindow(b);
    }
    let specs = FLY.with(|v| {
        let v = v.borrow();
        let f = v.as_ref()?;
        let u = |n| px(n, f.dpi);
        let mut client = RECT::default();
        GetClientRect(f.hwnd, &mut client);
        let mut top = u(if f.menu { 9 } else { 34 });
        let mut out = vec![];
        for (i, row) in f.rows.iter().skip(f.start).take(f.capacity).enumerate() {
            let rect = RECT {
                left: u(9),
                right: client.right - u(9),
                top,
                bottom: top + u(35),
            };
            let accessible_name = if let Some(marker) = row.marker {
                format!("{} · {marker}", row.name)
            } else {
                row.name.clone()
            };
            out.push((FIRST + i, accessible_name, rect));
            top += u(35);
        }
        if f.capacity < f.rows.len() {
            let middle = client.right / 2;
            if f.start != 0 {
                out.push((
                    PREV,
                    "Назад".into(),
                    RECT {
                        left: u(9),
                        right: middle - u(2),
                        top,
                        bottom: top + u(32),
                    },
                ));
            }
            if f.start + f.capacity < f.rows.len() {
                out.push((
                    MORE,
                    "Далее".into(),
                    RECT {
                        left: middle + u(2),
                        right: client.right - u(9),
                        top,
                        bottom: top + u(32),
                    },
                ));
            }
        }
        Some((f.hwnd, f.font, out))
    });
    let Some((h, font, specs)) = specs else {
        return;
    };
    let bs: Vec<_> = specs
        .into_iter()
        .map(|(id, name, r)| add_button(h, id, &name, r, font))
        .collect();
    if bs.iter().any(|b| b.is_null()) {
        close();
        return;
    }
    FLY.with(|v| {
        if let Some(f) = v.borrow_mut().as_mut() {
            f.children = bs;
        }
    });
}
pub(super) unsafe fn open(badge: HWND, c: &Config, menu: bool) {
    // A context request replaces the hover picker, never the other way round.
    // Repeated/separately synthesized context requests must not toggle the menu.
    if FLY.with(|v| v.borrow().as_ref().is_some_and(|f| f.menu || !menu)) {
        return;
    }
    show(badge, c, if menu { Page::Context } else { Page::Profiles });
}

pub(super) unsafe fn open_menu_page(badge: HWND, c: &Config, placement: bool) {
    show(
        badge,
        c,
        if placement {
            Page::Placement
        } else {
            Page::Context
        },
    );
}

unsafe fn show(badge: HWND, c: &Config, page: Page) {
    close();
    let menu = page != Page::Profiles;
    let mut anchor = RECT::default();
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetWindowRect(badge, &mut anchor) == 0
        || GetMonitorInfoW(MonitorFromWindow(badge, MONITOR_DEFAULTTONULL), &mut mi) == 0
    {
        return;
    }
    let dpi = match GetDpiForWindow(badge) {
        0 => 96,
        dpi => dpi as i32,
    };
    let u = |n| px(n, dpi);
    let rows = make_rows(c, page);
    let room = (anchor.top - mi.rcWork.top - u(12)).min(mi.rcWork.bottom - mi.rcWork.top);
    let width = u(if page == Page::Context { 220 } else { 296 });
    let head = u(if menu { 9 } else { 34 });
    let capacity = ((room - head - u(50)) / u(35)).clamp(1, 10) as usize;
    let height = head
        + u(35) * rows.len().min(capacity) as i32
        + u(9)
        + if rows.len() > capacity { u(32) } else { 0 };
    if height > room || width > mi.rcWork.right - mi.rcWork.left {
        return;
    }
    let x =
        ((anchor.left + anchor.right - width) / 2).clamp(mi.rcWork.left, mi.rcWork.right - width);
    let y = (anchor.top.min(mi.rcWork.bottom) - u(5) - height).max(mi.rcWork.top);
    let h = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST | if menu { 0 } else { WS_EX_NOACTIVATE },
        w(SURFACE).as_ptr(),
        w(if menu {
            "AppLauncher"
        } else {
            "Профили запуска"
        })
        .as_ptr(),
        WS_POPUP | WS_CLIPCHILDREN,
        x,
        y,
        width,
        height,
        null_mut(),
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    );
    if h.is_null() {
        return;
    }
    let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, u(24), u(24));
    if !region.is_null() && SetWindowRgn(h, region, 0) == 0 {
        DeleteObject(region);
    }
    let fg = font("Segoe UI", 14, FW_NORMAL as i32, dpi);
    let header = font("Segoe UI", 11, FW_BOLD as i32, dpi);
    let symbols = font("Segoe MDL2 Assets", 16, FW_NORMAL as i32, dpi);
    FLY.with(|v| {
        *v.borrow_mut() = Some(Fly {
            hwnd: h,
            badge,
            rows,
            start: 0,
            capacity,
            menu,
            gen: EPOCH.load(Ordering::Acquire),
            anchor: (
                anchor.left,
                anchor.top,
                anchor.right - anchor.left,
                anchor.bottom - anchor.top,
            ),
            recheck_deadline: None,
            dpi,
            font: fg,
            header_font: header,
            colors: colors(c.theme),
            symbols,
            children: vec![],
            outside: 0,
            hot: null_mut(),
            down: false,
            hold: false,
            was_active: false,
            inactive_ticks: 0,
        })
    });
    children();
    if IsWindow(h) == 0 {
        return;
    }
    ShowWindow(h, SW_SHOWNOACTIVATE);
    if menu && SetForegroundWindow(h) != 0 && GetForegroundWindow() == h {
        let b = GetDlgItem(h, FIRST as i32);
        if !b.is_null() {
            SetFocus(b);
        }
    }
    // This timer exists ONLY while a flyout is visible. It bridges the gap between
    // sibling HWNDs, handles pointer escape over unrelated windows, and never opens anything.
    if SetTimer(h, 1, 100, None) == 0 {
        close();
    }
}
unsafe fn fire(id: usize) {
    let current = EPOCH.load(Ordering::Acquire);
    if DIRTY_GEOMETRY.load(Ordering::Acquire) {
        return;
    }
    let act = FLY.with(|v| {
        let mut guard = v.borrow_mut();
        let f = guard.as_mut()?;
        if f.gen != current || f.recheck_deadline.is_some() {
            return None;
        }
        if id == MORE || id == PREV {
            if id == MORE && f.start + f.capacity < f.rows.len() {
                f.start += f.capacity;
            }
            if id == PREV {
                f.start = f.start.saturating_sub(f.capacity);
            }
            return Some(None);
        }
        f.rows
            .get(f.start.checked_add(id.checked_sub(FIRST)?)?)
            .map(|r| Some(r.action))
    });
    match act {
        Some(None) => children(),
        Some(Some(action)) => {
            close();
            NEXT.set(Some((action, current)));
            PostMessageW(MAIN.load(Ordering::Acquire) as HWND, SELECT, 0, 0);
        }
        None => (),
    }
}
unsafe fn timer() {
    let quit = FLY.with(|v| {
        let mut guard = v.borrow_mut();
        let Some(f) = guard.as_mut() else {
            return false;
        };
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt) == 0 {
            return true;
        }
        let hit = WindowFromPoint(pt);
        let in_fly = hit == f.hwnd || IsChild(f.hwnd, hit) != 0;
        let hot = if f.children.contains(&hit) {
            hit
        } else {
            null_mut()
        };
        if hot != f.hot {
            for b in [f.hot, hot] {
                if !b.is_null() && IsWindow(b) != 0 {
                    InvalidateRect(b, null(), 0);
                }
            }
            f.hot = hot;
        }
        let (mut a, mut b) = (RECT::default(), RECT::default());
        let bridge = GetWindowRect(f.badge, &mut a) != 0
            && GetWindowRect(f.hwnd, &mut b) != 0
            && pt.x >= a.left.max(b.left)
            && pt.x < a.right.min(b.right)
            && pt.y >= b.bottom
            && pt.y < a.top;
        let inside = in_fly || hit == f.badge || bridge;
        let down = (GetAsyncKeyState(VK_LBUTTON as i32) | GetAsyncKeyState(VK_RBUTTON as i32)) < 0;
        let new_down = down && !f.down;
        f.down = down;
        if inside {
            f.outside = 0;
        } else {
            f.outside = f.outside.saturating_add(1);
        }
        // An initial inactive notification is not a departure. In particular,
        // SetForegroundWindow may be denied for this no-activate taskbar anchor.
        // Leave that menu usable by mouse; use an actual lost foreground only
        // after activation, with a short grace for transient focus changes.
        if f.was_active {
            let fg = GetForegroundWindow();
            if fg == f.hwnd || IsChild(f.hwnd, fg) != 0 {
                f.inactive_ticks = 0;
            } else {
                f.inactive_ticks = f.inactive_ticks.saturating_add(1);
            }
        }
        f.recheck_deadline
            .is_some_and(|deadline| deadline <= Instant::now())
            || GetAsyncKeyState(VK_ESCAPE as i32) < 0
            || f.inactive_ticks >= 2
            || (new_down && !inside)
            || (!f.menu && !f.hold && f.outside >= 4)
    });
    if quit {
        close();
    }
}
pub(super) unsafe fn pretranslate(msg: &MSG) -> bool {
    let Some((h, buttons)) =
        FLY.with(|v| v.borrow().as_ref().map(|f| (f.hwnd, f.children.clone())))
    else {
        return false;
    };
    if msg.hwnd != h && IsChild(h, msg.hwnd) == 0 {
        return false;
    }
    if msg.message != WM_KEYDOWN {
        return false;
    }
    let key = msg.wParam as u16;
    if key == VK_ESCAPE {
        close();
        return true;
    }
    if matches!(key, VK_TAB | VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT) {
        let back =
            matches!(key, VK_UP | VK_LEFT) || (key == VK_TAB && GetKeyState(VK_SHIFT as i32) < 0);
        if !buttons.is_empty() {
            let i = buttons.iter().position(|b| *b == GetFocus()).unwrap_or(0);
            SetFocus(buttons[(i + if back { buttons.len() - 1 } else { 1 }) % buttons.len()]);
        }
        FLY.with(|v| {
            if let Some(f) = v.borrow_mut().as_mut() {
                f.hold = true
            }
        });
        return true;
    }
    if key == VK_RETURN {
        let id = GetDlgCtrlID(GetFocus());
        if id > 0 {
            fire(id as usize);
        }
        return true;
    }
    false
}
pub(super) unsafe extern "system" fn proc(h: HWND, m: u32, wp: usize, lp: isize) -> isize {
    match m {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            let mut r = RECT::default();
            GetClientRect(h, &mut r);
            FLY.with(|v| {
                if let Some(f) = v.borrow().as_ref() {
                    let u = |n| px(n, f.dpi);
                    fill(dc, &r, f.colors.bg);
                    rounded(dc, r, u(24), f.colors.bg, Some(f.colors.border));
                    if !f.menu {
                        r.left = u(18);
                        r.top = u(5);
                        r.bottom = u(32);
                        label(
                            dc,
                            "ПРОФИЛИ ЗАПУСКА",
                            r,
                            f.header_font,
                            f.colors.muted,
                            DT_LEFT,
                        );
                    }
                }
            });
            EndPaint(h, &ps);
            0
        }
        WM_DRAWITEM if lp != 0 => {
            let d = &*(lp as *const DRAWITEMSTRUCT);
            FLY.with(|v| {
                if let Some(f) = v.borrow().as_ref() {
                    let id = d.CtlID as usize;
                    let u = |n| px(n, f.dpi);
                    let mut pt = POINT::default();
                    GetCursorPos(&mut pt);
                    let hot = WindowFromPoint(pt) == d.hwndItem
                        || d.itemState & (ODS_FOCUS | ODS_SELECTED) != 0;
                    let p = f.colors;
                    let r = d.rcItem;
                    let row = id.checked_sub(FIRST).and_then(|i| f.rows.get(f.start + i));
                    let marker = row.and_then(|r| r.marker);
                    let active = hot || marker.is_some();
                    fill(d.hDC, &r, p.bg);
                    if active {
                        rounded(d.hDC, r, u(12), p.active, None);
                    }
                    let (name, ico) =
                        row.map(|r| (r.name.as_str(), r.icon))
                            .unwrap_or(if id == PREV {
                                ("Назад", "\u{E72B}")
                            } else {
                                ("Далее", "\u{E72A}")
                            });
                    let icon_box = RECT {
                        left: r.left + u(8),
                        right: r.left + u(30),
                        ..r
                    };
                    label(
                        d.hDC,
                        ico,
                        icon_box,
                        f.symbols,
                        if active { p.selected } else { p.accent },
                        DT_CENTER,
                    );
                    label(
                        d.hDC,
                        name,
                        RECT {
                            left: r.left + u(34),
                            right: r.right - u(if marker.is_some() { 73 } else { 8 }),
                            ..r
                        },
                        f.font,
                        if active { p.selected } else { p.text },
                        DT_LEFT,
                    );
                    if let Some(marker) = marker {
                        label(
                            d.hDC,
                            marker,
                            RECT {
                                left: r.right - u(70),
                                right: r.right - u(9),
                                ..r
                            },
                            f.header_font,
                            p.selected,
                            DT_RIGHT,
                        );
                    }
                    if d.itemState & ODS_FOCUS != 0 {
                        DrawFocusRect(d.hDC, &r);
                    }
                }
            });
            1
        }
        WM_COMMAND => {
            if (wp >> 16) == 0 {
                fire(wp & 0xffff);
            }
            0
        }
        WM_TIMER if wp == 1 => {
            timer();
            0
        }
        WM_MOUSEACTIVATE => FLY.with(|v| {
            if v.borrow().as_ref().is_some_and(|f| f.hwnd == h && f.menu) {
                MA_ACTIVATE as isize
            } else {
                MA_NOACTIVATE as isize
            }
        }),
        WM_ACTIVATE => {
            if (wp & 0xffff) != WA_INACTIVE as usize && GetForegroundWindow() == h {
                FLY.with(|v| {
                    if let Some(f) = v.borrow_mut().as_mut().filter(|f| f.hwnd == h && f.menu) {
                        f.was_active = true;
                        f.inactive_ticks = 0;
                    }
                });
            }
            DefWindowProcW(h, m, wp, lp)
        }
        WM_CLOSE => {
            close();
            0
        }
        _ => DefWindowProcW(h, m, wp, lp),
    }
}
