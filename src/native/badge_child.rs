//! Experimental child-window host. There is no top-level popup fallback.
use super::*;

pub(super) unsafe fn local(hwnd: HWND) -> bool {
    if hwnd.is_null() || crate::placement::pid(hwnd) != GetCurrentProcessId() {
        return false;
    }
    let mut name = [0u16; 64];
    let len = GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32) as usize;
    name[..len].iter().copied().eq(BUTTON.encode_utf16())
}

pub(super) unsafe fn create(parent: HWND) -> HWND {
    // Creating a cross-process child with mismatched DPI awareness can reset
    // our process DPI context. Refuse rather than changing either process.
    let context = GetWindowDpiAwarenessContext(parent);
    if parent.is_null()
        || context.is_null()
        || AreDpiAwarenessContextsEqual(context, GetThreadDpiAwarenessContext()) == 0
    {
        return null_mut();
    }
    CreateWindowExW(
        WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_NOPARENTNOTIFY | WS_EX_NOINHERITLAYOUT,
        w(BUTTON).as_ptr(),
        w("AppLauncher").as_ptr(),
        WS_CHILD | WS_CLIPSIBLINGS,
        0,
        0,
        1,
        1,
        parent,
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    )
}

pub(super) unsafe fn attached(hwnd: HWND, parent: HWND, dpi: i32) -> bool {
    local(hwnd)
        && !parent.is_null()
        && crate::placement::pid(parent) != 0
        && GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & (WS_CHILD | WS_POPUP) == WS_CHILD
        && GetAncestor(hwnd, GA_PARENT) == parent
        && GetParent(hwnd) == parent
        && GetAncestor(hwnd, GA_ROOT) == parent
        && !GetWindowDpiAwarenessContext(hwnd).is_null()
        && AreDpiAwarenessContextsEqual(
            GetWindowDpiAwarenessContext(hwnd),
            GetWindowDpiAwarenessContext(parent),
        ) != 0
        && GetDpiForWindow(hwnd) as i32 == dpi
        && GetDpiForWindow(parent) as i32 == dpi
}

fn rect((x, y, w, h): Slot) -> Option<RECT> {
    if w <= 0 || h <= 0 {
        return None;
    }
    Some(RECT {
        left: x,
        top: y,
        right: x.checked_add(w)?,
        bottom: y.checked_add(h)?,
    })
}

unsafe fn map(from: HWND, to: HWND, r: &mut RECT) -> bool {
    SetLastError(0);
    // Passing exactly two points maps a rectangle, including RTL mirroring.
    MapWindowPoints(from, to, (r as *mut RECT).cast(), 2) != 0 || GetLastError() == 0
}

pub(super) unsafe fn matches(hwnd: HWND, parent: HWND, screen: Slot, dpi: i32) -> bool {
    attached(hwnd, parent, dpi)
        && rect(screen).is_some_and(|expected| {
            let mut actual = RECT::default();
            GetWindowRect(hwnd, &mut actual) != 0
                && crate::placement::r(actual) == crate::placement::r(expected)
        })
}

pub(super) unsafe fn position(hwnd: HWND, parent: HWND, screen: Slot, dpi: i32) -> bool {
    if !attached(hwnd, parent, dpi) || IsWindowVisible(hwnd) != 0 {
        return false;
    }
    let Some(expected) = rect(screen) else {
        return false;
    };
    let mut client = expected;
    let mut bounds = RECT::default();
    if !map(null_mut(), parent, &mut client)
        || GetClientRect(parent, &mut bounds) == 0
        || !crate::placement::r(bounds).contains(crate::placement::r(client))
        || client.right.checked_sub(client.left) != Some(screen.2)
        || client.bottom.checked_sub(client.top) != Some(screen.3)
    {
        return false;
    }
    let mut inverse = client;
    if !map(parent, null_mut(), &mut inverse)
        || crate::placement::r(inverse) != crate::placement::r(expected)
    {
        return false;
    }
    // HWND_TOP is only a sibling Z-order operation for a WS_CHILD window.
    SetWindowPos(
        hwnd,
        HWND_TOP,
        client.left,
        client.top,
        screen.2,
        screen.3,
        SWP_NOACTIVATE | SWP_HIDEWINDOW,
    ) != 0
        && matches(hwnd, parent, screen, dpi)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_conversion_rejects_empty_or_overflowing_rectangles() {
        assert!(rect((0, 0, 0, 40)).is_none());
        assert!(rect((0, i32::MAX, 40, 40)).is_none());
        assert!(rect((-800, 200, 40, 40)).is_some());
    }

    #[test]
    fn hidden_child_uses_parent_coordinates_and_layered_pixels() {
        unsafe {
            // Never use the actual Explorer shell in unit tests.
            let inst = GetModuleHandleW(null());
            assert!(register(BUTTON, Some(button_proc), null_mut(), inst));
            let parent = CreateWindowExW(
                0,
                w("STATIC").as_ptr(),
                null(),
                WS_POPUP,
                71,
                83,
                320,
                100,
                null_mut(),
                null_mut(),
                inst,
                null(),
            );
            assert!(!parent.is_null());
            let hwnd = create(parent);
            let dpi = GetDpiForWindow(parent) as i32;
            assert!(attached(hwnd, parent, dpi));
            assert!(GetWindow(hwnd, GW_OWNER).is_null());
            assert_eq!(
                GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST,
                0
            );
            assert!(!attached(hwnd, hwnd, dpi));
            assert!(!attached(hwnd, parent, dpi + 1));
            let slot = (91, 103, 40, 40);
            assert!(position(hwnd, parent, slot, dpi));
            assert!(!position(hwnd, parent, (1, 1, 40, 40), dpi));
            assert!(badge::pixels(hwnd, slot, dpi, false));
            assert!(matches(hwnd, parent, slot, dpi));
            assert_eq!(IsWindowVisible(hwnd), 0);
            assert_ne!(DestroyWindow(parent), 0);
            assert_eq!(IsWindow(hwnd), 0);
            UnregisterClassW(w(BUTTON).as_ptr(), inst);
        }
    }
}
