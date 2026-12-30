use super::*;

/// Render and publish a premultiplied BGRA image in screen coordinates.
pub(super) unsafe fn update(
    hwnd: HWND,
    (x, y, width, height): Slot,
    draw: impl FnOnce(HDC, *mut [u8; 4]) -> bool,
) -> bool {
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
        // Child badges are already positioned in parent-client coordinates.
        let dst = POINT { x, y };
        let dst = if GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_CHILD != 0 {
            null()
        } else {
            &dst
        };
        updated = draw(dc, bits.cast())
            && UpdateLayeredWindow(
                hwnd,
                null_mut(),
                dst,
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
        SelectObject(dc, prior);
    }
    DeleteObject(dib);
    DeleteDC(dc);
    updated
}
