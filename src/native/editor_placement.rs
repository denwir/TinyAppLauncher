use super::*;
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING};

pub(super) const MIN_WIDTH: i32 = 720;
pub(super) const MIN_HEIGHT: i32 = 530;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
struct Placement {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    dpi: u32,
    maximized: bool,
}

fn path(config: &Path) -> PathBuf {
    config.with_file_name("editor-window.json")
}

fn load(config: &Path) -> Option<Placement> {
    let mut data = Vec::new();
    std::fs::File::open(path(config))
        .ok()?
        .take(2048)
        .read_to_end(&mut data)
        .ok()?;
    let p: Placement = serde_json::from_slice(&data).ok()?;
    ((48..=960).contains(&p.dpi) && p.width > 0 && p.height > 0).then_some(p)
}

unsafe fn monitor_info(monitor: HMONITOR) -> Option<MONITORINFO> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    (GetMonitorInfoW(monitor, &mut info) != 0).then_some(info)
}

fn fit(p: Placement, work: RECT, dpi: u32) -> RECT {
    let scale = |value: i32, from: u32| -> i32 {
        ((i64::from(value) * i64::from(dpi) + i64::from(from) / 2) / i64::from(from))
            .min(i64::from(i32::MAX)) as i32
    };
    let max_width = work.right - work.left;
    let max_height = work.bottom - work.top;
    let width = scale(p.width, p.dpi).clamp(scale(MIN_WIDTH, 96).min(max_width), max_width);
    let height = scale(p.height, p.dpi).clamp(scale(MIN_HEIGHT, 96).min(max_height), max_height);
    let left = p.x.clamp(work.left, work.right - width);
    let top = p.y.clamp(work.top, work.bottom - height);
    RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

pub(super) unsafe fn restore(hwnd: HWND, config: &Path) -> bool {
    let Some(p) = load(config) else { return false };
    let original = RECT {
        left: p.x,
        top: p.y,
        right: p.x.saturating_add(p.width),
        bottom: p.y.saturating_add(p.height),
    };
    let monitor = MonitorFromRect(&original, MONITOR_DEFAULTTONEAREST);
    let Some(info) = monitor_info(monitor) else {
        return false;
    };
    let mut dpi = 0;
    let mut vertical_dpi = 0;
    if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut vertical_dpi) < 0 || dpi == 0 {
        dpi = GetDpiForWindow(hwnd).max(96);
    }
    let r = fit(p, info.rcWork, dpi);
    SetWindowPos(
        hwnd,
        null_mut(),
        r.left,
        r.top,
        r.right - r.left,
        r.bottom - r.top,
        SWP_NOZORDER | SWP_NOACTIVATE,
    ) != 0
        && p.maximized
}

pub(super) unsafe fn remember(hwnd: HWND, config: &Path) -> Option<bool> {
    if IsWindowVisible(hwnd) == 0 {
        return None;
    }
    let mut placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    if GetWindowPlacement(hwnd, &mut placement) == 0 {
        return None;
    }
    let iconic = IsIconic(hwnd) != 0;
    let maximized =
        IsZoomed(hwnd) != 0 || (iconic && placement.flags & WPF_RESTORETOMAXIMIZED != 0);
    let mut rect = RECT::default();
    if iconic || maximized {
        // For an overlapped window, WINDOWPLACEMENT uses workspace coordinates.
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let info = monitor_info(monitor)?;
        rect = placement.rcNormalPosition;
        OffsetRect(
            &mut rect,
            info.rcWork.left - info.rcMonitor.left,
            info.rcWork.top - info.rcMonitor.top,
        );
    } else if GetWindowRect(hwnd, &mut rect) == 0 {
        return None;
    }
    let p = Placement {
        x: rect.left,
        y: rect.top,
        width: rect.right - rect.left,
        height: rect.bottom - rect.top,
        dpi: GetDpiForWindow(hwnd).max(96),
        maximized,
    };
    if p.width > 0 && p.height > 0 && load(config) != Some(p) {
        save(config, p);
    }
    Some(maximized)
}

unsafe fn save(config: &Path, p: Placement) {
    let target = path(config);
    let temporary = target.with_extension("tmp");
    let Some(dir) = target.parent() else { return };
    let Ok(data) = serde_json::to_vec(&p) else {
        return;
    };
    if std::fs::create_dir_all(dir).is_err() || std::fs::write(&temporary, data).is_err() {
        return;
    }
    let wide = |file: &Path| {
        file.as_os_str()
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>()
    };
    if MoveFileExW(
        wide(&temporary).as_ptr(),
        wide(&target).as_ptr(),
        MOVEFILE_REPLACE_EXISTING,
    ) == 0
    {
        let _ = std::fs::remove_file(temporary);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_missing_monitor_and_scales_to_the_target_dpi() {
        let p = Placement {
            x: -1800,
            y: -300,
            width: 800,
            height: 600,
            dpi: 96,
            maximized: false,
        };
        let r = fit(
            p,
            RECT {
                left: 0,
                top: 40,
                right: 1920,
                bottom: 1080,
            },
            144,
        );
        assert_eq!((r.left, r.top, r.right, r.bottom), (0, 40, 1200, 940));
    }

    #[test]
    fn fits_work_area_smaller_than_the_minimum_track_size() {
        let p = Placement {
            x: -100,
            y: 120,
            width: 1060,
            height: 690,
            dpi: 96,
            maximized: true,
        };
        let r = fit(
            p,
            RECT {
                left: -640,
                top: 80,
                right: 0,
                bottom: 560,
            },
            96,
        );
        assert_eq!((r.left, r.top, r.right, r.bottom), (-640, 80, 0, 560));
    }
}
