use super::*;

const RADIUS_DIP: i32 = 8;
const EDGE_SAMPLES: i32 = 16;
pub(super) const FULL_COVERAGE: i32 = EDGE_SAMPLES * EDGE_SAMPLES;

pub(super) fn radius(dpi: i32) -> i32 {
    (RADIUS_DIP * dpi + 48) / 96
}

/// Windows owns the non-client area of captioned windows, including snap and maximize.
pub(super) unsafe fn native(hwnd: HWND, high_contrast: bool) {
    let preference = if high_contrast {
        DWMWCP_DONOTROUND
    } else {
        DWMWCP_ROUND
    };
    DwmSetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE as u32,
        (&preference as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
        size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
    );
}

/// Give a borderless popup a click-through smoothed edge. Windows destroys
/// the frame along with its owner.
pub(super) unsafe fn attach(hwnd: HWND, dpi: i32, bg: u32, border: u32) -> HWND {
    let mut bounds = RECT::default();
    if GetWindowRect(hwnd, &mut bounds) == 0 {
        return null_mut();
    }
    let width = bounds.right - bounds.left;
    let height = bounds.bottom - bounds.top;
    let radius = radius(dpi).min(width / 2).min(height / 2);
    if radius < 1 {
        return null_mut();
    }
    let region = clip_region(
        RECT {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        },
        radius,
    );
    if region.is_null() {
        return null_mut();
    }
    if SetWindowRgn(hwnd, region, 0) == 0 {
        DeleteObject(region);
        return null_mut();
    }
    create_frame(
        hwnd,
        (bounds.left, bounds.top, width, height),
        radius,
        bg,
        border,
    )
}

pub(super) unsafe fn position(hwnd: HWND, frame: HWND) {
    let mut bounds = RECT::default();
    if !frame.is_null() && GetWindowRect(hwnd, &mut bounds) != 0 {
        SetWindowPos(
            frame,
            null_mut(),
            bounds.left,
            bounds.top,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

pub(super) unsafe fn paint_background(
    dc: HDC,
    r: RECT,
    frame: HWND,
    dpi: i32,
    bg: u32,
    border: u32,
) {
    let brush = GetStockObject(DC_BRUSH) as HBRUSH;
    if frame.is_null() {
        let inner = RECT {
            left: 1,
            top: 1,
            right: r.right - 1,
            bottom: r.bottom - 1,
        };
        let radius = (radius(dpi) - 1)
            .min((inner.right - inner.left) / 2)
            .min((inner.bottom - inner.top) / 2);
        if radius >= 0 {
            let region = clip_region(inner, radius);
            if !region.is_null() {
                SetDCBrushColor(dc, border);
                FillRect(dc, &r, brush);
                SetDCBrushColor(dc, bg);
                FillRgn(dc, region, brush);
                DeleteObject(region);
                return;
            }
        }
    }
    SetDCBrushColor(dc, bg);
    FillRect(dc, &r, brush);
}

unsafe fn clip_region(r: RECT, radius: i32) -> HRGN {
    let region = CreateRectRgn(r.left, r.top + radius, r.right, r.bottom - radius);
    let row = CreateRectRgn(0, 0, 0, 0);
    if region.is_null() || row.is_null() {
        if !region.is_null() {
            DeleteObject(region);
        }
        if !row.is_null() {
            DeleteObject(row);
        }
        return null_mut();
    }

    // Sample the quarter circle at the row boundary, so both corners have
    // the same contour as the card edge, including the first visible row.
    for y in 0..radius {
        let dy = radius - y;
        let cut = radius - (radius * radius - dy * dy).isqrt();
        for top in [r.top + y, r.bottom - y - 1] {
            if SetRectRgn(row, r.left + cut, top, r.right - cut, top + 1) == 0
                || CombineRgn(region, region, row, RGN_OR) == 0
            {
                DeleteObject(region);
                DeleteObject(row);
                return null_mut();
            }
        }
    }
    DeleteObject(row);
    region
}

// Count covered subpixels in a square pixel at the nearest corner.
fn corner_coverage(x: i32, y: i32, radius: i32) -> i32 {
    if x < 0 || y < 0 {
        return 0;
    }
    if x >= radius || y >= radius {
        return FULL_COVERAGE;
    }
    let grid = 2 * EDGE_SAMPLES;
    let r = radius * grid;
    let dx = (radius - x) * grid;
    let dy = (radius - y) * grid;
    if dx * dx + dy * dy <= r * r {
        return FULL_COVERAGE;
    }
    if (dx - grid).pow(2) + (dy - grid).pow(2) >= r * r {
        return 0;
    }
    (0..EDGE_SAMPLES)
        .flat_map(|sy| (0..EDGE_SAMPLES).map(move |sx| (sx, sy)))
        .filter(|&(sx, sy)| (dx - 2 * sx - 1).pow(2) + (dy - 2 * sy - 1).pow(2) <= r * r)
        .count() as i32
}

pub(super) fn coverage(x: i32, y: i32, radius: i32) -> (i32, i32) {
    (
        corner_coverage(x, y, radius),
        corner_coverage(x - 1, y - 1, radius - 1),
    )
}

fn mixed_pixel(colors: [u32; 3], weights: [i32; 3]) -> [u8; 3] {
    [16, 8, 0].map(|shift| {
        let total: i32 = colors
            .into_iter()
            .zip(weights)
            .map(|(color, weight)| ((color >> shift) & 0xff) as i32 * weight)
            .sum();
        ((total + FULL_COVERAGE / 2) / FULL_COVERAGE) as u8
    })
}

fn frame_pixel(x: i32, y: i32, radius: i32, bg: u32, border_color: u32) -> [u8; 4] {
    let (outer, fill) = coverage(x, y, radius);
    if fill == FULL_COVERAGE {
        return [0; 4]; // The opaque panel paints the interior and its controls.
    }
    let [blue, green, red] = mixed_pixel([0, border_color, bg], [0, outer - fill, fill]);
    [
        blue,
        green,
        red,
        ((255 * outer + FULL_COVERAGE / 2) / FULL_COVERAGE) as u8,
    ]
}

fn control_pixel(x: i32, y: i32, radius: i32, colors: [u32; 3]) -> [u8; 4] {
    let (outer, fill) = coverage(x, y, radius);
    let [blue, green, red] = mixed_pixel(colors, [FULL_COVERAGE - outer, outer - fill, fill]);
    [blue, green, red, 0]
}

/// Focus recolors the existing rounded edge, like a native text field in our editor.
pub(super) fn focus_border(
    focused: bool,
    fill: u32,
    border: u32,
    accent: u32,
    contrast: u32,
) -> u32 {
    if !focused {
        border
    } else if accent == fill || accent == border {
        // An accent-filled button (or a row already accented on hover) needs
        // a contrasting edge rather than a second, inset outline.
        contrast
    } else {
        accent
    }
}

#[cfg(test)]
#[test]
fn focus_edge_keeps_text_field_accent_but_contrasts_an_accent_filled_button() {
    assert_eq!(focus_border(false, 0, 1, 2, 3), 1);
    assert_eq!(focus_border(true, 0, 1, 2, 3), 2);
    assert_eq!(focus_border(true, 2, 2, 2, 3), 3);
    assert_eq!(focus_border(true, 0, 2, 2, 3), 3);
}

/// Paint a rounded control on a known opaque background. Only the four
/// corners need pixel blending. The straight edges are one physical pixel.
pub(super) unsafe fn control(dc: HDC, r: RECT, dpi: i32, backing: u32, bg: u32, border: u32) {
    let width = r.right - r.left;
    let height = r.bottom - r.top;
    if width <= 0 || height <= 0 {
        return;
    }
    let brush = GetStockObject(DC_BRUSH) as HBRUSH;
    SetDCBrushColor(dc, bg);
    FillRect(dc, &r, brush);
    if border != bg {
        SetDCBrushColor(dc, border);
        FrameRect(dc, &r, brush);
    }
    let radius = radius(dpi).min(width / 2).min(height / 2);
    if radius < 1 {
        return;
    }
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: radius,
            biHeight: -radius,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let n = radius as usize;
    let pixels: Vec<_> = (0..radius)
        .flat_map(|y| (0..radius).map(move |x| control_pixel(x, y, radius, [backing, border, bg])))
        .collect();
    let mut corner = pixels.clone();
    for (dy, flip_y) in [(r.top, false), (r.bottom - radius, true)] {
        for (dx, flip_x) in [(r.left, false), (r.right - radius, true)] {
            for (y, row) in corner.chunks_exact_mut(n).enumerate() {
                let source = (if flip_y { n - 1 - y } else { y }) * n;
                let source = &pixels[source..source + n];
                if flip_x {
                    for (dst, src) in row.iter_mut().zip(source.iter().rev()) {
                        *dst = *src;
                    }
                } else {
                    row.copy_from_slice(source);
                }
            }
            StretchDIBits(
                dc,
                dx,
                dy,
                radius,
                radius,
                0,
                0,
                radius,
                radius,
                corner.as_ptr().cast(),
                &bmi,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
        }
    }
}

unsafe fn create_frame(owner: HWND, slot: Slot, radius: i32, bg: u32, border_color: u32) -> HWND {
    let (x, y, width, height) = slot;
    let topmost = GetWindowLongPtrW(owner, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST;
    // Per-pixel alpha belongs to a click-through owned window. The actual
    // buttons stay on the standard Win32 surface for input and accessibility.
    let frame = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | topmost,
        w("Static").as_ptr(),
        null(),
        WS_POPUP,
        x,
        y,
        width,
        height,
        owner,
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    );
    if frame.is_null() {
        return frame;
    }
    if layered::update(frame, slot, |_, bits| {
        let pixels = std::slice::from_raw_parts_mut(bits, (width * height) as usize);
        for (i, pixel) in pixels.iter_mut().enumerate() {
            let x = i as i32 % width;
            let y = i as i32 / width;
            *pixel = frame_pixel(
                x.min(width - 1 - x),
                y.min(height - 1 - y),
                radius,
                bg,
                border_color,
            );
        }
        true
    }) {
        frame
    } else {
        DestroyWindow(frame);
        null_mut()
    }
}

#[cfg(test)]
#[test]
fn edge_contains_transparent_partial_and_solid_pixels() {
    let bg = 0x36251a;
    let border = 0x7c6653;
    for (dpi, first_partial) in [(96, 4), (144, 7)] {
        let radius = radius(dpi);
        assert_eq!(
            frame_pixel(first_partial - 1, 0, radius, bg, border),
            [0; 4]
        );
        let pixel = frame_pixel(first_partial, 0, radius, bg, border);
        assert!((1..255).contains(&pixel[3]), "{pixel:?}");
        assert!(pixel[..3].iter().all(|&channel| channel <= pixel[3]));
        assert!((1..255).contains(&frame_pixel(radius - 1, 0, radius, bg, border)[3]));
        assert_eq!(
            frame_pixel(radius, 0, radius, bg, border),
            [124, 102, 83, 255]
        );
        assert_eq!(frame_pixel(radius, 1, radius, bg, border), [0; 4]);
    }
}

#[cfg(test)]
#[test]
fn control_and_window_share_the_same_corner_coverage() {
    let fill = 0xff0000;
    let border = 0x00ff00;
    let backing = 0x0000ff;
    for (dpi, first_partial) in [(96, 4), (144, 7)] {
        let r = radius(dpi);
        assert_eq!(
            control_pixel(0, 0, r, [backing, border, fill]),
            [0, 0, 255, 0]
        );
        let control = control_pixel(first_partial, 0, r, [backing, border, fill]);
        let frame = frame_pixel(first_partial, 0, r, fill, border);
        assert_eq!(control, [0, frame[1], 255 - frame[3], 0]);
        assert_eq!(
            control_pixel(r - 1, r - 1, r, [backing, border, fill]),
            [255, 0, 0, 0]
        );
    }
}

#[cfg(test)]
#[test]
fn window_clips_all_four_corners_at_each_scale() {
    for (dpi, cut) in [(96, 8), (144, 12)] {
        let width = 296 * dpi / 96;
        let height = 100 * dpi / 96;
        unsafe {
            let region = clip_region(
                RECT {
                    left: 0,
                    top: 0,
                    right: width,
                    bottom: height,
                },
                radius(dpi),
            );
            assert!(!region.is_null());
            for y in [0, height - 1] {
                assert_eq!(PtInRegion(region, cut - 1, y), 0);
                assert_ne!(PtInRegion(region, cut, y), 0);
                assert_ne!(PtInRegion(region, width - cut - 1, y), 0);
                assert_eq!(PtInRegion(region, width - cut, y), 0);
            }
            DeleteObject(region);
        }
    }
}
