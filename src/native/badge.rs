//! Layered taskbar badge with an event-driven hover highlight.
use super::*;

pub(super) unsafe fn hover(hwnd: HWND, hovered: bool) {
    let mut r = RECT::default();
    if IsWindowVisible(hwnd) != 0 && GetWindowRect(hwnd, &mut r) != 0 {
        pixels(
            hwnd,
            (r.left, r.top, r.right - r.left, r.bottom - r.top),
            hovered,
        );
    }
}

pub(super) unsafe fn pixels(hwnd: HWND, (x, y, width, height): Slot, hovered: bool) -> bool {
    if !(1..=256).contains(&width) || !(1..=256).contains(&height) {
        return false;
    }
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let dc = CreateCompatibleDC(null_mut());
    if dc.is_null() {
        return false;
    }
    let mut bits = null_mut();
    let dib = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if dib.is_null() || bits.is_null() {
        if !dib.is_null() {
            DeleteObject(dib);
        }
        DeleteDC(dc);
        return false;
    }

    let prior = SelectObject(dc, dib);
    let mut updated = false;
    if !prior.is_null() && prior as isize != -1 {
        let n = (width.min(height) * 2 / 3).max(1);
        let image = icon(n);
        if !image.is_null() {
            let pixel_count = (width * height) as usize;
            bits.cast::<[u8; 4]>().write_bytes(0, pixel_count);
            let drawn = DrawIconEx(
                dc,
                (width - n) / 2,
                (height - n) / 2,
                image,
                n,
                n,
                0,
                null_mut(),
                DI_NORMAL,
            ) != 0;
            // GDI may buffer drawing; synchronize before reading the DIB.
            GdiFlush();
            let rgba = std::slice::from_raw_parts_mut(bits.cast::<[u8; 4]>(), pixel_count);
            if drawn && rgba.iter().any(|pixel| pixel[3] != 0) {
                let high = hovered && surface::contrast();
                let accent = if high {
                    GetSysColor(COLOR_HIGHLIGHT)
                } else {
                    RGB_MINT
                };
                let radius = (width.min(height) * 7 / 34).max(1);
                for (i, pixel) in rgba.iter_mut().enumerate() {
                    if pixel[3] == 0 {
                        // Windows hit-tests the alpha of a layered window. Keep the
                        // verified square reachable for hover/RMB without an opaque tile.
                        *pixel = [0, 0, 0, 1];
                        if hovered {
                            let px = i as i32 % width;
                            let py = i as i32 / width;
                            let edge = px.min(width - 1 - px).min(py.min(height - 1 - py));
                            let dx = (radius - px.min(width - 1 - px)).max(0);
                            let dy = (radius - py.min(height - 1 - py)).max(0);
                            let d = dx * dx + dy * dy;
                            if d < radius * radius {
                                let border = edge < 1 || d >= (radius - 1) * (radius - 1);
                                let alpha: u32 = if high {
                                    255
                                } else if border {
                                    148
                                } else {
                                    42
                                };
                                let channel =
                                    |shift: u32| (((accent >> shift) & 0xff) * alpha / 255) as u8;
                                *pixel = [channel(16), channel(8), channel(0), alpha as u8];
                            }
                        }
                    }
                }
                updated = UpdateLayeredWindow(
                    hwnd,
                    null_mut(),
                    &POINT { x, y },
                    &SIZE {
                        cx: width,
                        cy: height,
                    },
                    dc,
                    &POINT::default(),
                    0,
                    &BLENDFUNCTION {
                        BlendOp: AC_SRC_OVER as u8,
                        BlendFlags: 0,
                        SourceConstantAlpha: 255,
                        AlphaFormat: AC_SRC_ALPHA as u8,
                    },
                    ULW_ALPHA,
                ) != 0;
            }
            DestroyIcon(image);
        }
        SelectObject(dc, prior);
    }
    DeleteObject(dib);
    DeleteDC(dc);
    updated
}
const RGB_MINT: u32 = 0x00d4ea83;
