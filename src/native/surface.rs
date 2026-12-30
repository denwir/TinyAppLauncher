//! Taskbar flyouts are our own tool windows, never children of Explorer. Native button
//! children retain MSAA/UIA names even though their chrome is drawn by the app.
use super::*;
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::Controls::{
    InitCommonControlsEx, DRAWITEMSTRUCT, ICC_WIN95_CLASSES, INITCOMMONCONTROLSEX, ODS_FOCUS,
    ODS_SELECTED, TOOLTIPS_CLASSW, TTF_IDISHWND, TTF_SUBCLASS, TTF_TRANSPARENT, TTM_ADDTOOLW,
    TTM_SETMAXTIPWIDTH, TTS_NOPREFIX, TTTOOLINFOW,
};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
#[derive(Clone, Copy)]
pub(super) enum Action {
    Profiles,
    Picker,
    ContextMenu,
    PlacementMenu,
    Placement(WidgetPlacement),
    LayoutMenu,
    Layout(ProfileLayout),
    About,
    Exit,
    Profile(u64),
}
impl Action {
    fn opens_submenu(self) -> bool {
        matches!(self, Self::PlacementMenu | Self::LayoutMenu)
    }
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
    rows: Vec<Row>,
}
#[derive(Clone, Copy)]
struct ProfilePress {
    row: HWND,
    generation: u64,
    start: usize,
    foreground: HWND,
    started: Instant,
}

impl ProfilePress {
    fn matches(
        self,
        row: HWND,
        generation: u64,
        start: usize,
        foreground: HWND,
        now: Instant,
    ) -> bool {
        self.row == row
            && self.generation == generation
            && self.start == start
            && self.foreground == foreground
            && now.saturating_duration_since(self.started) <= Duration::from_secs(2)
    }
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
    press: Option<ProfilePress>,
    down: bool,
    hold: bool,
    keyboard: bool,
    was_active: bool,
    previous_foreground: HWND,
    inactive_ticks: u8,
    placement: WidgetPlacement,
    profile_layout: ProfileLayout,
    columns: usize,
    grid: bool,
    tooltip: HWND,
    tooltip_labels: Vec<Vec<u16>>,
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
    static NEXT: RefCell<Option<QueuedAction>> = const {RefCell::new(None)};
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
    tile: u32,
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
            tile: GetSysColor(COLOR_WINDOW),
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
            tile: rgb(29, 41, 59),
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
            tile: rgb(255, 255, 255),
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
    Layout,
}
impl Page {
    fn is_menu(self) -> bool {
        self != Self::Profiles
    }

    fn separator_before(self) -> usize {
        match self {
            Self::Context => 4,
            Self::Placement | Self::Layout => 1,
            Self::Profiles => usize::MAX,
        }
    }
}

fn make_rows(c: &Config, layout: ProfileLayout, page: Page) -> Vec<Row> {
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
            r(
                tr!("Редактировать профили", "Edit profiles"),
                "\u{E8FD}",
                Action::Profiles,
            ),
            r(
                tr!("Панель запуска", "Launch panel"),
                "\u{E768}",
                Action::Picker,
            ),
            r(
                tr!("Положение виджета", "Widget placement"),
                "\u{E740}",
                Action::PlacementMenu,
            ),
            r(
                localize(ui::PROFILE_LAYOUT_TITLE),
                "\u{E80A}",
                Action::LayoutMenu,
            ),
            r(tr!("О программе", "About"), "\u{E946}", Action::About),
            r(tr!("Выход", "Exit"), "\u{E8BB}", Action::Exit),
        ];
    }
    if matches!(page, Page::Placement | Page::Layout) {
        return std::iter::once(r(tr!("Назад", "Back"), "\u{E72B}", Action::ContextMenu))
            .chain(page.choices(c.widget_placement, layout))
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
fn choice_row(action: Action, name: Text, selected: bool) -> Row {
    Row {
        name: localize(name).into(),
        icon: if selected { "\u{E73E}" } else { "" },
        marker: selected.then_some(tr!("Выбрано", "Selected")),
        action,
    }
}

impl Page {
    fn choices(self, placement: WidgetPlacement, layout: ProfileLayout) -> Vec<Row> {
        if self == Self::Layout {
            ui::PROFILE_LAYOUTS
                .map(|(value, name)| choice_row(Action::Layout(value), name, value == layout))
                .into()
        } else {
            ui::PLACEMENTS
                .map(|(value, name)| choice_row(Action::Placement(value), name, value == placement))
                .into()
        }
    }

    fn for_menu(action: Action) -> Self {
        match action {
            Action::Picker => Self::Profiles,
            Action::PlacementMenu => Self::Placement,
            Action::LayoutMenu => Self::Layout,
            _ => Self::Context,
        }
    }
}

pub(super) fn idle() -> bool {
    NEXT.with(|n| n.try_borrow().is_ok_and(|v| v.is_none()))
        && FLY.with(|v| v.try_borrow().is_ok_and(|state| state.is_none()))
}

// WinEvent delivery can reenter a native input handler. A synchronous
// foreground rebind is permitted only when taking these cells is safe.
pub(super) fn can_reset_intent() -> bool {
    NEXT.with(|n| n.try_borrow_mut().is_ok()) && FLY.with(|f| f.try_borrow_mut().is_ok())
}
/// A keyboard-activated (or already active) existing flyout may itself
/// become foreground. Preserve only this exact own surface, not any window
/// of this process or an old external selection.
pub(super) unsafe fn owns_active_foreground(fg: HWND) -> bool {
    !fg.is_null()
        && GetForegroundWindow() == fg
        && crate::placement::pid(fg) == GetCurrentProcessId()
        && GetAncestor(fg, GA_ROOT) == fg
        && FLY.with(|v| {
            v.try_borrow().is_ok_and(|v| {
                v.as_ref()
                    .is_some_and(|f| f.hwnd == fg && (f.keyboard || f.was_active))
            })
        })
}

pub(super) unsafe fn close() {
    NEXT.with(|n| *n.borrow_mut() = None);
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
        if !f.tooltip.is_null() {
            DestroyWindow(f.tooltip);
        }
        if let Some(submenu) = f.submenu {
            DestroyWindow(submenu.hwnd);
        }
        DestroyWindow(f.hwnd);
        DeleteObject(f.font);
        DeleteObject(f.header_font);
        DeleteObject(f.symbols);
    }
}
pub(super) struct QueuedAction {
    pub action: Action,
    pub keyboard: bool,
    pub guard: Option<RunGuard<'static>>,
    generation: u64,
}
impl QueuedAction {
    fn current(self, generation: u64, dirty: bool) -> Option<Self> {
        (self.generation == generation && !dirty).then_some(self)
    }
}
pub(super) fn take_action() -> Option<QueuedAction> {
    NEXT.with(|n| n.borrow_mut().take())?.current(
        EPOCH.load(Ordering::Acquire),
        DIRTY_GEOMETRY.load(Ordering::Acquire),
    )
}

/// Retain only the paint of the same already open picker/menu during a
/// bounded reciprocal order race. No old press or queued launch survives.
pub(super) fn pause_for_native_settle(
    generation: u64,
    anchor: Slot,
    badge: HWND,
    deadline: Instant,
) -> bool {
    NEXT.with(|n| *n.borrow_mut() = None);
    FLY.with(|v| {
        let Ok(mut state) = v.try_borrow_mut() else {
            return false;
        };
        if let Some(f) = state.as_mut() {
            if f.gen != generation
                || f.anchor != anchor
                || f.badge != badge
                || f.submenu.is_some()
                || f.recheck_deadline.is_some()
            {
                return false;
            }
            let pressed = f.press.take().map(|p| p.row);
            f.recheck_deadline = Some(deadline);
            if let Some(row) = pressed {
                unsafe {
                    InvalidateRect(row, null(), 0);
                }
            }
        }
        true
    })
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
    let Some((parent, dpi, font, page, rows, colors)) = FLY.with(|v| {
        let state = v.borrow();
        let f = state.as_ref()?;
        let action = row_for_id(f, GetDlgCtrlID(trigger) as usize)?.action;
        if f.page == Page::Context
            && f.hot == trigger
            && f.submenu.is_none()
            && f.gen == EPOCH.load(Ordering::Acquire)
            && !DIRTY_GEOMETRY.load(Ordering::Acquire)
            && f.recheck_deadline.is_none()
            && action.opens_submenu()
        {
            let page = Page::for_menu(action);
            Some((
                f.hwnd,
                f.dpi,
                f.font,
                page,
                page.choices(f.placement, f.profile_layout),
                f.colors,
            ))
        } else {
            None
        }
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
    let width = px(182, dpi);
    let inset = px(6, dpi);
    let row_height = px(28, dpi);
    let gap = px(2, dpi);
    let height = 2 * inset + row_height * rows.len() as i32 + px(22, dpi);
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
        w(if page == Page::Layout {
            localize(ui::PROFILE_LAYOUT_TITLE)
        } else {
            tr!("Положение виджета", "Widget placement")
        })
        .as_ptr(),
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
                                .is_some_and(|r| r.action.opens_submenu())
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

// The native button gives its normal accessible name and appearance. A
// pointer launch, however, requires a real press/release on this exact row,
// not merely a WM_COMMAND/BN_CLICKED containing a numeric control id.
unsafe fn picker_anchor_current(f: &Fly) -> bool {
    let foreground = GetForegroundWindow();
    !f.page.is_menu()
        && f.gen == EPOCH.load(Ordering::Acquire)
        && f.recheck_deadline.is_none()
        && LAST_FRAME.get().is_some_and(|frame| frame.slot == f.anchor)
        && badge_anchor_current(f.badge)
        && IsWindowVisible(f.hwnd) != 0
        && GetAncestor(f.hwnd, GA_ROOT) == f.hwnd
        && (foreground == f.previous_foreground || f.contains_window(foreground))
}

unsafe fn picker_row_current(f: &Fly, row: HWND) -> bool {
    f.children.contains(&row)
        && IsWindowVisible(row) != 0
        && IsWindowEnabled(row) != 0
        && GetParent(row) == f.hwnd
        && GetAncestor(row, GA_ROOT) == f.hwnd
        && row_for_id(f, GetDlgCtrlID(row) as usize)
            .is_some_and(|r| matches!(r.action, Action::Profile(_)))
        && picker_anchor_current(f)
}

unsafe fn picker_row_hit(row: HWND) -> bool {
    let mut point = POINT::default();
    let message = GetMessagePos();
    let queued = POINT {
        x: message as i16 as i32,
        y: (message >> 16) as i16 as i32,
    };
    GetCursorPos(&mut point) != 0 && WindowFromPoint(point) == row && WindowFromPoint(queued) == row
}

unsafe extern "system" fn picker_button_proc(
    h: HWND,
    m: u32,
    wp: usize,
    lp: isize,
    id: usize,
    _: usize,
) -> isize {
    if !matches!(
        m,
        WM_MOUSEACTIVATE
            | WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_LBUTTONDBLCLK
            | WM_MOUSELEAVE
            | WM_CANCELMODE
            | WM_CAPTURECHANGED
            | WM_NCDESTROY
    ) {
        return DefSubclassProc(h, m, wp, lp);
    }
    let profile = FLY.with(|v| {
        v.borrow().as_ref().is_some_and(|f| {
            f.children.contains(&h)
                && row_for_id(f, GetDlgCtrlID(h) as usize)
                    .is_some_and(|r| matches!(r.action, Action::Profile(_)))
        })
    });
    if m == WM_NCDESTROY {
        RemoveWindowSubclass(h, Some(picker_button_proc), id);
    }
    if !profile {
        return DefSubclassProc(h, m, wp, lp);
    }
    match m {
        WM_MOUSEACTIVATE => {
            if FLY.with(|v| {
                v.borrow().as_ref().is_some_and(|f| {
                    let mut point = POINT::default();
                    picker_row_current(f, h)
                        && GetCursorPos(&mut point) != 0
                        && WindowFromPoint(point) == h
                        && lp as u16 == HTCLIENT as u16
                        && (lp >> 16) as u16 == WM_LBUTTONDOWN as u16
                })
            }) {
                MA_NOACTIVATE as isize
            } else {
                MA_NOACTIVATEANDEAT as isize
            }
        }
        WM_LBUTTONDOWN => {
            FLY.with(|v| {
                if let Some(f) = v.borrow_mut().as_mut() {
                    f.press = None;
                    if picker_row_current(f, h)
                        && picker_row_hit(h)
                        && GetAsyncKeyState(VK_LBUTTON as i32) < 0
                    {
                        let mut track = TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: h,
                            dwHoverTime: 0,
                        };
                        if TrackMouseEvent(&mut track) != 0 {
                            f.press = Some(ProfilePress {
                                row: h,
                                generation: f.gen,
                                start: f.start,
                                foreground: GetForegroundWindow(),
                                started: Instant::now(),
                            });
                            InvalidateRect(h, null(), 0);
                        }
                    }
                }
            });
            0
        }
        WM_LBUTTONUP => {
            let selected = FLY.with(|v| {
                let mut state = v.borrow_mut();
                let f = state.as_mut()?;
                let press = f.press.take()?;
                (press.matches(h, f.gen, f.start, GetForegroundWindow(), Instant::now())
                    && GetAsyncKeyState(VK_LBUTTON as i32) >= 0
                    && GetAsyncKeyState(VK_ESCAPE as i32) == 0
                    && picker_row_current(f, h)
                    && picker_row_hit(h))
                .then(|| GetDlgCtrlID(h) as usize)
            });
            if let Some(selected) = selected {
                fire(selected, true);
            } else {
                InvalidateRect(h, null(), 0);
            }
            0
        }
        WM_MOUSELEAVE | WM_CANCELMODE | WM_CAPTURECHANGED | WM_LBUTTONDBLCLK | WM_NCDESTROY => {
            FLY.with(|v| {
                if let Some(f) = v.borrow_mut().as_mut() {
                    if f.press.is_some_and(|p| p.row == h) {
                        f.press = None;
                        InvalidateRect(h, null(), 0);
                    }
                }
            });
            if m == WM_LBUTTONDBLCLK {
                0
            } else {
                DefSubclassProc(h, m, wp, lp)
            }
        }
        _ => DefSubclassProc(h, m, wp, lp),
    }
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
        let installed = if menu {
            SetWindowSubclass(b, Some(menu_button_proc), 1, 0)
        } else {
            SetWindowSubclass(b, Some(picker_button_proc), 1, 0)
        };
        if installed == 0 {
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
        let mut state = v.borrow_mut();
        let f = state.as_mut()?;
        f.press = None;
        Some((
            std::mem::take(&mut f.children),
            std::mem::replace(&mut f.tooltip, null_mut()),
            std::mem::take(&mut f.tooltip_labels),
        ))
    });
    if let Some((buttons, tooltip, _labels)) = prev {
        if !tooltip.is_null() {
            DestroyWindow(tooltip);
        }
        for b in buttons {
            DestroyWindow(b);
        }
    }
    let specs = FLY.with(|v| {
        let v = v.borrow();
        let f = v.as_ref()?;
        let u = |n| px(n, f.dpi);
        let mut client = RECT::default();
        GetClientRect(f.hwnd, &mut client);
        let menu = f.page.is_menu();
        let inset = u(if menu { 6 } else { 9 });
        let row_height = u(if menu {
            28
        } else if f.grid {
            80
        } else {
            35
        });
        let mut top = if menu { inset } else { u(34) };
        let mut out = vec![];
        for (i, row) in f.rows.iter().skip(f.start).take(f.capacity).enumerate() {
            if i == f.page.separator_before() {
                if let Some(line) = f.separator {
                    top = line + u(4);
                }
            }
            let column = (i % f.columns) as i32;
            let columns = f.columns as i32;
            let width = client.right - 2 * inset;
            let rect = RECT {
                left: inset + width * column / columns,
                right: inset + width * (column + 1) / columns - if f.grid { u(4) } else { 0 },
                top,
                bottom: top + row_height - if f.grid { u(4) } else { 0 },
            };
            out.push((FIRST + i, row.accessible_name(), rect));
            if (i + 1) % f.columns == 0 || f.start + i + 1 == f.rows.len() {
                top += row_height;
            }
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
    let first = bs.first().copied();
    FLY.with(|v| {
        if let Some(f) = v.borrow_mut().as_mut() {
            f.children = bs;
        }
    });
    grid_tooltips();
    if GetForegroundWindow() == h {
        if let Some(first) = first {
            SetFocus(first);
        }
    }
}

unsafe fn grid_tooltips() {
    let Some((h, dpi, mut tools)) = FLY.with(|v| {
        let state = v.borrow();
        let f = state.as_ref().filter(|f| f.grid)?;
        let dc = GetDC(f.hwnd);
        if dc.is_null() {
            return None;
        }
        let previous = SelectObject(dc, f.font);
        let tools: Vec<_> = f
            .children
            .iter()
            .filter_map(|&button| {
                let row = row_for_id(f, GetDlgCtrlID(button) as usize)?;
                let name = w(&row.name);
                let mut size = SIZE::default();
                let mut rect = RECT::default();
                (GetClientRect(button, &mut rect) != 0
                    && GetTextExtentPoint32W(dc, name.as_ptr(), (name.len() - 1) as i32, &mut size)
                        != 0
                    && size.cx > rect.right - px(4, f.dpi) * 2)
                    .then_some((button, name))
            })
            .collect();
        SelectObject(dc, previous);
        ReleaseDC(f.hwnd, dc);
        (!tools.is_empty()).then_some((f.hwnd, f.dpi, tools))
    }) else {
        return;
    };
    if InitCommonControlsEx(&INITCOMMONCONTROLSEX {
        dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
        dwICC: ICC_WIN95_CLASSES,
    }) == 0
    {
        return;
    }
    let tooltip = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_NOACTIVATE,
        TOOLTIPS_CLASSW,
        null(),
        WS_POPUP | TTS_NOPREFIX,
        0,
        0,
        0,
        0,
        h,
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    );
    if tooltip.is_null() {
        return;
    }
    SendMessageW(tooltip, TTM_SETMAXTIPWIDTH, 0, px(296, dpi) as isize);
    for (button, name) in &mut tools {
        let info = TTTOOLINFOW {
            cbSize: size_of::<TTTOOLINFOW>() as u32,
            uFlags: TTF_IDISHWND | TTF_SUBCLASS | TTF_TRANSPARENT,
            hwnd: h,
            uId: *button as usize,
            lpszText: name.as_mut_ptr(),
            ..Default::default()
        };
        SendMessageW(tooltip, TTM_ADDTOOLW, 0, &info as *const _ as isize);
    }
    FLY.with(|v| {
        if let Some(f) = v.borrow_mut().as_mut() {
            f.tooltip = tooltip;
            f.tooltip_labels = tools.into_iter().map(|(_, name)| name).collect();
        }
    });
}
pub(super) unsafe fn open(
    badge: HWND,
    c: &Config,
    layout: ProfileLayout,
    menu: bool,
    keyboard: bool,
) {
    // A context request replaces the hover picker, never the other way round.
    // Repeated/separately synthesized context requests must not toggle the menu.
    if FLY.with(|v| {
        v.borrow()
            .as_ref()
            .is_some_and(|f| f.page.is_menu() || (!menu && !keyboard))
    }) {
        return;
    }
    show(
        badge,
        c,
        layout,
        if menu { Page::Context } else { Page::Profiles },
        keyboard,
    );
}

pub(super) unsafe fn open_menu_page(
    badge: HWND,
    c: &Config,
    layout: ProfileLayout,
    action: Action,
    keyboard: bool,
) {
    show(badge, c, layout, Page::for_menu(action), keyboard);
}

unsafe fn show(badge: HWND, c: &Config, layout: ProfileLayout, page: Page, keyboard: bool) {
    close();
    // Discard a previous Escape transition; do not open under a held key.
    if GetAsyncKeyState(VK_ESCAPE as i32) < 0 {
        return;
    }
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
    let rows = make_rows(c, layout, page);
    let room = (anchor.top - mi.rcWork.top - u(12)).min(mi.rcWork.bottom - mi.rcWork.top);
    let grid = !menu && !c.profiles.is_empty() && layout == ProfileLayout::Grid;
    let work_width = mi.rcWork.right - mi.rcWork.left;
    let width = if grid {
        u(296).min(work_width)
    } else {
        u(if menu { 246 } else { 296 })
    };
    let inset = u(if menu { 6 } else { 9 });
    let head = if matches!(page, Page::Placement | Page::Layout) {
        u(28)
    } else if menu {
        inset
    } else {
        u(34)
    };
    let row_height = u(if menu {
        28
    } else if grid {
        80
    } else {
        35
    });
    let columns = if grid {
        (((width - 2 * inset) / u(86)).clamp(1, 3) as usize).min(rows.len())
    } else {
        1
    };
    let capacity = if grid {
        let visible = ((room - head - inset) / row_height).clamp(0, 10) as usize;
        if rows.len().div_ceil(columns) <= visible {
            rows.len()
        } else {
            let visible = ((room - head - inset - u(32)) / row_height).clamp(0, 10) as usize;
            if visible == 0 {
                return;
            }
            visible * columns
        }
    } else if menu && head + row_height * rows.len() as i32 + inset + u(4) * 2 <= room {
        rows.len()
    } else {
        ((room - head - u(50)) / row_height).clamp(1, 10) as usize
    };
    let separator = (menu && rows.len() <= capacity)
        .then(|| head + row_height * page.separator_before() as i32 + u(4));
    let height = head
        + row_height * rows.len().min(capacity).div_ceil(columns) as i32
        + inset
        + if separator.is_some() { u(4) * 2 } else { 0 }
        + if rows.len() > capacity { u(32) } else { 0 };
    if height > room || width > work_width || (grid && width < u(86) + 2 * inset) {
        return;
    }
    let initial = if keyboard && matches!(page, Page::Placement | Page::Layout) {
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
    let activate = keyboard;
    let h = CreateWindowExW(
        WS_EX_TOOLWINDOW
            | WS_EX_TOPMOST
            | if menu || activate {
                0
            } else {
                WS_EX_NOACTIVATE
            },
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
        typography::font(
            typography::TEXT,
            if grid { 12 } else { 14 },
            FW_NORMAL as i32,
            dpi,
        )
    };
    let header = typography::font(typography::TEXT, 11, FW_BOLD as i32, dpi);
    let symbols = if menu {
        typography::font(typography::SYMBOLS, 14, FW_NORMAL as i32, dpi)
    } else {
        typography::font(
            typography::SYMBOLS,
            if grid { 26 } else { 16 },
            FW_NORMAL as i32,
            dpi,
        )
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
            press: None,
            down: (GetAsyncKeyState(VK_LBUTTON as i32) | GetAsyncKeyState(VK_RBUTTON as i32)) < 0,
            hold: false,
            keyboard,
            was_active: false,
            previous_foreground: GetForegroundWindow(),
            inactive_ticks: 0,
            placement: c.widget_placement,
            profile_layout: layout,
            columns,
            grid,
            tooltip: null_mut(),
            tooltip_labels: vec![],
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
    if activate && SetForegroundWindow(h) != 0 && GetForegroundWindow() == h {
        FLY.with(|v| {
            if let Some(f) = v.borrow_mut().as_mut() {
                f.was_active = true;
                f.hold = keyboard;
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
unsafe fn fire(id: usize, profile_gesture: bool) {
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
        row_for_id(f, id)
            .filter(|r| !matches!(r.action, Action::Profile(_)) || profile_gesture)
            .map(|r| Some((r.action, f.keyboard)))
    });
    match act {
        Some(None) => children(),
        Some(Some((action, keyboard))) => {
            // Atomically admit a real gesture here, before posting to the host
            // or running an independent proof. A busy click is never queued
            // for a launch that might become free later. Non-profile actions
            // do not reserve the run gate.
            let guard = if matches!(action, Action::Profile(_)) {
                GATE.try_enter()
            } else {
                None
            };
            dismiss(matches!(action, Action::Placement(_) | Action::Layout(_)));
            NEXT.with(|n| {
                *n.borrow_mut() = Some(QueuedAction {
                    action,
                    generation: current,
                    keyboard,
                    guard,
                })
            });
            if PostMessageW(MAIN.load(Ordering::Acquire) as HWND, SELECT, 0, 0) == 0 {
                NEXT.with(|n| *n.borrow_mut() = None);
            }
        }
        None => (),
    }
}

unsafe fn scroll_grid(delta: i16) {
    let changed = FLY.with(|v| {
        let mut state = v.borrow_mut();
        let Some(f) = state.as_mut().filter(|f| {
            f.grid
                && f.gen == EPOCH.load(Ordering::Acquire)
                && !DIRTY_GEOMETRY.load(Ordering::Acquire)
                && f.recheck_deadline.is_none()
        }) else {
            return false;
        };
        let old = f.start;
        if delta > 0 {
            f.start = f.start.saturating_sub(f.columns);
        } else if delta < 0 && f.start + f.capacity < f.rows.len() {
            f.start += f.columns;
        }
        old != f.start
    });
    if changed {
        children();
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
        if !f.page.is_menu()
            && !(external_reorder::retains_picker()
                && f.recheck_deadline.is_some_and(|d| Instant::now() < d))
            && !picker_anchor_current(f)
        {
            return true;
        }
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
            || GetAsyncKeyState(VK_ESCAPE as i32) != 0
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
    let Some((h, page, start, grid)) = FLY.with(|v| {
        v.borrow()
            .as_ref()
            .map(|f| (f.hwnd, f.page, f.start, f.grid))
    }) else {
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
    if grid && matches!(key, VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT) {
        let next = FLY.with(|v| {
            let mut state = v.borrow_mut();
            let f = state.as_mut()?;
            if f.gen != EPOCH.load(Ordering::Acquire)
                || DIRTY_GEOMETRY.load(Ordering::Acquire)
                || f.recheck_deadline.is_some()
            {
                return None;
            }
            let id = GetDlgCtrlID(GetFocus()) as usize;
            let index = f.start + id.saturating_sub(FIRST);
            let next = grid_neighbor(index, f.columns, f.rows.len(), key)?;
            let old = f.start;
            if next < f.start {
                f.start -= f.columns;
            } else if next >= f.start + f.capacity {
                f.start += f.columns;
            }
            Some((FIRST + next - f.start, old != f.start))
        });
        if let Some((id, changed)) = next {
            if changed {
                children();
            }
            let button = GetDlgItem(h, id as i32);
            if !button.is_null() {
                SetFocus(button);
            }
        }
        return true;
    }
    close_submenu();
    if page.is_menu() && matches!(key, VK_LEFT | VK_RIGHT) {
        menu_input(null_mut(), true);
        if key == VK_LEFT && matches!(page, Page::Placement | Page::Layout) && start == 0 {
            fire(FIRST, false);
        } else if key == VK_RIGHT
            && page == Page::Context
            && FLY.with(|v| {
                v.borrow().as_ref().is_some_and(|f| {
                    let id = GetDlgCtrlID(GetFocus()) as usize;
                    id.checked_sub(FIRST)
                        .and_then(|i| f.rows.get(f.start + i))
                        .is_some_and(|r| r.action.opens_submenu())
                })
            })
        {
            fire(GetDlgCtrlID(GetFocus()) as usize, false);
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
    if key == VK_RETURN || (!page.is_menu() && key == VK_SPACE) {
        menu_input(null_mut(), true);
        let focus = GetFocus();
        let id = GetDlgCtrlID(focus);
        let profile_gesture = FLY.with(|v| {
            v.borrow()
                .as_ref()
                .is_some_and(|f| GetForegroundWindow() == f.hwnd && picker_row_current(f, focus))
        });
        if id > 0 {
            fire(id as usize, profile_gesture);
        }
        return true;
    }
    if page.is_menu() && key == VK_SPACE {
        menu_input(null_mut(), true);
    }
    false
}

fn grid_neighbor(index: usize, columns: usize, count: usize, key: u16) -> Option<usize> {
    let next = match key {
        VK_LEFT if !index.is_multiple_of(columns) => index - 1,
        VK_RIGHT if index % columns + 1 < columns => index + 1,
        VK_UP => index.checked_sub(columns)?,
        VK_DOWN if (index / columns + 1) * columns < count => (index + columns).min(count - 1),
        _ => return None,
    };
    (next < count).then_some(next)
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
                    if h != f.hwnd || matches!(f.page, Page::Placement | Page::Layout) {
                        let footer = h != f.hwnd;
                        let text = tr!("Выбор применяется сразу", "Changes apply immediately");
                        label(
                            dc,
                            text,
                            RECT {
                                left: u(12),
                                right: r.right - u(8),
                                top: if footer { r.bottom - u(25) } else { u(3) },
                                bottom: if footer { r.bottom - u(3) } else { u(26) },
                            },
                            f.header_font,
                            f.colors.muted,
                            DT_LEFT,
                        );
                    } else if !menu {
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
                    let pressed = d.itemState & ODS_SELECTED != 0
                        || f.press.is_some_and(|p| p.row == d.hwndItem);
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
                    let tile = f.grid && row.is_some();
                    if active || tile {
                        let border = corners::focus_border(
                            focus,
                            p.active,
                            if menu && pressed { p.accent } else { p.active },
                            p.accent,
                            p.selected,
                        );
                        let background = if active { p.active } else { p.tile };
                        let border = if active { border } else { background };
                        corners::control(d.hDC, r, f.dpi, p.bg, background, border);
                    }
                    let (name, ico) =
                        row.map(|r| (r.name.as_str(), r.icon))
                            .unwrap_or(if id == PREV {
                                (tr!("Назад", "Back"), "\u{E72B}")
                            } else {
                                (tr!("Далее", "Next"), "\u{E72A}")
                            });
                    if tile {
                        let foreground = if active { p.selected } else { p.accent };
                        label(
                            d.hDC,
                            ico,
                            RECT {
                                top: r.top + u(12),
                                bottom: r.top + u(43),
                                ..r
                            },
                            f.symbols,
                            foreground,
                            DT_CENTER,
                        );
                        label(
                            d.hDC,
                            name,
                            RECT {
                                left: r.left + u(4),
                                right: r.right - u(4),
                                top: r.top + u(48),
                                ..r
                            },
                            f.font,
                            if active { p.selected } else { p.text },
                            DT_CENTER,
                        );
                        if marker.is_some() {
                            label(
                                d.hDC,
                                "★",
                                RECT {
                                    left: r.right - u(21),
                                    right: r.right - u(4),
                                    bottom: r.top + u(18),
                                    ..r
                                },
                                f.header_font,
                                foreground,
                                DT_CENTER,
                            );
                        }
                        return;
                    }
                    let trailing = if row.is_some_and(|r| r.action.opens_submenu()) {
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
                fire(wp & 0xffff, false);
            }
            0
        }
        WM_TIMER if wp == 1 => {
            timer();
            0
        }
        WM_MOUSEWHEEL => {
            scroll_grid((wp >> 16) as i16);
            0
        }
        WM_LBUTTONDOWN => {
            let first = FLY.with(|v| {
                let mut state = v.borrow_mut();
                let f = state
                    .as_mut()
                    .filter(|f| f.hwnd == h && f.grid && GetForegroundWindow() == h)?;
                f.hold = true;
                f.children.first().copied()
            });
            if let Some(first) = first {
                SetFocus(first);
            }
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
                        .filter(|f| (f.page.is_menu() || f.grid) && f.contains_window(h))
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
    fn reentrant_foreground_reset_cannot_borrow_live_surface_or_queue() {
        assert!(can_reset_intent());
        FLY.with(|f| {
            let _borrow = f.borrow_mut();
            assert!(!can_reset_intent());
        });
        NEXT.with(|n| {
            let _borrow = n.borrow_mut();
            assert!(!can_reset_intent());
        });
        assert!(can_reset_intent());
    }

    #[test]
    fn queued_profile_reservation_is_not_recreated_after_busy_or_stale() {
        static GATE_FIXTURE: RunGate = RunGate::new();
        let admitted = GATE_FIXTURE.try_enter().unwrap();
        let busy = QueuedAction {
            action: Action::Profile(1),
            keyboard: false,
            generation: 7,
            guard: GATE_FIXTURE.try_enter(),
        };
        drop(admitted);
        assert!(busy.current(7, false).unwrap().guard.is_none());
        let stale = QueuedAction {
            action: Action::Profile(1),
            keyboard: false,
            generation: 7,
            guard: GATE_FIXTURE.try_enter(),
        };
        assert!(GATE_FIXTURE.try_enter().is_none());
        assert!(stale.current(8, false).is_none());
        assert!(GATE_FIXTURE.try_enter().is_some());
    }

    #[test]
    fn profile_press_rejects_stale_row_page_generation_foreground_and_time() {
        let start = Instant::now();
        let row = 1usize as HWND;
        let foreground = 2usize as HWND;
        let other = 3usize as HWND;
        let press = ProfilePress {
            row,
            generation: 7,
            start: 5,
            foreground,
            started: start,
        };
        assert!(press.matches(row, 7, 5, foreground, start + Duration::from_secs(2)));
        assert!(!press.matches(other, 7, 5, foreground, start));
        assert!(!press.matches(row, 8, 5, foreground, start));
        assert!(!press.matches(row, 7, 6, foreground, start));
        assert!(!press.matches(row, 7, 5, other, start));
        assert!(!press.matches(row, 7, 5, foreground, start + Duration::from_millis(2001)));
    }

    #[test]
    fn grid_arrows_respect_row_edges_and_the_incomplete_last_row() {
        assert_eq!(grid_neighbor(2, 3, 5, VK_RIGHT), None);
        assert_eq!(grid_neighbor(3, 3, 5, VK_LEFT), None);
        assert_eq!(grid_neighbor(2, 3, 5, VK_DOWN), Some(4));
        assert_eq!(grid_neighbor(4, 3, 5, VK_UP), Some(1));
        assert_eq!(grid_neighbor(4, 3, 5, VK_DOWN), None);
    }

    #[test]
    fn layout_menu_marks_the_saved_choice() {
        let rows = make_rows(&Config::default(), ProfileLayout::Grid, Page::Layout);
        assert!(matches!(
            rows[1].action,
            Action::Layout(ProfileLayout::List)
        ));
        assert!(rows[1].marker.is_none());
        assert!(matches!(
            rows[2].action,
            Action::Layout(ProfileLayout::Grid)
        ));
        assert!(rows[2].marker.is_some());
    }

    #[test]
    fn context_menu_has_a_keyboard_route_to_the_launch_panel() {
        let rows = make_rows(&Config::default(), ProfileLayout::List, Page::Context);
        let picker = rows
            .iter()
            .find(|row| matches!(row.action, Action::Picker))
            .unwrap();
        assert!(Page::for_menu(picker.action) == Page::Profiles);
    }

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
        let rows = make_rows(&config, ProfileLayout::List, Page::Profiles);
        assert_eq!(rows[0].icon, profile_icons::glyph(ProfileIcon::Code));
        assert_eq!(rows[0].marker, Some(tr!("Основной", "Main")));
        assert!(matches!(rows[0].action, Action::Profile(1)));
        assert_eq!(rows[1].icon, "\u{E768}");
        assert_eq!(rows[1].marker, None);
    }
}
