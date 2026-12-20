//! Modeless native About window. Static text and the real push button retain
//! stock Windows accessibility semantics; only their chrome is styled.
use super::{icon, w, Theme};
use std::{
    cell::Cell,
    mem::size_of,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::{LibraryLoader::GetModuleHandleW, Registry::*},
    UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED},
        HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow},
        Input::KeyboardAndMouse::{SetFocus, VK_ESCAPE},
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

const CLASS: &str = "Denwir.AppLauncher.About.v1";
const CAPTION: &str = "О программе — AppLauncher";
const VERSION: &str = concat!("Версия ", env!("CARGO_PKG_VERSION"));
const DESCRIPTION: &str =
    "Объединяйте приложения в профили и запускайте их по порядку одним действием.";
const CLOSE: i32 = IDOK;
const TITLE: i32 = 202;
const SUBTITLE: i32 = 203;
const RELEASE: i32 = 204;
const BODY: i32 = 205;
const STYLE: u32 = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
const EX_STYLE: u32 = WS_EX_TOOLWINDOW | WS_EX_DLGMODALFRAME | WS_EX_CONTROLPARENT;
const CLIENT_WIDTH: i32 = 432;
const CLIENT_HEIGHT: i32 = 246;

#[derive(Clone, Copy)]
struct Palette {
    base: u32,
    panel: u32,
    line: u32,
    text: u32,
    muted: u32,
    accent: u32,
    ink: u32,
    active: u32,
    dark: bool,
}
const fn rgb(n: u32) -> u32 {
    ((n & 255) << 16) | (n & 0xff00) | ((n >> 16) & 255)
}
// Graphite + Mint tokens from the approved editor and result mockups.
const DARK: Palette = Palette {
    base: rgb(0x141c2b),
    panel: rgb(0x192335),
    line: rgb(0x2c3b51),
    text: rgb(0xeaf1fa),
    muted: rgb(0xaab8ca),
    accent: rgb(0x83ead4),
    ink: rgb(0x092926),
    active: rgb(0xa8f3e4),
    dark: true,
};
const LIGHT: Palette = Palette {
    base: rgb(0xf5f7fb),
    panel: rgb(0xedf2f8),
    line: rgb(0xcbd6e5),
    text: rgb(0x18263c),
    muted: rgb(0x435672),
    accent: rgb(0x117366),
    ink: rgb(0xffffff),
    active: rgb(0x0d6258),
    dark: false,
};

#[derive(Clone, Copy)]
struct About {
    hwnd: HWND,
    theme: Theme,
    palette: Palette,
    dpi: i32,
    fonts: [HFONT; 3],
    image: HICON,
}
thread_local! {
    static WINDOW: Cell<Option<About>> = const { Cell::new(None) };
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
}

fn dpi(v: u32) -> i32 {
    v.clamp(72, 768) as i32
}
fn scale(n: i32, d: i32) -> i32 {
    (n * d + 48) / 96
}

unsafe fn palette(theme: Theme) -> Palette {
    let mut hc = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    if SystemParametersInfoW(
        SPI_GETHIGHCONTRAST,
        hc.cbSize,
        (&mut hc as *mut HIGHCONTRASTW).cast(),
        0,
    ) != 0
        && hc.dwFlags & HCF_HIGHCONTRASTON != 0
    {
        return Palette {
            base: GetSysColor(COLOR_WINDOW),
            panel: GetSysColor(COLOR_WINDOW),
            line: GetSysColor(COLOR_WINDOWTEXT),
            text: GetSysColor(COLOR_WINDOWTEXT),
            muted: GetSysColor(COLOR_WINDOWTEXT),
            accent: GetSysColor(COLOR_HIGHLIGHT),
            ink: GetSysColor(COLOR_HIGHLIGHTTEXT),
            active: GetSysColor(COLOR_HIGHLIGHT),
            dark: false,
        };
    }
    let dark = match theme {
        Theme::Dark => true,
        Theme::Light => false,
        Theme::System => {
            let mut value = 1u32;
            let mut len = size_of::<u32>() as u32;
            RegGetValueW(
                HKEY_CURRENT_USER,
                w("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize").as_ptr(),
                w("AppsUseLightTheme").as_ptr(),
                RRF_RT_REG_DWORD,
                null_mut(),
                (&mut value as *mut u32).cast(),
                &mut len,
            ) == 0
                && value == 0
        }
    };
    if dark {
        DARK
    } else {
        LIGHT
    }
}

unsafe fn native_frame(h: HWND, p: Palette) {
    let dark = i32::from(p.dark);
    // The DWM caption and native Close button stay available to keyboard and Narrator.
    DwmSetWindowAttribute(
        h,
        DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
        (&dark as *const i32).cast(),
        size_of::<i32>() as u32,
    );
    let round = DWMWCP_ROUND;
    DwmSetWindowAttribute(
        h,
        DWMWA_WINDOW_CORNER_PREFERENCE as u32,
        (&round as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
        size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
    );
}

unsafe fn make_font(logical: i32, weight: i32, d: i32) -> HFONT {
    CreateFontW(
        -scale(logical, d),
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
        w("Segoe UI").as_ptr(),
    )
}
fn font_or_default(f: HFONT) -> HFONT {
    if f.is_null() {
        unsafe { GetStockObject(DEFAULT_GUI_FONT) as HFONT }
    } else {
        f
    }
}
unsafe fn discard_resources(fonts: [HFONT; 3], image: HICON) {
    for f in fonts {
        if !f.is_null() {
            DeleteObject(f);
        }
    }
    if !image.is_null() {
        DestroyIcon(image);
    }
}
unsafe fn replace_resources(mut current: About) {
    let old = (current.fonts, current.image);
    current.fonts = [
        make_font(25, FW_SEMIBOLD as i32, current.dpi),
        make_font(14, FW_NORMAL as i32, current.dpi),
        make_font(14, FW_SEMIBOLD as i32, current.dpi),
    ];
    current.image = icon(scale(52, current.dpi));
    WINDOW.set(Some(current));
    for (id, index) in [
        (TITLE, 0),
        (SUBTITLE, 1),
        (RELEASE, 2),
        (BODY, 1),
        (CLOSE, 2),
    ] {
        SendMessageW(
            GetDlgItem(current.hwnd, id),
            WM_SETFONT,
            font_or_default(current.fonts[index]) as usize,
            1,
        );
    }
    SendMessageW(
        current.hwnd,
        WM_SETICON,
        ICON_SMALL as usize,
        current.image as isize,
    );
    SendMessageW(
        current.hwnd,
        WM_SETICON,
        ICON_BIG as usize,
        current.image as isize,
    );
    discard_resources(old.0, old.1);
}

unsafe fn child(h: HWND, id: i32, class: &str, text: &str, style: u32) -> HWND {
    CreateWindowExW(
        0,
        w(class).as_ptr(),
        w(text).as_ptr(),
        WS_CHILD | WS_VISIBLE | style,
        0,
        0,
        0,
        0,
        h,
        id as isize as HMENU,
        GetModuleHandleW(null()),
        null(),
    )
}

fn bounds(d: i32) -> RECT {
    RECT {
        right: scale(CLIENT_WIDTH, d),
        bottom: scale(CLIENT_HEIGHT, d),
        ..Default::default()
    }
}
unsafe fn centered(placement: HWND, owner: HWND) -> RECT {
    let anchor = if !placement.is_null() && IsWindowVisible(placement) != 0 {
        placement
    } else {
        owner
    };
    let d = if anchor.is_null() {
        96
    } else {
        dpi(GetDpiForWindow(anchor))
    };
    let mon = MonitorFromWindow(anchor, MONITOR_DEFAULTTOPRIMARY);
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let mut outer = bounds(d);
    AdjustWindowRectExForDpi(&mut outer, STYLE, 0, EX_STYLE, d as u32);
    let width = outer.right - outer.left;
    let height = outer.bottom - outer.top;
    if GetMonitorInfoW(mon, &mut info) == 0 {
        return RECT {
            left: CW_USEDEFAULT,
            top: CW_USEDEFAULT,
            right: width,
            bottom: height,
        };
    }
    let work = info.rcWork;
    let x = work.left + ((work.right - work.left - width) / 2).max(0);
    let y = work.top + ((work.bottom - work.top - height) / 2).max(0);
    RECT {
        left: x,
        top: y,
        right: width,
        bottom: height,
    }
}

unsafe fn layout(a: About) {
    let mut r = RECT::default();
    GetClientRect(a.hwnd, &mut r);
    let s = |n| scale(n, a.dpi);
    let gutter = s(24);
    let title_x = s(92);
    let info_x = s(40);
    let footer = r.bottom - s(57);
    for (id, x, y, width, height) in [
        (TITLE, title_x, s(22), r.right - title_x - gutter, s(31)),
        (SUBTITLE, title_x, s(55), r.right - title_x - gutter, s(24)),
        (RELEASE, info_x, s(107), r.right - info_x * 2, s(22)),
        (BODY, info_x, s(136), r.right - info_x * 2, s(43)),
        (
            CLOSE,
            r.right - gutter - s(112),
            footer + s(12),
            s(112),
            s(34),
        ),
    ] {
        MoveWindow(GetDlgItem(a.hwnd, id), x, y, width.max(0), height, 1);
    }
}

pub(super) unsafe fn show(owner: HWND, placement: HWND, theme: Theme) {
    if let Some(mut a) = WINDOW.get().filter(|a| IsWindow(a.hwnd) != 0) {
        a.theme = theme;
        a.palette = palette(theme);
        WINDOW.set(Some(a));
        native_frame(a.hwnd, a.palette);
        RedrawWindow(
            a.hwnd,
            null(),
            null_mut(),
            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
        );
        ShowWindow(a.hwnd, SW_SHOWNORMAL);
        SetForegroundWindow(a.hwnd);
        SetFocus(GetDlgItem(a.hwnd, CLOSE));
        return;
    }
    let name = w(CLASS);
    let inst = GetModuleHandleW(null());
    if !REGISTERED.get() {
        let c = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc),
            hInstance: inst,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: name.as_ptr(),
            ..Default::default()
        };
        if RegisterClassExW(&c) == 0 {
            return;
        }
        REGISTERED.set(true);
    }
    let b = centered(placement, owner);
    let h = CreateWindowExW(
        EX_STYLE,
        name.as_ptr(),
        w(CAPTION).as_ptr(),
        STYLE,
        b.left,
        b.top,
        b.right,
        b.bottom,
        owner,
        null_mut(),
        inst,
        null(),
    );
    if h.is_null() {
        return;
    }
    let a = About {
        hwnd: h,
        theme,
        palette: palette(theme),
        dpi: dpi(GetDpiForWindow(h)),
        fonts: [null_mut(); 3],
        image: null_mut(),
    };
    WINDOW.set(Some(a));
    let needed = [
        child(h, TITLE, "STATIC", "AppLauncher", 0),
        child(h, SUBTITLE, "STATIC", "Запуск приложений по профилям", 0),
        child(h, RELEASE, "STATIC", VERSION, 0),
        child(h, BODY, "STATIC", DESCRIPTION, 0),
        child(
            h,
            CLOSE,
            "BUTTON",
            "Закрыть",
            WS_TABSTOP | BS_OWNERDRAW as u32,
        ),
    ];
    if needed.iter().any(|c| c.is_null())
        || SetWindowSubclass(needed[4], Some(close_button_proc), 1, 0) == 0
    {
        DestroyWindow(h);
        return;
    }
    replace_resources(a);
    native_frame(h, a.palette);
    layout(a);
    ShowWindow(h, SW_SHOWNORMAL);
    SetForegroundWindow(h);
    SetFocus(needed[4]);
}

unsafe extern "system" fn close_button_proc(
    h: HWND,
    m: u32,
    wp: usize,
    lp: isize,
    id: usize,
    _: usize,
) -> isize {
    if m == WM_KEYDOWN && wp == VK_ESCAPE as usize {
        PostMessageW(GetParent(h), WM_CLOSE, 0, 0);
        return 0;
    }
    // A standard single button handles Space, but needs explicit Enter in a
    // modeless non-dialog window.
    if m == WM_KEYDOWN && wp == b'\r' as usize {
        PostMessageW(GetParent(h), WM_CLOSE, 0, 0);
        return 0;
    }
    if m == WM_NCDESTROY {
        RemoveWindowSubclass(h, Some(close_button_proc), id);
    }
    DefSubclassProc(h, m, wp, lp)
}

unsafe fn fill(dc: HDC, rect: RECT, color: u32) {
    SetDCBrushColor(dc, color);
    FillRect(dc, &rect, GetStockObject(DC_BRUSH) as HBRUSH);
}
unsafe fn rounded(dc: HDC, r: RECT, radius: i32, bg: u32, line: u32) {
    let brush = SelectObject(dc, GetStockObject(DC_BRUSH));
    let pen = SelectObject(dc, GetStockObject(DC_PEN));
    SetDCBrushColor(dc, bg);
    SetDCPenColor(dc, line);
    RoundRect(dc, r.left, r.top, r.right, r.bottom, radius, radius);
    SelectObject(dc, pen);
    SelectObject(dc, brush);
}
unsafe fn paint(h: HWND, a: About) {
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(h, &mut ps);
    let mut r = RECT::default();
    GetClientRect(h, &mut r);
    let s = |n| scale(n, a.dpi);
    let p = a.palette;
    fill(dc, r, p.base);
    let info = RECT {
        left: s(24),
        top: s(92),
        right: r.right - s(24),
        bottom: s(188),
    };
    rounded(dc, info, s(14), p.panel, p.line);
    let footer = r.bottom - s(57);
    fill(dc, RECT { top: footer, ..r }, p.panel);
    fill(
        dc,
        RECT {
            top: footer,
            bottom: footer + 1,
            ..r
        },
        p.line,
    );
    if !a.image.is_null() {
        DrawIconEx(
            dc,
            s(24),
            s(24),
            a.image,
            s(52),
            s(52),
            0,
            null_mut(),
            DI_NORMAL,
        );
    }
    EndPaint(h, &ps);
}
unsafe fn draw_button(a: About, d: &DRAWITEMSTRUCT) {
    let p = a.palette;
    let mut r = d.rcItem;
    let dc = d.hDC;
    fill(dc, r, p.panel);
    let bg = if d.itemState & ODS_SELECTED != 0 {
        p.active
    } else {
        p.accent
    };
    rounded(dc, r, scale(10, a.dpi), bg, bg);
    let font = SelectObject(dc, font_or_default(a.fonts[2]));
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, p.ink);
    DrawTextW(
        dc,
        w("Закрыть").as_ptr(),
        -1,
        &mut r,
        DT_SINGLELINE | DT_VCENTER | DT_CENTER,
    );
    SelectObject(dc, font);
    if d.itemState & ODS_FOCUS != 0 {
        let mut focus = r;
        InflateRect(&mut focus, -scale(3, a.dpi), -scale(3, a.dpi));
        DrawFocusRect(dc, &focus);
    }
}
unsafe extern "system" fn proc(h: HWND, m: u32, wp: usize, lp: isize) -> isize {
    if let Some(mut a) = WINDOW.get().filter(|a| a.hwnd == h) {
        match m {
            WM_CLOSE => {
                DestroyWindow(h);
                return 0;
            }
            WM_COMMAND if (wp & 0xffff) == CLOSE as usize && (wp >> 16) == BN_CLICKED as usize => {
                PostMessageW(h, WM_CLOSE, 0, 0);
                return 0;
            }
            WM_KEYDOWN if wp == VK_ESCAPE as usize || wp == b'\r' as usize => {
                PostMessageW(h, WM_CLOSE, 0, 0);
                return 0;
            }
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                paint(h, a);
                return 0;
            }
            WM_CTLCOLORSTATIC => {
                let dc = wp as HDC;
                let id = GetDlgCtrlID(lp as HWND);
                let p = a.palette;
                let bg = if matches!(id, RELEASE | BODY) {
                    p.panel
                } else {
                    p.base
                };
                let fg = if matches!(id, SUBTITLE | BODY) {
                    p.muted
                } else {
                    p.text
                };
                SetBkMode(dc, TRANSPARENT as i32);
                SetBkColor(dc, bg);
                SetTextColor(dc, fg);
                SetDCBrushColor(dc, bg);
                return GetStockObject(DC_BRUSH) as isize;
            }
            WM_DRAWITEM if wp == CLOSE as usize && lp != 0 => {
                draw_button(a, &*(lp as *const DRAWITEMSTRUCT));
                return 1;
            }
            WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE => {
                a.palette = palette(a.theme);
                WINDOW.set(Some(a));
                native_frame(h, a.palette);
                RedrawWindow(
                    h,
                    null(),
                    null_mut(),
                    RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
                );
                return 0;
            }
            WM_DPICHANGED if lp != 0 => {
                a.dpi = dpi((wp & 0xffff) as u32);
                let r = *(lp as *const RECT);
                SetWindowPos(
                    h,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                replace_resources(a);
                layout(a);
                InvalidateRect(h, null(), 0);
                return 0;
            }
            WM_NCDESTROY => {
                WINDOW.set(None);
                let result = DefWindowProcW(h, m, wp, lp);
                discard_resources(a.fonts, a.image);
                return result;
            }
            _ => {}
        }
    }
    DefWindowProcW(h, m, wp, lp)
}
