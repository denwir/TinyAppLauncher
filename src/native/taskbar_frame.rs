//! The last visual placement is a hint, never a grant to handle input.
use super::*;
use crate::placement::{pid, r, slot_padding, taskbar_monitor, window_bounds};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PanelGeometry {
    pub shell: isize,
    pub tray: isize,
    explorer: u32,
    monitor: isize,
    screen: Rect,
    work: Rect,
    pub panel: Rect,
    tray_bounds: Rect,
    pub dpi: i32,
}

impl PanelGeometry {
    pub(super) unsafe fn current() -> Option<Self> {
        let shell = FindWindowW(w("Shell_TrayWnd").as_ptr(), null());
        let explorer = pid(shell);
        if shell.is_null()
            || explorer == 0
            || explorer != pid(GetShellWindow())
            || IsWindowVisible(shell) == 0
        {
            return None;
        }
        let tray = FindWindowExW(shell, null_mut(), w("TrayNotifyWnd").as_ptr(), null());
        let monitor = MonitorFromWindow(shell, MONITOR_DEFAULTTONULL);
        let mi = taskbar_monitor(shell)?;
        let dpi = GetDpiForWindow(shell) as i32;
        if IsWindowVisible(tray) == 0
            || pid(tray) != explorer
            || monitor.is_null()
            || mi.dwFlags & MONITORINFOF_PRIMARY == 0
            || !(72..=480).contains(&dpi)
        {
            return None;
        }
        Some(Self {
            shell: shell as isize,
            tray: tray as isize,
            explorer,
            monitor: monitor as isize,
            screen: r(mi.rcMonitor),
            work: r(mi.rcWork),
            panel: window_bounds(shell)?,
            tray_bounds: window_bounds(tray)?,
            dpi,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Frame {
    pub geometry: PanelGeometry,
    pub slot: Slot,
    pub backing: [isize; 9],
}

impl Frame {
    pub(super) fn protected(self) -> Rect {
        Self::footprint(self.slot, self.geometry.dpi)
    }
    pub(super) fn footprint((x, y, w, h): Slot, dpi: i32) -> Rect {
        let pad = slot_padding(dpi);
        Rect {
            left: x.saturating_sub(pad),
            top: y,
            right: x.saturating_add(w).saturating_add(pad),
            bottom: y.saturating_add(h),
        }
    }

    pub(super) fn matches(self, current: Option<PanelGeometry>) -> bool {
        current == Some(self.geometry)
    }
}

// The caller reapplies cached extended styles with SetWindowPos. Never show the
// retained image if the requested input mode cannot be verified.
pub(super) unsafe fn pass_mouse(button: HWND, passive: bool) -> bool {
    let style = GetWindowLongPtrW(button, GWL_EXSTYLE) as u32;
    if style & WS_EX_LAYERED == 0 {
        return false;
    }
    let next = if passive {
        style | WS_EX_TRANSPARENT
    } else {
        style & !WS_EX_TRANSPARENT
    };
    if next != style {
        SetWindowLongPtrW(button, GWL_EXSTYLE, next as isize);
    }
    GetWindowLongPtrW(button, GWL_EXSTYLE) as u32 == next
}

pub(super) fn foreground_requires_proof(
    covering: bool,
    previous_covering: bool,
    changed: bool,
    has_frame: bool,
) -> bool {
    covering != previous_covering || (changed && (covering || !has_frame))
}

// A worker can see a covering foreground after the asynchronous WinEvent
// callback already sampled a non-covering one. Remember the proven block.
// A settle retry is justified only by a fresh nonblocking GUI observation.
pub(super) fn proof_rejection_recovery(reason: &str, live_nonblocking: bool) -> (&str, bool) {
    if reason == "foreground" {
        (
            if live_nonblocking {
                "foreground-transition"
            } else {
                reason
            },
            true,
        )
    } else {
        (reason, false)
    }
}

pub(super) fn retry_delay(reason: &str, attempt: usize) -> Option<u32> {
    // A cold UIA provider may use its entire worker budget once.
    if reason == "timeout" {
        return (attempt == 0).then_some(250);
    }
    if matches!(
        reason,
        "shell"
            | "tray"
            | "automation-unavailable"
            | "automation-tree"
            | "task-buttons"
            | "foreground-transition"
            | "changed"
    ) {
        [125, 250, 500, 1000, 2000].get(attempt).copied()
    } else {
        None
    }
}

#[cfg(test)]
pub(super) fn test_frame() -> Frame {
    let panel = Rect {
        left: 0,
        top: 1000,
        right: 1800,
        bottom: 1048,
    };
    Frame {
        geometry: PanelGeometry {
            shell: 7,
            tray: 8,
            explorer: 9,
            monitor: 10,
            screen: panel,
            work: panel,
            panel,
            tray_bounds: panel,
            dpi: 96,
        },
        slot: (110, 1004, 40, 40),
        backing: [7; 9],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visual_cache_is_invalid_after_shell_tray_monitor_dpi_or_geometry_changes() {
        let panel = Rect {
            left: -1800,
            top: 1000,
            right: 0,
            bottom: 1048,
        };
        let geometry = PanelGeometry {
            shell: 7,
            tray: 8,
            explorer: 9,
            monitor: 10,
            screen: panel,
            work: panel,
            panel,
            tray_bounds: panel,
            dpi: 96,
        };
        let frame = Frame {
            geometry,
            slot: (-110, 1004, 40, 40),
            backing: [7; 9],
        };
        assert!(frame.matches(Some(geometry)));
        assert!(!frame.matches(None));
        let moved = Rect {
            left: -1799,
            ..panel
        };
        for changed in [
            PanelGeometry {
                shell: 17,
                ..geometry
            },
            PanelGeometry {
                tray: 18,
                ..geometry
            },
            PanelGeometry {
                explorer: 19,
                ..geometry
            },
            PanelGeometry {
                monitor: 20,
                ..geometry
            },
            PanelGeometry {
                screen: moved,
                ..geometry
            },
            PanelGeometry {
                work: moved,
                ..geometry
            },
            PanelGeometry {
                panel: moved,
                ..geometry
            },
            PanelGeometry {
                tray_bounds: moved,
                ..geometry
            },
            PanelGeometry {
                dpi: 144,
                ..geometry
            },
        ] {
            assert!(!frame.matches(Some(changed)));
        }
        assert_eq!(
            frame.protected(),
            Rect {
                left: -116,
                top: 1004,
                right: -64,
                bottom: 1044
            }
        );
    }

    #[test]
    fn mouse_passthrough_toggles_without_changing_other_badge_styles() {
        unsafe {
            // This fixture never becomes visible or touches the user's taskbar.
            let h = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w("STATIC").as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                24,
                24,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            assert!(!h.is_null());
            let before = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
            assert!(pass_mouse(h, true));
            assert_eq!(
                GetWindowLongPtrW(h, GWL_EXSTYLE) as u32,
                before | WS_EX_TRANSPARENT
            );
            assert!(pass_mouse(h, false));
            assert_eq!(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32, before);
            DestroyWindow(h);
        }
    }

    #[test]
    fn foreground_transitions_recover_a_hidden_badge_without_polling_duplicates() {
        assert!(foreground_requires_proof(false, false, true, false));
        assert!(foreground_requires_proof(false, true, true, false));
        assert!(foreground_requires_proof(true, false, false, true));
        assert!(!foreground_requires_proof(false, false, false, false));
        assert!(!foreground_requires_proof(false, false, true, true));
        assert!(!foreground_requires_proof(true, true, false, false));
    }

    #[test]
    fn worker_foreground_rejection_latches_block_even_if_exit_returns_same_hwnd() {
        assert!(!foreground_requires_proof(false, false, false, false));
        let (reason, proven_block) = proof_rejection_recovery("foreground", false);
        assert!(proven_block);
        assert_eq!(retry_delay(reason, 0), None);
        assert!(foreground_requires_proof(false, proven_block, false, false));
        let (reason, proven_block) = proof_rejection_recovery("foreground", true);
        assert!(proven_block);
        assert_eq!(retry_delay(reason, 0), Some(125));
        assert_eq!(retry_delay(reason, 5), None);
        let (reason, proven_block) = proof_rejection_recovery("no-gap", true);
        assert!(!proven_block);
        assert_eq!(retry_delay(reason, 0), None);
    }

    #[test]
    fn recovery_stops_and_does_not_poll_a_blocked_slot() {
        assert_eq!(
            (0..8)
                .filter_map(|n| retry_delay("shell", n))
                .collect::<Vec<_>>(),
            vec![125, 250, 500, 1000, 2000]
        );
        assert_eq!(retry_delay("timeout", 0), Some(250));
        assert_eq!(retry_delay("timeout", 1), None);
        for reason in [
            "foreground",
            "no-gap",
            "appbar-auto-hide",
            "overlap-control",
        ] {
            assert_eq!(retry_delay(reason, 0), None);
        }
    }
}
