//! Taskbar flyouts are our own tool windows, never children of Explorer. Native button
//! children retain MSAA/UIA names even though their chrome is drawn by the app.
use super::*;
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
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
impl Row {
    fn accessible_name(&self) -> String {
        self.marker.map_or_else(
            || self.name.clone(),
            |marker| format!("{} · {marker}", self.name),
        )
    }
}
struct Submenu {
    hwnd: HWND,
    frame: HWND,
    trigger: HWND,
    rows: [Row; 4],
}
struct Fly {
    hwnd: HWND,
    frame: HWND,
    badge: HWND,
    rows: Vec<Row>,
    start: usize,
    capacity: usize,
    page: Page,
    gen: u64,
    anchor: Slot,
    recheck_deadline: Option<Instant>,
    dpi: i32,
    font: HFONT,
    header_font: HFONT,
    colors: Colors,
    symbols: HFONT,
    children: Vec<HWND>,
    separator: Option<i32>,
    outside: u8,
    hot: HWND,
    down: bool,
    hold: bool,
    keyboard: bool,
    was_active: bool,
    previous_foreground: HWND,
    inactive_ticks: u8,
    placement: WidgetPlacement,
    submenu: Option<Submenu>,
}
impl Fly {
    unsafe fn contains_window(&self, hwnd: HWND) -> bool {
        hwnd == self.hwnd
            || IsChild(self.hwnd, hwnd) != 0
            || self
                .submenu
                .as_ref()
                .is_some_and(|submenu| hwnd == submenu.hwnd || IsChild(submenu.hwnd, hwnd) != 0)
    }
}
thread_local! {
    static FLY: RefCell<Option<Fly>> = const {RefCell::new(None)};
    static NEXT: Cell<Option<(Action, u64, bool)>> = const {Cell::new(None)};
}
const FIRST: usize = 100;
const PREV: usize = 1;
const MORE: usize = 2;
const SUBMENU_FIRST: usize = 200;
const SUBMENU_HOVER_TIMER: usize = 41;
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
unsafe fn colors(theme: Theme, menu: bool) -> Colors {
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
    let mut palette = if dark {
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
    };
    if menu {
        (palette.bg, palette.active, palette.text, palette.border) = if dark {
            (
                rgb(44, 44, 44),
                rgb(61, 61, 61),
                rgb(255, 255, 255),
                rgb(74, 74, 74),
            )
        } else {
            (
                rgb(249, 249, 249),
                rgb(234, 234, 234),
                rgb(26, 26, 26),
                rgb(226, 226, 226),
            )
        };
        palette.selected = palette.text;
    }
    palette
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
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Profiles,
    Context,
    Placement,
}
impl Page {
    fn is_menu(self) -> bool {
        self != Self::Profiles
    }

    fn separator_before(self) -> usize {
        match self {
            Self::Context => 3,
            Self::Placement => 1,
            Self::Profiles => usize::MAX,
        }
    }
}

fn make_rows(c: &Config, page: Page) -> Vec<Row> {
    let r = |s: &str, i, a| Row {
        name: s.to_owned(),
        icon: i,
        action: a,
        marker: match a {
            Action::Profile(id) if Some(id) == c.primary => Some(tr!("Основной", "Main")),
            _ => None,
        },
    };
    if page == Page::Context {
        return vec![
            r(tr!("Профили", "Profiles"), "\u{E8FD}", Action::Profiles),
            r(
                tr!("Положение виджета", "Widget placement"),
                "\u{E740}",
                Action::PlacementMenu,
            ),
            r(tr!("О программе", "About"), "\u{E946}", Action::About),
            r(tr!("Выход", "Exit"), "\u{E8BB}", Action::Exit),
        ];
    }
    if page == Page::Placement {
        return std::iter::once(r(tr!("Назад", "Back"), "\u{E72B}", Action::ContextMenu))
            .chain(placement_rows(c.widget_placement))
            .collect();
    }
    if c.profiles.is_empty() {
        return vec![r(
            tr!("Создать профиль", "Create profile"),
            "\u{E710}",
            Action::Profiles,
        )];
    }
    c.profiles
        .iter()
        .map(|p| {
            r(
                &p.name,
                match p.icon {
                    ProfileIcon::Default if c.primary == Some(p.id) => "\u{E735}",
                    ProfileIcon::Default => "\u{E768}",
                    icon => profile_icons::glyph(icon),
                },
                Action::Profile(p.id),
            )
        })
        .collect()
}
fn placement_rows(selected: WidgetPlacement) -> [Row; 4] {
    ui::PLACEMENTS.map(|(placement, name)| Row {
        name: localize(name).into(),
        icon: if placement == selected {
            "\u{E73E}"
        } else {
            ""
        },
        marker: (placement == selected).then_some(tr!("Выбрано", "Selected")),
        action: Action::Placement(placement),
    })
}

pub(super) unsafe fn close() {
    dismiss(false);
}

unsafe fn dismiss(restore_focus: bool) {
    let old = FLY.with(|v| v.borrow_mut().take());
    if let Some(f) = old {
        if restore_focus
            && f.contains_window(GetForegroundWindow())
            && !f.previous_foreground.is_null()
            && IsWindowVisible(f.previous_foreground) != 0
        {
            SetForegroundWindow(f.previous_foreground);
        }
        KillTimer(f.hwnd, 1);
        if let Some(submenu) = f.submenu {
            DestroyWindow(submenu.hwnd);
        }
        DestroyWindow(f.hwnd);
        DeleteObject(f.font);
        DeleteObject(f.header_font);
        DeleteObject(f.symbols);
    }
}
pub(super) fn take_action() -> Option<(Action, bool)> {
    let (action, generation, keyboard) = NEXT.take()?;
    (EPOCH.load(Ordering::Acquire) == generation && !DIRTY_GEOMETRY.load(Ordering::Acquire))
        .then_some((action, keyboard))
}

/// Keep only the context menu above the bar while checking the anchor again.
/// The badge is hidden by the host and all menu actions are blocked meanwhile.
pub(super) unsafe fn begin_recheck() {
    close_submenu();
    let keep = FLY.with(|v| {
        let mut state = v.borrow_mut();
        let Some(f) = state.as_mut().filter(|f| f.page.is_menu()) else {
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
unsafe fn menu_input(hot: HWND, keyboard: bool) {
    let focus = GetFocus();
    FLY.with(|v| {
        if let Some(f) = v.borrow_mut().as_mut().filter(|f| f.page.is_menu()) {
            if f.hot != hot || f.keyboard != keyboard {
                for b in [f.hot, hot, focus] {
                    if !b.is_null() && f.contains_window(b) {
                        InvalidateRect(b, null(), 0);
                    }
                }
                f.hot = hot;
                f.keyboard = keyboard;
            }
        }
    });
}

unsafe fn close_submenu() {
    let old = FLY.with(|v| {
        let mut state = v.borrow_mut();
        let f = state.as_mut()?;
        let submenu = f.submenu.take()?;
        if IsChild(submenu.hwnd, f.hot) != 0 {
            f.hot = null_mut();
        }
        Some(submenu)
    });
    if let Some(submenu) = old {
        DestroyWindow(submenu.hwnd);
        InvalidateRect(submenu.trigger, null(), 0);
    }
}

unsafe fn open_submenu(trigger: HWND) {
    let Some((parent, dpi, font, placement, colors)) = FLY.with(|v| {
        let state = v.borrow();
        let f = state.as_ref()?;
        (f.page == Page::Context
            && f.hot == trigger
            && f.submenu.is_none()
            && f.gen == EPOCH.load(Ordering::Acquire)
            && !DIRTY_GEOMETRY.load(Ordering::Acquire)
            && f.recheck_deadline.is_none()
            && row_for_id(f, GetDlgCtrlID(trigger) as usize)
                .is_some_and(|r| matches!(r.action, Action::PlacementMenu)))
        .then_some((f.hwnd, f.dpi, f.font, f.placement, f.colors))
    }) else {
        return;
    };
    let mut cursor = POINT::default();
    let (mut menu, mut row) = (RECT::default(), RECT::default());
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetCursorPos(&mut cursor) == 0
        || WindowFromPoint(cursor) != trigger
        || GetWindowRect(parent, &mut menu) == 0
        || GetWindowRect(trigger, &mut row) == 0
        || GetMonitorInfoW(
            MonitorFromWindow(parent, MONITOR_DEFAULTTONULL),
            &mut monitor,
        ) == 0
    {
        return;
    }
    let rows = placement_rows(placement);
    let width = px(182, dpi);
    let inset = px(6, dpi);
    let row_height = px(28, dpi);
    let gap = px(2, dpi);
    let height = 2 * inset + row_height * rows.len() as i32;
    let work = monitor.rcWork;
    let x = if menu.right + gap + width <= work.right {
        menu.right + gap
    } else if menu.left - gap - width >= work.left {
        menu.left - gap - width
    } else {
        return;
    };
    if height > work.bottom - work.top {
        return;
    }
    let h = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
        w(SURFACE).as_ptr(),
        w(tr!("Положение виджета", "Widget placement")).as_ptr(),
        WS_POPUP | WS_CLIPCHILDREN,
        x,
        (row.top - inset).clamp(work.top, work.bottom - height),
        width,
        height,
        parent,
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    );
    if h.is_null() {
        return;
    }
    let frame = corners::attach(h, dpi, colors.bg, colors.border);
    for (i, row) in rows.iter().enumerate() {
        let top = inset + i as i32 * row_height;
        if add_button(
            h,
            SUBMENU_FIRST + i,
            &row.accessible_name(),
            RECT {
                left: inset,
                top,
                right: width - inset,
                bottom: top + row_height,
            },
            font,
            true,
        )
        .is_null()
        {
            DestroyWindow(h);
            return;
        }
    }
    FLY.with(|v| {
        if let Some(f) = v.borrow_mut().as_mut() {
            f.submenu = Some(Submenu {
                hwnd: h,
                frame,
                trigger,
                rows,
            });
        }
    });
    ShowWindow(h, SW_SHOWNOACTIVATE);
    if !frame.is_null() {
        ShowWindow(frame, SW_SHOWNOACTIVATE);
    }
    InvalidateRect(trigger, null(), 0);
}

unsafe extern "system" fn menu_button_proc(
    h: HWND,
    m: u32,
    wp: usize,
    lp: isize,
    id: usize,
    _: usize,
) -> isize {
    match m {
        WM_MOUSEMOVE => {
            let entered = FLY.with(|v| v.borrow().as_ref().is_some_and(|f| f.hot != h));
            if entered {
                if FLY.with(|v| {
                    v.borrow().as_ref().is_some_and(|f| {
                        f.submenu.as_ref().is_some_and(|s| s.trigger != h)
                            && IsChild(f.hwnd, h) != 0
                    })
                }) {
                    close_submenu();
                }
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: h,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut track);
                menu_input(h, false);
                if FLY.with(|v| {
                    v.borrow().as_ref().is_some_and(|f| {
                        f.page == Page::Context
                            && row_for_id(f, GetDlgCtrlID(h) as usize)
                                .is_some_and(|r| matches!(r.action, Action::PlacementMenu))
                    })
                }) {
                    SetTimer(h, SUBMENU_HOVER_TIMER, 200, None);
                }
            }
        }
        WM_TIMER if wp == SUBMENU_HOVER_TIMER => {
            KillTimer(h, SUBMENU_HOVER_TIMER);
            open_submenu(h);
            return 0;
        }
        WM_LBUTTONDOWN => menu_input(h, false),
        WM_MOUSELEAVE => {
            KillTimer(h, SUBMENU_HOVER_TIMER);
            if FLY.with(|v| v.borrow().as_ref().is_some_and(|f| f.hot == h)) {
                menu_input(null_mut(), false);
            }
        }
        WM_NCDESTROY => {
            RemoveWindowSubclass(h, Some(menu_button_proc), id);
        }
        _ => (),
    }
    DefSubclassProc(h, m, wp, lp)
}

unsafe fn add_button(h: HWND, id: usize, name: &str, r: RECT, font: HFONT, menu: bool) -> HWND {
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
        if menu && SetWindowSubclass(b, Some(menu_button_proc), 1, 0) == 0 {
            DestroyWindow(b);
            return null_mut();
        }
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
        let menu = f.page.is_menu();
        let inset = u(if menu { 6 } else { 9 });
        let row_height = u(if menu { 28 } else { 35 });
        let mut top = if menu { inset } else { u(34) };
        let mut out = vec![];
        for (i, row) in f.rows.iter().skip(f.start).take(f.capacity).enumerate() {
            if i == f.page.separator_before() {
                if let Some(line) = f.separator {
                    top = line + u(4);
                }
            }
            let rect = RECT {
                left: inset,
                right: client.right - inset,
                top,
                bottom: top + row_height,
            };
            out.push((FIRST + i, row.accessible_name(), rect));
            top += row_height;
        }
        if f.capacity < f.rows.len() {
            let middle = client.right / 2;
            if f.start != 0 {
                out.push((
                    PREV,
                    tr!("Назад", "Back").into(),
                    RECT {
                        left: inset,
                        right: middle - u(2),
                        top,
                        bottom: top + u(32),
                    },
                ));
            }
            if f.start + f.capacity < f.rows.len() {
                out.push((
                    MORE,
                    tr!("Далее", "Next").into(),
                    RECT {
                        left: middle + u(2),
                        right: client.right - inset,
                        top,
                        bottom: top + u(32),
                    },
                ));
            }
        }
        Some((f.hwnd, f.font, menu, out))
    });
    let Some((h, font, menu, specs)) = specs else {
        return;
    };
    let bs: Vec<_> = specs
        .into_iter()
        .map(|(id, name, r)| add_button(h, id, &name, r, font, menu))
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
pub(super) unsafe fn open(badge: HWND, c: &Config, menu: bool, keyboard: bool) {
    // A context request replaces the hover picker, never the other way round.
    // Repeated/separately synthesized context requests must not toggle the menu.
    if FLY.with(|v| {
        v.borrow()
            .as_ref()
            .is_some_and(|f| f.page.is_menu() || !menu)
    }) {
        return;
    }
    show(
        badge,
        c,
        if menu { Page::Context } else { Page::Profiles },
        keyboard,
    );
}

pub(super) unsafe fn open_menu_page(badge: HWND, c: &Config, placement: bool, keyboard: bool) {
    show(
        badge,
        c,
        if placement {
            Page::Placement
        } else {
            Page::Context
        },
        keyboard,
    );
}

unsafe fn show(badge: HWND, c: &Config, page: Page, keyboard: bool) {
    close();
    let menu = page.is_menu();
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
    let width = u(if menu { 204 } else { 296 });
    let inset = u(if menu { 6 } else { 9 });
    let head = if menu { inset } else { u(34) };
    let row_height = u(if menu { 28 } else { 35 });
    let capacity = if menu && head + row_height * rows.len() as i32 + inset + u(4) * 2 <= room {
        rows.len()
    } else {
        ((room - head - u(50)) / row_height).clamp(1, 10) as usize
    };
    let separator = (menu && rows.len() <= capacity)
        .then(|| head + row_height * page.separator_before() as i32 + u(4));
    let height = head
        + row_height * rows.len().min(capacity) as i32
        + inset
        + if separator.is_some() { u(4) * 2 } else { 0 }
        + if rows.len() > capacity { u(32) } else { 0 };
    if height > room || width > mi.rcWork.right - mi.rcWork.left {
        return;
    }
    let initial = if keyboard && page == Page::Placement {
        rows.iter()
            .take(capacity)
            .position(|r| r.marker.is_some())
            .map_or(FIRST, |i| FIRST + i)
    } else {
        FIRST
    };
    let x =
        ((anchor.left + anchor.right - width) / 2).clamp(mi.rcWork.left, mi.rcWork.right - width);
    let y = (anchor.top.min(mi.rcWork.bottom) - u(5) - height).max(mi.rcWork.top);
    let h = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST | if menu { 0 } else { WS_EX_NOACTIVATE },
        w(SURFACE).as_ptr(),
        w(if menu {
            "AppLauncher"
        } else {
            tr!("Профили запуска", "Launch profiles")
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
    let colors = colors(c.theme, menu);
    let frame = corners::attach(h, dpi, colors.bg, colors.border);
    let fg = if menu {
        typography::font("Segoe UI Variable Text", 12, FW_NORMAL as i32, dpi)
    } else {
        typography::font(typography::TEXT, 14, FW_NORMAL as i32, dpi)
    };
    let header = typography::font(typography::TEXT, 11, FW_BOLD as i32, dpi);
    let symbols = if menu {
        typography::font(typography::SYMBOLS, 14, FW_NORMAL as i32, dpi)
    } else {
        typography::font(typography::SYMBOLS, 16, FW_NORMAL as i32, dpi)
    };
    FLY.with(|v| {
        *v.borrow_mut() = Some(Fly {
            hwnd: h,
            frame,
            badge,
            rows,
            start: 0,
            capacity,
            page,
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
            colors,
            symbols,
            children: vec![],
            separator,
            outside: 0,
            hot: null_mut(),
            down: (GetAsyncKeyState(VK_LBUTTON as i32) | GetAsyncKeyState(VK_RBUTTON as i32)) < 0,
            hold: false,
            keyboard,
            was_active: false,
            previous_foreground: GetForegroundWindow(),
            inactive_ticks: 0,
            placement: c.widget_placement,
            submenu: None,
        })
    });
    children();
    if IsWindow(h) == 0 {
        return;
    }
    ShowWindow(h, SW_SHOWNOACTIVATE);
    if !frame.is_null() {
        ShowWindow(frame, SW_SHOWNOACTIVATE);
    }
    if menu && SetForegroundWindow(h) != 0 && GetForegroundWindow() == h {
        FLY.with(|v| {
            if let Some(f) = v.borrow_mut().as_mut() {
                f.was_active = true;
            }
        });
        let b = GetDlgItem(h, initial as i32);
        if !b.is_null() {
            SetFocus(b);
        }
    }
    UpdateWindow(h);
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
        row_for_id(f, id).map(|r| Some((r.action, f.keyboard)))
    });
    match act {
        Some(None) => children(),
        Some(Some((action, keyboard))) => {
            dismiss(matches!(action, Action::Placement(_)));
            NEXT.set(Some((action, current, keyboard)));
            PostMessageW(MAIN.load(Ordering::Acquire) as HWND, SELECT, 0, 0);
        }
        None => (),
    }
}
fn row_for_id(f: &Fly, id: usize) -> Option<&Row> {
    if let Some(i) = id.checked_sub(SUBMENU_FIRST) {
        return f.submenu.as_ref()?.rows.get(i);
    }
    f.rows.get(f.start.checked_add(id.checked_sub(FIRST)?)?)
}

unsafe fn timer() {
    let mut dismiss_submenu = false;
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
        if !f.page.is_menu() {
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
        }
        let (mut a, mut b) = (RECT::default(), RECT::default());
        let bridge = GetWindowRect(f.badge, &mut a) != 0
            && GetWindowRect(f.hwnd, &mut b) != 0
            && pt.x >= a.left.max(b.left)
            && pt.x < a.right.min(b.right)
            && pt.y >= b.bottom
            && pt.y < a.top;
        let mut in_submenu = false;
        if let Some(submenu) = &f.submenu {
            in_submenu = hit == submenu.hwnd || IsChild(submenu.hwnd, hit) != 0;
            let (mut trigger, mut popup) = (RECT::default(), RECT::default());
            let crossing = GetWindowRect(submenu.trigger, &mut trigger) != 0
                && GetWindowRect(submenu.hwnd, &mut popup) != 0
                && pt.x >= trigger.right.min(popup.right)
                && pt.x < trigger.left.max(popup.left)
                && pt.y >= trigger.top.min(popup.top)
                && pt.y < trigger.bottom.max(popup.bottom);
            dismiss_submenu = !in_submenu && !crossing && hit != submenu.trigger;
        }
        let inside = in_fly || hit == f.badge || bridge || in_submenu;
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
        // Keep mouse input available when activation is denied. Poll as a
        // fallback when deactivation didn't identify the new active window.
        if f.was_active {
            if f.contains_window(GetForegroundWindow()) {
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
            || (!f.page.is_menu() && !f.hold && f.outside >= 4)
    });
    if quit {
        close();
    } else if dismiss_submenu {
        close_submenu();
    }
}
pub(super) unsafe fn pretranslate(msg: &MSG) -> bool {
    if msg.message != WM_KEYDOWN {
        return false;
    }
    let Some((h, page, start)) =
        FLY.with(|v| v.borrow().as_ref().map(|f| (f.hwnd, f.page, f.start)))
    else {
        return false;
    };
    if msg.hwnd != h && IsChild(h, msg.hwnd) == 0 {
        return false;
    }
    let key = msg.wParam as u16;
    if key == VK_ESCAPE {
        close();
        return true;
    }
    close_submenu();
    if page.is_menu() && matches!(key, VK_LEFT | VK_RIGHT) {
        menu_input(null_mut(), true);
        if key == VK_LEFT && page == Page::Placement && start == 0 {
            fire(FIRST);
        } else if key == VK_RIGHT
            && page == Page::Context
            && FLY.with(|v| {
                v.borrow().as_ref().is_some_and(|f| {
                    let id = GetDlgCtrlID(GetFocus()) as usize;
                    id.checked_sub(FIRST)
                        .and_then(|i| f.rows.get(f.start + i))
                        .is_some_and(|r| matches!(r.action, Action::PlacementMenu))
                })
            })
        {
            fire(GetDlgCtrlID(GetFocus()) as usize);
        }
        return true;
    }
    if matches!(
        key,
        VK_TAB | VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT | VK_HOME | VK_END
    ) {
        let back =
            matches!(key, VK_UP | VK_LEFT) || (key == VK_TAB && GetKeyState(VK_SHIFT as i32) < 0);
        let next = FLY.with(|v| {
            let state = v.borrow();
            let buttons = &state.as_ref()?.children;
            let i = buttons.iter().position(|b| *b == GetFocus());
            match (key, i) {
                (VK_HOME, _) => buttons.first(),
                (VK_END, _) => buttons.last(),
                (_, None) if back => buttons.last(),
                (_, None) => buttons.first(),
                (_, Some(i)) => {
                    buttons.get((i + if back { buttons.len() - 1 } else { 1 }) % buttons.len())
                }
            }
            .copied()
        });
        menu_input(null_mut(), true);
        if let Some(next) = next {
            SetFocus(next);
        }
        FLY.with(|v| {
            if let Some(f) = v.borrow_mut().as_mut() {
                f.hold = true
            }
        });
        return true;
    }
    if key == VK_RETURN {
        menu_input(null_mut(), true);
        let id = GetDlgCtrlID(GetFocus());
        if id > 0 {
            fire(id as usize);
        }
        return true;
    }
    if page.is_menu() && key == VK_SPACE {
        menu_input(null_mut(), true);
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
                    let menu = f.page.is_menu();
                    let frame = f
                        .submenu
                        .as_ref()
                        .filter(|s| s.hwnd == h)
                        .map_or(f.frame, |s| s.frame);
                    corners::paint_background(dc, r, frame, f.dpi, f.colors.bg, f.colors.border);
                    if let Some(top) = f.separator.filter(|_| h == f.hwnd) {
                        let line = RECT {
                            left: u(12),
                            top,
                            right: r.right - u(12),
                            bottom: top + u(1),
                        };
                        fill(dc, &line, f.colors.border);
                    }
                    if !menu {
                        r.left = u(18);
                        r.top = u(5);
                        r.bottom = u(32);
                        label(
                            dc,
                            tr!("ПРОФИЛИ ЗАПУСКА", "LAUNCH PROFILES"),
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
                    let menu = f.page.is_menu();
                    let focus = d.itemState & ODS_FOCUS != 0 && (!menu || f.keyboard);
                    let pressed = d.itemState & ODS_SELECTED != 0;
                    let hot = if menu {
                        f.hot == d.hwndItem
                    } else {
                        let mut pt = POINT::default();
                        GetCursorPos(&mut pt) != 0 && WindowFromPoint(pt) == d.hwndItem
                    };
                    let p = f.colors;
                    let r = d.rcItem;
                    let row = row_for_id(f, id);
                    let marker = row.and_then(|r| r.marker);
                    let expanded = f.submenu.as_ref().is_some_and(|s| s.trigger == d.hwndItem);
                    let active = hot || focus || pressed || expanded;
                    fill(d.hDC, &r, p.bg);
                    if active {
                        let border = corners::focus_border(
                            focus,
                            p.active,
                            if menu && pressed { p.accent } else { p.active },
                            p.accent,
                            p.selected,
                        );
                        corners::control(d.hDC, r, f.dpi, p.bg, p.active, border);
                    }
                    let (name, ico) =
                        row.map(|r| (r.name.as_str(), r.icon))
                            .unwrap_or(if id == PREV {
                                (tr!("Назад", "Back"), "\u{E72B}")
                            } else {
                                (tr!("Далее", "Next"), "\u{E72A}")
                            });
                    let trailing = if row.is_some_and(|r| matches!(r.action, Action::PlacementMenu))
                    {
                        "\u{E76C}"
                    } else {
                        ""
                    };
                    let icon_box = RECT {
                        left: r.left + u(8),
                        right: r.left + u(30),
                        ..r
                    };
                    if !ico.is_empty() {
                        label(
                            d.hDC,
                            ico,
                            icon_box,
                            f.symbols,
                            if active {
                                p.selected
                            } else if menu && marker.is_none() {
                                p.text
                            } else {
                                p.accent
                            },
                            DT_CENTER,
                        );
                    }
                    label(
                        d.hDC,
                        name,
                        RECT {
                            left: r.left + u(34),
                            right: r.right
                                - u(if !menu && marker.is_some() {
                                    73
                                } else if !trailing.is_empty() {
                                    33
                                } else {
                                    8
                                }),
                            ..r
                        },
                        f.font,
                        if active { p.selected } else { p.text },
                        DT_LEFT,
                    );
                    if !trailing.is_empty() {
                        label(
                            d.hDC,
                            trailing,
                            RECT {
                                left: r.right - u(30),
                                right: r.right - u(8),
                                ..r
                            },
                            f.symbols,
                            p.selected,
                            DT_CENTER,
                        );
                    } else if let Some(marker) = marker.filter(|_| !menu) {
                        label(
                            d.hDC,
                            marker,
                            RECT {
                                left: r.right - u(70),
                                right: r.right - u(9),
                                ..r
                            },
                            f.header_font,
                            if active { p.selected } else { p.muted },
                            DT_RIGHT,
                        );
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
            if v.borrow()
                .as_ref()
                .is_some_and(|f| f.hwnd == h && f.page.is_menu())
            {
                MA_ACTIVATE as isize
            } else {
                MA_NOACTIVATE as isize
            }
        }),
        WM_ACTIVATE => {
            if (wp & 0xffff) == WA_INACTIVE as usize {
                if lp != 0
                    && FLY.with(|v| {
                        v.borrow().as_ref().is_some_and(|f| {
                            f.was_active && f.contains_window(h) && !f.contains_window(lp as HWND)
                        })
                    })
                {
                    PostMessageW(h, WM_CLOSE, 0, 0);
                }
            } else if GetForegroundWindow() == h {
                FLY.with(|v| {
                    if let Some(f) = v
                        .borrow_mut()
                        .as_mut()
                        .filter(|f| f.page.is_menu() && f.contains_window(h))
                    {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_profile_icon_keeps_the_primary_marker_and_default_fallback() {
        let config = Config {
            primary: Some(1),
            profiles: vec![
                Profile {
                    id: 1,
                    name: "Работа".into(),
                    apps: vec![],
                    icon: ProfileIcon::Code,
                },
                Profile {
                    id: 2,
                    name: "Игры".into(),
                    apps: vec![],
                    icon: ProfileIcon::Default,
                },
            ],
            ..Config::default()
        };
        let rows = make_rows(&config, Page::Profiles);
        assert_eq!(rows[0].icon, profile_icons::glyph(ProfileIcon::Code));
        assert_eq!(rows[0].marker, Some(tr!("Основной", "Main")));
        assert!(matches!(rows[0].action, Action::Profile(1)));
        assert_eq!(rows[1].icon, "\u{E768}");
        assert_eq!(rows[1].marker, None);
    }
}
