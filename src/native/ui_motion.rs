//! A single short transition for the interactive startup switch. Never tick
//! at rest or animate after the control is hidden. Native focus stays instant.
use super::*;
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};

const TIMER: usize = 0xA917;
const DURATION: Duration = Duration::from_millis(110);
#[derive(Clone, Copy)]
struct Tween {
    hwnd: HWND,
    started: Instant,
    from: f32,
    to: f32,
}
thread_local! {
    static CONTROL: Cell<HWND> = const { Cell::new(null_mut()) };
    static ALLOWED: Cell<bool> = const { Cell::new(false) };
    static TWEEN: Cell<Option<Tween>> = const { Cell::new(None) };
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
    TWEEN.get().map_or_else(
        || f32::from(u8::from(on)),
        |t| {
            let n = (t.started.elapsed().as_secs_f32() / DURATION.as_secs_f32()).clamp(0.0, 1.0);
            let easing = 1.0 - (1.0 - n) * (1.0 - n);
            t.from + (t.to - t.from) * easing
        },
    )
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
