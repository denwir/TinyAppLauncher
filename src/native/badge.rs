//! Layered taskbar badge with an event-driven hover highlight.
use super::*;

pub(super) unsafe fn hover(hwnd: HWND, hovered: bool) {
    let mut r = RECT::default();
    if IsWindowVisible(hwnd) != 0 && GetWindowRect(hwnd, &mut r) != 0 {
        let dpi = match GetDpiForWindow(hwnd) {
            0 => 96,
            dpi => dpi as i32,
        };
        pixels(
            hwnd,
            (r.left, r.top, r.right - r.left, r.bottom - r.top),
            dpi,
            hovered,
        );
    }
}

pub(super) unsafe fn pixels(hwnd: HWND, slot: Slot, dpi: i32, hovered: bool) -> bool {
    let (_, _, width, height) = slot;
    if !(1..=256).contains(&width) || !(1..=256).contains(&height) {
        return false;
    }
    let n = ((25 * dpi + 48) / 96).clamp(1, width.min(height));
    let image = icon(n);
    if image.is_null() {
        return false;
    }
    let updated = layered::update(hwnd, slot, |dc, bits| {
        let pixel_count = (width * height) as usize;
        bits.write_bytes(0, pixel_count);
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
        // SAFETY: layered::update created this writable DIB at the validated slot
        // size, and GdiFlush completed GDI access before the Rust slice is built.
        let rgba = std::slice::from_raw_parts_mut(bits, pixel_count);
        if !drawn || !rgba.iter().any(|pixel| pixel[3] != 0) {
            return false;
        }
        let high = hovered && surface::contrast();
        let accent = if high {
            GetSysColor(COLOR_HIGHLIGHT)
        } else {
            RGB_MINT
        };
        let radius = corners::radius(dpi).clamp(1, (width.min(height) / 2).max(1));
        for (i, pixel) in rgba.iter_mut().enumerate() {
            let x = i as i32 % width;
            let y = i as i32 / width;
            let (outer, inside) =
                corners::coverage(x.min(width - 1 - x), y.min(height - 1 - y), radius);
            if outer == 0 {
                continue;
            }
            let weighted = if high {
                255 * outer
            } else if hovered {
                148 * (outer - inside) + 42 * inside
            } else {
                // Keep the same rounded hit area before and during hover.
                corners::FULL_COVERAGE
            };
            let alpha = (weighted + corners::FULL_COVERAGE / 2) / corners::FULL_COVERAGE;
            blend_behind_icon(pixel, accent, (alpha as u8).max(1));
        }
        true
    });
    DestroyIcon(image);
    updated
}
const RGB_MINT: u32 = 0x00d4ea83;

fn blend_behind_icon(pixel: &mut [u8; 4], color: u32, alpha: u8) {
    // Both layers use premultiplied BGRA. Include the plate even at the
    // translucent edges of the icon so the taskbar cannot show through there.
    let remaining = u32::from(255 - pixel[3]) * u32::from(alpha);
    for (channel, shift) in pixel[..3].iter_mut().zip([16, 8, 0]) {
        let value = (color >> shift) & 0xff;
        *channel = channel.saturating_add(((value * remaining + 32_512) / 65_025) as u8);
    }
    pixel[3] = pixel[3].saturating_add(((remaining + 127) / 255) as u8);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_fill_blends_through_the_translucent_icon_edge() {
        let mut edge = [20, 15, 10, 64];
        blend_behind_icon(&mut edge, RGB_MINT, 42);
        assert_eq!(edge, [46, 44, 26, 95]);

        let mut opaque = [38, 29, 20, 255];
        blend_behind_icon(&mut opaque, RGB_MINT, 42);
        assert_eq!(opaque, [38, 29, 20, 255]);
    }
}
