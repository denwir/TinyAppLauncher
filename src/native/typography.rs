use super::*;

pub(super) const TEXT: &str = "Segoe UI";
pub(super) const SYMBOLS: &str = "Segoe Fluent Icons";

pub(super) unsafe fn font(face: &str, size: i32, weight: i32, dpi: i32) -> HFONT {
    CreateFontW(
        -((size * dpi + 48) / 96),
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,
        CLEARTYPE_QUALITY as u32,
        DEFAULT_PITCH as u32,
        w(face).as_ptr(),
    )
}

#[cfg(test)]
#[test]
fn text_and_symbol_fonts_request_cleartype_at_each_scale() {
    for (face, size) in [(TEXT, 14), ("Segoe UI Variable Text", 12), (SYMBOLS, 16)] {
        for dpi in [96, 144] {
            unsafe {
                let handle = font(face, size, FW_NORMAL as i32, dpi);
                assert!(!handle.is_null());
                let mut descriptor = LOGFONTW::default();
                let read = GetObjectW(
                    handle,
                    size_of::<LOGFONTW>() as i32,
                    (&mut descriptor as *mut LOGFONTW).cast(),
                );
                DeleteObject(handle);
                assert_eq!(read, size_of::<LOGFONTW>() as i32);
                assert_eq!(descriptor.lfQuality, CLEARTYPE_QUALITY);
                assert_eq!(descriptor.lfHeight, -((size * dpi + 48) / 96));
            }
        }
    }
}
