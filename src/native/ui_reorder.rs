use super::*;
use std::time::{Duration, Instant};

const TIMER: usize = 0xA918;
const SCROLL_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Clone, Copy)]
struct DropTarget {
    index: usize,
    line: i32,
}

#[derive(Clone, Copy)]
struct Drag {
    list: HWND,
    source: usize,
    origin: POINT,
    active: bool,
    ticking: bool,
    lift: Option<motion::Tween>,
    target: Option<DropTarget>,
    marker: Option<motion::Tween>,
    line: Option<i32>,
    scroll_after: Instant,
}

thread_local! { static DRAG: Cell<Option<Drag>> = const { Cell::new(None) }; }

pub(super) fn active() -> bool {
    DRAG.get().is_some_and(|drag| drag.active)
}

pub(super) fn feedback(row: usize) -> (f32, Option<i32>) {
    let Some(drag) = DRAG.get().filter(|drag| drag.active) else {
        return (0.0, None);
    };
    let animate = motion::animations_allowed();
    let lift = if drag.source == row {
        drag.lift
            .filter(|_| animate)
            .map_or(1.0, motion::Tween::value)
    } else {
        0.0
    };
    (lift, drag.line)
}

unsafe fn invalidate_line(list: HWND, line: Option<i32>) {
    let Some(y) = line else { return };
    let mut bounds = RECT::default();
    if GetClientRect(list, &mut bounds) != 0 {
        let height = (2 * GetDpiForWindow(list).max(96) as i32 + 48) / 96;
        bounds.top = y - 1;
        bounds.bottom = y - 1 + height;
        InvalidateRect(list, &bounds, 0);
    }
}

unsafe fn invalidate_source(drag: Drag) {
    if let Some(bounds) = row_rect(drag.list, drag.source) {
        InvalidateRect(drag.list, &bounds, 0);
    }
}

unsafe fn clear() -> Option<Drag> {
    let drag = DRAG.take()?;
    KillTimer(drag.list, TIMER);
    if GetCapture() == drag.list {
        ReleaseCapture();
    }
    if drag.active {
        invalidate_source(drag);
        invalidate_line(drag.list, drag.line);
    }
    Some(drag)
}

pub(in crate::native) unsafe fn cancel() -> bool {
    if clear().is_none() {
        return false;
    }
    with(|state| state.position_row_actions());
    true
}

unsafe fn count(list: HWND) -> usize {
    SendMessageW(list, LB_GETCOUNT, 0, 0).max(0) as usize
}

unsafe fn row_rect(list: HWND, row: usize) -> Option<RECT> {
    let mut rect = RECT::default();
    (SendMessageW(list, LB_GETITEMRECT, row, &mut rect as *mut _ as isize) >= 0).then_some(rect)
}

unsafe fn grip(list: HWND, point: POINT) -> Option<usize> {
    let x = point.x * 96 / GetDpiForWindow(list).max(96) as i32;
    if !(34..62).contains(&x) || count(list) < 2 {
        return None;
    }
    let position = (point.x as u16 as usize) | ((point.y as u16 as usize) << 16);
    let row = SendMessageW(list, LB_ITEMFROMPOINT, 0, position as isize) as usize;
    (row < count(list) && PtInRect(&row_rect(list, row)?, point) != 0).then_some(row)
}

fn insertion_slot(top: usize, delta: i32, height: i32, count: usize) -> usize {
    (top + ((delta + height / 2) / height).max(0) as usize).min(count)
}

fn destination(source: usize, slot: usize) -> usize {
    slot - usize::from(slot > source)
}

unsafe fn target(drag: Drag, point: POINT, bounds: RECT) -> Option<DropTarget> {
    if PtInRect(&bounds, point) == 0 {
        return None;
    }
    let top = SendMessageW(drag.list, LB_GETTOPINDEX, 0, 0).max(0) as usize;
    let row = row_rect(drag.list, top)?;
    let height = row.bottom - row.top;
    if height <= 0 {
        return None;
    }
    let slot = insertion_slot(top, point.y - row.top, height, count(drag.list));
    let index = destination(drag.source, slot);
    (index != drag.source).then_some(DropTarget {
        index,
        line: (row.top + (slot - top) as i32 * height).clamp(bounds.top + 1, bounds.bottom - 1),
    })
}

unsafe fn cursor(list: HWND) -> Option<POINT> {
    let mut point = POINT::default();
    (GetCursorPos(&mut point) != 0 && ScreenToClient(list, &mut point) != 0).then_some(point)
}

unsafe fn update(mut drag: Drag, point: POINT, tick: bool) {
    let mut bounds = RECT::default();
    if GetClientRect(drag.list, &mut bounds) == 0 || bounds.bottom < 3 {
        return;
    }
    let mut scrolled = false;
    if tick && Instant::now() >= drag.scroll_after && PtInRect(&bounds, point) != 0 {
        let edge = (24 * GetDpiForWindow(drag.list).max(96) as i32 / 96).min(bounds.bottom / 3);
        let top = SendMessageW(drag.list, LB_GETTOPINDEX, 0, 0).max(0) as usize;
        let last = count(drag.list).saturating_sub(1);
        let next = if point.y < edge {
            top.saturating_sub(1)
        } else if point.y >= bounds.bottom - edge
            && row_rect(drag.list, last).is_some_and(|row| row.bottom > bounds.bottom)
        {
            (top + 1).min(last)
        } else {
            top
        };
        if next != top {
            SendMessageW(drag.list, LB_SETTOPINDEX, next, 0);
            scrolled = true;
            drag.scroll_after = Instant::now() + SCROLL_INTERVAL;
        }
    }
    let next = target(drag, point, bounds);
    let changed = drag.target.map(|target| target.line) != next.map(|target| target.line);
    let animate = drag.ticking && motion::animations_allowed();
    let lift_was_animating = drag.lift.is_some();
    let previous_line = drag.line;
    if changed || scrolled {
        drag.marker = match (drag.target, next) {
            (Some(old), Some(new)) if animate && !scrolled => {
                let from = drag.line.unwrap_or(old.line) as f32;
                Some(motion::Tween::new(drag.list, from, new.line as f32))
            }
            _ => None,
        };
    }
    if !animate || drag.marker.is_some_and(motion::Tween::finished) {
        drag.marker = None;
    }
    if !animate || drag.lift.is_some_and(motion::Tween::finished) {
        drag.lift = None;
    }
    drag.target = next;
    drag.line = next.map(|target| {
        drag.marker
            .map_or(target.line, |tween| tween.value().round() as i32)
    });
    DRAG.set(Some(drag));
    if scrolled {
        InvalidateRect(drag.list, null(), 0);
    } else {
        if lift_was_animating {
            invalidate_source(drag);
        }
        if previous_line != drag.line {
            invalidate_line(drag.list, previous_line);
            invalidate_line(drag.list, drag.line);
        }
    }
}

pub(super) unsafe fn handle(list: HWND, msg: u32, wp: usize, lp: isize) -> bool {
    let point = POINT {
        x: lp as i16 as i32,
        y: (lp >> 16) as i16 as i32,
    };
    match msg {
        WM_SETCURSOR
            if lp as u16 == HTCLIENT as u16
                && (active() || cursor(list).is_some_and(|p| grip(list, p).is_some())) =>
        {
            SetCursor(LoadCursorW(null_mut(), IDC_SIZENS));
            true
        }
        WM_LBUTTONDOWN => {
            let Some(source) = grip(list, point) else {
                return false;
            };
            SetFocus(list);
            SendMessageW(list, LB_SETCURSEL, source, 0);
            with(|state| state.update_row_actions());
            SetCapture(list);
            if GetCapture() == list {
                DRAG.set(Some(Drag {
                    list,
                    source,
                    origin: point,
                    active: false,
                    ticking: false,
                    lift: None,
                    target: None,
                    marker: None,
                    line: None,
                    scroll_after: Instant::now(),
                }));
            }
            true
        }
        WM_MOUSEMOVE => {
            let Some(mut drag) = DRAG.get() else {
                return false;
            };
            if !drag.active {
                let dpi = GetDpiForWindow(list).max(96);
                let dx = GetSystemMetricsForDpi(SM_CXDRAG, dpi).max(1);
                let dy = GetSystemMetricsForDpi(SM_CYDRAG, dpi).max(1);
                if (point.x - drag.origin.x).abs() < dx && (point.y - drag.origin.y).abs() < dy {
                    return true;
                }
                drag.active = true;
                drag.ticking = SetTimer(list, TIMER, 16, None) != 0;
                drag.lift = (drag.ticking && motion::animations_allowed())
                    .then(|| motion::Tween::new(list, 0.0, 1.0));
                DRAG.set(Some(drag));
                with(|state| state.position_row_actions());
                invalidate_source(drag);
            }
            update(drag, point, false);
            true
        }
        WM_TIMER if wp == TIMER => {
            if let Some((drag, point)) = DRAG.get().zip(cursor(list)) {
                update(drag, point, true);
            }
            true
        }
        WM_LBUTTONUP => {
            let Some(drag) = clear() else { return false };
            let mut bounds = RECT::default();
            let drop = (drag.active && GetClientRect(list, &mut bounds) != 0 && bounds.bottom >= 3)
                .then(|| target(drag, point, bounds))
                .flatten();
            with(|state| {
                if PAGE.get() == Page::Profiles && state.load_error.is_none() {
                    if let Some((drop, profile)) = drop.zip(state.draft.profiles.get_mut(state.sel))
                    {
                        if drag.source < profile.apps.len() && drop.index < profile.apps.len() {
                            let app = profile.apps.remove(drag.source);
                            profile.apps.insert(drop.index, app);
                            let top = SendMessageW(list, LB_GETTOPINDEX, 0, 0).max(0) as usize;
                            state.refresh_apps(Some(drop.index));
                            SendMessageW(list, LB_SETTOPINDEX, top, 0);
                        }
                    }
                }
                state.position_row_actions();
            });
            true
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            cancel();
            false
        }
        LB_RESETCONTENT | WM_NCDESTROY | WM_SHOWWINDOW if msg != WM_SHOWWINDOW || wp == 0 => {
            clear();
            false
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropping_crosses_row_midpoints_and_handles_both_ends() {
        assert_eq!(destination(1, insertion_slot(0, 149, 60, 4)), 1);
        assert_eq!(destination(1, insertion_slot(0, 150, 60, 4)), 2);
        assert_eq!(destination(3, insertion_slot(0, 0, 60, 4)), 0);
        assert_eq!(destination(0, insertion_slot(2, 200, 60, 4)), 3);
    }
}
