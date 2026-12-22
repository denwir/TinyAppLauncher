//! Modeless native About window. Static text and the real push button retain
//! stock Windows accessibility semantics; only their chrome is styled.
use super::{icon, localize, typography, w, Text, Theme};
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
const CAPTION: Text = ("О программе — AppLauncher", "About AppLauncher");
const VERSION: Text = (
    concat!("Версия ", env!("CARGO_PKG_VERSION")),
    concat!("Version ", env!("CARGO_PKG_VERSION")),
);
const DESCRIPTION: Text = (
    "Объединяйте приложения в профили и запускайте их по порядку одним действием.",
    "Group applications into profiles and launch them in order with one action.",
);
const CLOSE: i32 = IDOK;
const TITLE: i32 = 202;
const RELEASE: i32 = 204;
const BODY: i32 = 205;
const STYLE: u32 = WS_POPUP | WS_CAPTION | WS_CLIPCHILDREN;
const EX_STYLE: u32 = WS_EX_TOOLWINDOW | WS_EX_DLGMODALFRAME | WS_EX_CONTROLPARENT;
const CLIENT_WIDTH: i32 = 456;
const CLIENT_HEIGHT: i32 = 262;
const GUTTER: i32 = 20;
const CARD_TOP: i32 = 20;
const CARD_HEIGHT: i32 = 144;
const CARD_INSET: i32 = 16;
const ICON_SIZE: i32 = 52;
const FOOTER_HEIGHT: i32 = 76;
const BUTTON_WIDTH: i32 = 120;
const BUTTON_HEIGHT: i32 = 36;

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
    // Keep the DWM caption. Closing uses the accessible button in the window body.
    DwmSetWindowAttribute(
        h,
        DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
        (&dark as *const i32).cast(),
        size_of::<i32>() as u32,
    );
    super::corners::native(h, super::surface::contrast());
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
        typography::font(typography::TEXT, 25, FW_SEMIBOLD as i32, current.dpi),
        typography::font(typography::TEXT, 14, FW_NORMAL as i32, current.dpi),
        typography::font(typography::TEXT, 14, FW_SEMIBOLD as i32, current.dpi),
    ];
    current.image = icon(scale(ICON_SIZE, current.dpi));
    WINDOW.set(Some(current));
    for (id, index) in [(TITLE, 0), (RELEASE, 1), (BODY, 1), (CLOSE, 2)] {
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
    let gutter = s(GUTTER);
    let text_x = s(GUTTER + CARD_INSET + ICON_SIZE + 20);
    let text_width = r.right - gutter - s(CARD_INSET) - text_x;
    let button_x = r.right - gutter - s(BUTTON_WIDTH);
    let action_y = r.bottom - s((FOOTER_HEIGHT + BUTTON_HEIGHT) / 2);
    for (id, x, y, width, height) in [
        (TITLE, text_x, s(CARD_TOP + 16), text_width, s(32)),
        (BODY, text_x, s(CARD_TOP + 60), text_width, s(60)),
        (
            RELEASE,
            gutter,
            action_y + s(9),
            button_x - gutter - s(12),
            s(22),
        ),
        (CLOSE, button_x, action_y, s(BUTTON_WIDTH), s(BUTTON_HEIGHT)),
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
        w(localize(CAPTION)).as_ptr(),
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
    let close = child(
        h,
        CLOSE,
        "BUTTON",
        tr!("Закрыть", "Close"),
        WS_TABSTOP | BS_OWNERDRAW as u32,
    );
    let needed = [
        child(h, TITLE, "STATIC", "AppLauncher", 0),
        child(h, BODY, "STATIC", localize(DESCRIPTION), 0),
        child(h, RELEASE, "STATIC", localize(VERSION), 0),
        close,
    ];
    if needed.iter().any(|c| c.is_null())
        || SetWindowSubclass(close, Some(close_button_proc), 1, 0) == 0
    {
        DestroyWindow(h);
        return;
    }
    super::ui::attach_button_hover(close);
    replace_resources(a);
    native_frame(h, a.palette);
    layout(a);
    ShowWindow(h, SW_SHOWNORMAL);
    SetForegroundWindow(h);
    SetFocus(close);
}

pub(super) unsafe fn refresh_language() {
    if let Some(a) = WINDOW.get() {
        SetWindowTextW(a.hwnd, w(localize(CAPTION)).as_ptr());
        for (id, text) in [
            (BODY, localize(DESCRIPTION)),
            (RELEASE, localize(VERSION)),
            (CLOSE, tr!("Закрыть", "Close")),
        ] {
            SetWindowTextW(GetDlgItem(a.hwnd, id), w(text).as_ptr());
        }
        RedrawWindow(a.hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
    }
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
unsafe fn paint(h: HWND, a: About) {
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(h, &mut ps);
    let mut r = RECT::default();
    GetClientRect(h, &mut r);
    let s = |n| scale(n, a.dpi);
    let p = a.palette;
    fill(dc, r, p.base);
    let card = RECT {
        left: s(GUTTER),
        top: s(CARD_TOP),
        right: r.right - s(GUTTER),
        bottom: s(CARD_TOP + CARD_HEIGHT),
    };
    super::corners::control(dc, card, a.dpi, p.base, p.panel, p.line);
    let footer = r.bottom - s(FOOTER_HEIGHT);
    fill(
        dc,
        RECT {
            top: footer,
            bottom: footer + 1,
            left: card.left,
            right: card.right,
        },
        p.line,
    );
    if !a.image.is_null() {
        DrawIconEx(
            dc,
            s(GUTTER + CARD_INSET),
            s(CARD_TOP + 22),
            a.image,
            s(ICON_SIZE),
            s(ICON_SIZE),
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
    fill(dc, r, p.base);
    let hot = super::ui::button_hovered(d.hwndItem);
    let bg = if d.itemState & ODS_SELECTED != 0 || hot {
        p.active
    } else {
        p.accent
    };
    let border = if hot && d.itemState & ODS_FOCUS == 0 {
        p.ink
    } else {
        super::corners::focus_border(d.itemState & ODS_FOCUS != 0, bg, bg, p.ink, p.text)
    };
    super::corners::control(dc, r, a.dpi, p.base, bg, border);
    let font = SelectObject(dc, font_or_default(a.fonts[2]));
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, p.ink);
    DrawTextW(
        dc,
        w(tr!("Закрыть", "Close")).as_ptr(),
        -1,
        &mut r,
        DT_SINGLELINE | DT_VCENTER | DT_CENTER,
    );
    SelectObject(dc, font);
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
                let bg = if matches!(id, TITLE | BODY) {
                    p.panel
                } else {
                    p.base
                };
                let fg = if matches!(id, RELEASE | BODY) {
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
