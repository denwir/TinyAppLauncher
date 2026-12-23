//! Short transitions for the startup switch and editor sidebar.
//! Never tick at rest or animate after the controls are hidden.
use super::*;
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};

const TIMER: usize = 0xA917;
const DURATION: Duration = Duration::from_millis(110);
#[derive(Clone, Copy)]
pub(super) struct Tween {
    hwnd: HWND,
    started: Instant,
    from: f32,
    to: f32,
}
impl Tween {
    pub(super) fn new(hwnd: HWND, from: f32, to: f32) -> Self {
        Self {
            hwnd,
            started: Instant::now(),
            from,
            to,
        }
    }

    pub(super) fn finished(self) -> bool {
        self.started.elapsed() >= DURATION
    }

    pub(super) fn value(self) -> f32 {
        let n = (self.started.elapsed().as_secs_f32() / DURATION.as_secs_f32()).clamp(0.0, 1.0);
        let easing = 1.0 - (1.0 - n) * (1.0 - n);
        self.from + (self.to - self.from) * easing
    }
}
pub(super) fn animations_allowed() -> bool {
    ALLOWED.get()
}
thread_local! {
    static CONTROL: Cell<HWND> = const { Cell::new(null_mut()) };
    static ALLOWED: Cell<bool> = const { Cell::new(false) };
    static TWEEN: Cell<Option<Tween>> = const { Cell::new(None) };
    static HOT_BUTTON: Cell<HWND> = const { Cell::new(null_mut()) };
}

pub(in crate::native) unsafe fn attach_button_hover(hwnd: HWND) {
    SetWindowSubclass(hwnd, Some(button_hover_proc), 1, 0);
}

pub(in crate::native) fn button_hovered(hwnd: HWND) -> bool {
    HOT_BUTTON.get() == hwnd
}

unsafe extern "system" fn button_hover_proc(
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    sub_id: usize,
    _: usize,
) -> isize {
    if msg == WM_MOUSEMOVE && !button_hovered(hwnd) {
        let mut tracking = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: hwnd,
            dwHoverTime: 0,
        };
        let mut cursor = POINT::default();
        if IsWindowEnabled(hwnd) != 0
            && GetCursorPos(&mut cursor) != 0
            && WindowFromPoint(cursor) == hwnd
            && TrackMouseEvent(&mut tracking) != 0
        {
            let previous = HOT_BUTTON.replace(hwnd);
            if !previous.is_null() {
                InvalidateRect(previous, null(), 0);
            }
            InvalidateRect(hwnd, null(), 0);
        }
    } else if (matches!(msg, WM_MOUSELEAVE | WM_NCDESTROY)
        || matches!(msg, WM_SHOWWINDOW | WM_ENABLE) && wp == 0)
        && button_hovered(hwnd)
    {
        HOT_BUTTON.set(null_mut());
        InvalidateRect(hwnd, null(), 0);
    }
    if msg == WM_NCDESTROY {
        RemoveWindowSubclass(hwnd, Some(button_hover_proc), sub_id);
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}
pub(super) unsafe fn attach(hwnd: HWND) {
    if SetWindowSubclass(hwnd, Some(proc), 1, 0) != 0 {
        CONTROL.set(hwnd);
    }
}
pub(super) unsafe fn sync_windows_preferences(high_contrast: bool) {
    let mut enabled = 0i32;
    let allowed = !high_contrast
        && SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut enabled as *mut i32).cast(),
            0,
        ) != 0
        && enabled != 0;
    ALLOWED.set(allowed);
    if !allowed {
        if let Some(tween) = TWEEN.take() {
            KillTimer(tween.hwnd, TIMER);
            InvalidateRect(tween.hwnd, null(), 0);
        }
        SIDEBAR.with_borrow_mut(|sidebar| {
            for hover in sidebar {
                hover.stop();
            }
        });
    }
}
pub(super) unsafe fn start(hwnd: HWND, from: bool, to: bool) {
    let previous = progress(from);
    TWEEN.set(None);
    KillTimer(hwnd, TIMER);
    if ALLOWED.get()
        && CONTROL.get() == hwnd
        && IsWindowVisible(hwnd) != 0
        && SetTimer(hwnd, TIMER, 16, None) != 0
    {
        TWEEN.set(Some(Tween {
            hwnd,
            started: Instant::now(),
            from: previous,
            to: f32::from(u8::from(to)),
        }));
    }
}
pub(super) fn progress(on: bool) -> f32 {
    TWEEN
        .get()
        .map_or_else(|| f32::from(u8::from(on)), Tween::value)
}
unsafe extern "system" fn proc(
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    sub_id: usize,
    _: usize,
) -> isize {
    match msg {
        WM_TIMER if wp == TIMER => {
            if IsWindowVisible(hwnd) == 0
                || TWEEN.get().is_none_or(|t| t.started.elapsed() >= DURATION)
            {
                TWEEN.set(None);
                KillTimer(hwnd, TIMER);
            }
            InvalidateRect(hwnd, null(), 0);
            return 0;
        }
        WM_SHOWWINDOW if wp == 0 => {
            TWEEN.set(None);
            KillTimer(hwnd, TIMER);
        }
        WM_NCDESTROY => {
            CONTROL.set(null_mut());
            TWEEN.set(None);
            KillTimer(hwnd, TIMER);
            RemoveWindowSubclass(hwnd, Some(proc), sub_id);
        }
        _ => (),
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}

#[derive(Default)]
struct Hover {
    hwnd: HWND,
    current: Option<u32>,
    fades: Vec<(u32, Tween)>,
}

impl Hover {
    fn amount(&self, row: u32) -> f32 {
        self.fades
            .iter()
            .find(|(index, _)| *index == row)
            .map_or_else(
                || f32::from(u8::from(self.current == Some(row))),
                |(_, fade)| fade.value(),
            )
    }

    unsafe fn stop(&mut self) {
        self.fades.clear();
        if !self.hwnd.is_null() {
            KillTimer(self.hwnd, TIMER);
            InvalidateRect(self.hwnd, null(), 0);
        }
    }

    unsafe fn set(&mut self, next: Option<u32>) {
        if self.current == next {
            return;
        }
        if ALLOWED.get() && SetTimer(self.hwnd, TIMER, 16, None) != 0 {
            let start = Instant::now();
            for (row, to) in self
                .current
                .into_iter()
                .map(|row| (row, 0.0))
                .chain(next.into_iter().map(|row| (row, 1.0)))
            {
                let from = self.amount(row);
                self.fades.retain(|(index, _)| *index != row);
                if from != to {
                    self.fades.push((
                        row,
                        Tween {
                            hwnd: self.hwnd,
                            started: start,
                            from,
                            to,
                        },
                    ));
                }
            }
        } else {
            self.stop();
        }
        self.current = next;
        InvalidateRect(self.hwnd, null(), 0);
    }
}

thread_local! { static SIDEBAR: RefCell<[Hover; 2]> = RefCell::new(Default::default()); }

pub(super) unsafe fn attach_sidebar(list: HWND, general: HWND) {
    for (index, hwnd) in [list, general].into_iter().enumerate() {
        if SetWindowSubclass(hwnd, Some(sidebar_proc), 1, index) != 0 {
            SIDEBAR.with_borrow_mut(|sidebar| sidebar[index].hwnd = hwnd);
        }
    }
}

pub(in super::super) unsafe fn clear_sidebar() {
    SIDEBAR.with_borrow_mut(|sidebar| {
        for hover in sidebar {
            hover.current = None;
            hover.stop();
        }
    });
}

pub(super) fn sidebar_amount(id: usize, row: u32) -> f32 {
    SIDEBAR.with_borrow(|sidebar| sidebar[usize::from(id == GENERAL)].amount(row))
}

unsafe fn sidebar_row(hwnd: HWND, index: usize) -> Option<u32> {
    let mut point = POINT::default();
    let mut client = RECT::default();
    if GetCursorPos(&mut point) == 0
        || WindowFromPoint(point) != hwnd
        || ScreenToClient(hwnd, &mut point) == 0
        || GetClientRect(hwnd, &mut client) == 0
        || PtInRect(&client, point) == 0
    {
        return None;
    }
    if index != 0 {
        return Some(0);
    }
    let position = (point.x as u16 as usize) | ((point.y as u16 as usize) << 16);
    let result = SendMessageW(hwnd, LB_ITEMFROMPOINT, 0, position as isize) as u32;
    let row = result & 0xffff;
    let mut bounds = RECT::default();
    (result >> 16 == 0
        && SendMessageW(
            hwnd,
            LB_GETITEMRECT,
            row as usize,
            (&mut bounds as *mut RECT) as isize,
        ) != LB_ERR as isize
        && PtInRect(&bounds, point) != 0)
        .then_some(row)
}

unsafe extern "system" fn sidebar_proc(
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    sub_id: usize,
    index: usize,
) -> isize {
    match msg {
        WM_MOUSEMOVE => {
            let next = sidebar_row(hwnd, index);
            if next.is_some() {
                let mut tracking = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut tracking);
            }
            SIDEBAR.with_borrow_mut(|sidebar| sidebar[index].set(next));
        }
        WM_MOUSELEAVE => SIDEBAR.with_borrow_mut(|sidebar| sidebar[index].set(None)),
        WM_VSCROLL | WM_MOUSEWHEEL | WM_KEYDOWN | LB_SETTOPINDEX if index == 0 => {
            let result = DefSubclassProc(hwnd, msg, wp, lp);
            let next = sidebar_row(hwnd, index);
            SIDEBAR.with_borrow_mut(|sidebar| sidebar[index].set(next));
            return result;
        }
        WM_TIMER if wp == TIMER => {
            SIDEBAR.with_borrow_mut(|sidebar| {
                let hover = &mut sidebar[index];
                if IsWindowVisible(hwnd) == 0 || IsIconic(GetParent(hwnd)) != 0 {
                    hover.current = None;
                    hover.stop();
                } else {
                    hover
                        .fades
                        .retain(|(_, fade)| fade.started.elapsed() < DURATION);
                    if hover.fades.is_empty() {
                        KillTimer(hwnd, TIMER);
                    }
                    InvalidateRect(hwnd, null(), 0);
                }
            });
            return 0;
        }
        LB_RESETCONTENT | WM_SHOWWINDOW | WM_NCDESTROY => {
            SIDEBAR.with_borrow_mut(|sidebar| {
                let hover = &mut sidebar[index];
                hover.current = None;
                hover.stop();
                if msg == WM_NCDESTROY {
                    hover.hwnd = null_mut();
                }
            });
            if msg == WM_NCDESTROY {
                RemoveWindowSubclass(hwnd, Some(sidebar_proc), sub_id);
            }
        }
        _ => (),
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}
