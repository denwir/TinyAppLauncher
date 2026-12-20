//! Native drawing for the approved Graphite + Mint editor, using standard
//! BUTTON/LISTBOX/EDIT controls for focus, screen readers and keyboard input.
//! All geometry is in DIPs; paint only in response to invalidations.
use super::*;
#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub base: u32,
    pub panel: u32,
    pub card: u32,
    pub line: u32,
    pub text: u32,
    pub muted: u32,
    pub accent: u32,
    pub quiet: u32,
    high: bool,
    pub ink: u32,
    pub active: u32,
    pub selected_text: u32,
    pub disabled: u32,
}
const fn rgb(n: u32) -> u32 {
    ((n & 255) << 16) | (n & 0xff00) | ((n >> 16) & 255)
}
const DARK: Palette = Palette {
    base: rgb(0x141c2b),
    panel: rgb(0x192335),
    card: rgb(0x1d293b),
    line: rgb(0x2c3b51),
    text: rgb(0xeaf1fa),
    muted: rgb(0xaab8ca),
    accent: rgb(0x83ead4),
    quiet: rgb(0x91a5bd),
    high: false,
    ink: rgb(0x092926),
    active: rgb(0x213d42),
    selected_text: rgb(0xeaf1fa),
    disabled: rgb(0x91a5bd),
};
const LIGHT: Palette = Palette {
    base: rgb(0xf5f7fb),
    panel: rgb(0xedf2f8),
    card: rgb(0xffffff),
    line: rgb(0xcbd6e5),
    text: rgb(0x18263c),
    muted: rgb(0x435672),
    accent: rgb(0x117366),
    quiet: rgb(0x4c607a),
    high: false,
    ink: rgb(0xffffff),
    active: rgb(0xdceeea),
    selected_text: rgb(0x18263c),
    disabled: rgb(0x607080),
};
thread_local! {static PAL:Cell<Palette>=const{Cell::new(DARK)};}
pub(super) fn pal() -> Palette {
    PAL.get()
}
pub(super) unsafe fn set_palette(dark: bool, high: bool) {
    PAL.set(if high {
        Palette {
            base: GetSysColor(COLOR_WINDOW),
            panel: GetSysColor(COLOR_WINDOW),
            card: GetSysColor(COLOR_BTNFACE),
            line: GetSysColor(COLOR_WINDOWTEXT),
            text: GetSysColor(COLOR_WINDOWTEXT),
            muted: GetSysColor(COLOR_WINDOWTEXT),
            accent: GetSysColor(COLOR_HIGHLIGHT),
            quiet: GetSysColor(COLOR_WINDOWTEXT),
            high: true,
            ink: GetSysColor(COLOR_HIGHLIGHTTEXT),
            active: GetSysColor(COLOR_HIGHLIGHT),
            selected_text: GetSysColor(COLOR_HIGHLIGHTTEXT),
            disabled: GetSysColor(COLOR_GRAYTEXT),
        }
    } else if dark {
        DARK
    } else {
        LIGHT
    });
}
pub(super) unsafe fn font(size: i32, weight: i32, d: i32) -> HFONT {
    CreateFontW(
        -((size * d + 48) / 96),
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        w("Segoe UI").as_ptr(),
    )
}
pub(super) unsafe fn fill(dc: HDC, r: RECT, color: u32) {
    SetDCBrushColor(dc, color);
    FillRect(dc, &r, GetStockObject(DC_BRUSH) as HBRUSH);
}
struct Canvas {
    dc: HDC,
    d: i32,
    r: RECT,
    p: Palette,
}
impl Canvas {
    fn dx(&self, v: i32) -> i32 {
        (v * self.d + 48).div_euclid(96)
    }
    fn rr(&self, x: i32, y: i32, w: i32, h: i32) -> RECT {
        RECT {
            left: self.r.left + self.dx(x),
            top: self.r.top + self.dx(y),
            right: self.r.left + self.dx(x + w),
            bottom: self.r.top + self.dx(y + h),
        }
    }
    fn width(&self) -> i32 {
        ((self.r.right - self.r.left) * 96 + self.d / 2) / self.d
    }
    fn height(&self) -> i32 {
        ((self.r.bottom - self.r.top) * 96 + self.d / 2) / self.d
    }
    unsafe fn rect(&self, x: i32, y: i32, w: i32, h: i32, col: u32) {
        fill(self.dc, self.rr(x, y, w, h), col)
    }
    #[allow(clippy::too_many_arguments)]
    unsafe fn round(&self, x: i32, y: i32, w: i32, h: i32, r: i32, fillcolor: u32, stroke: u32) {
        let dc = self.dc;
        let rf = self.rr(x, y, w, h);
        let oldbrush = SelectObject(dc, GetStockObject(DC_BRUSH));
        let oldpen = SelectObject(dc, GetStockObject(DC_PEN));
        SetDCBrushColor(dc, fillcolor);
        SetDCPenColor(dc, stroke);
        let diameter = self.dx(r * 2);
        RoundRect(dc, rf.left, rf.top, rf.right, rf.bottom, diameter, diameter);
        SelectObject(dc, oldpen);
        SelectObject(dc, oldbrush);
    }
    #[allow(clippy::too_many_arguments)]
    unsafe fn txt(
        &self,
        s: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        sz: i32,
        bold: bool,
        c: u32,
        align: u32,
    ) {
        if s.is_empty() || w <= 0 || h <= 0 {
            return;
        }
        let dc = self.dc;
        let f = font(sz, if bold { 700 } else { 400 }, self.d);
        let old = if f.is_null() {
            null_mut()
        } else {
            SelectObject(dc, f)
        };
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, c);
        let mut r = self.rr(x, y, w, h);
        let s = wstr(s);
        DrawTextW(dc, s.as_ptr(), s.len() as i32, &mut r, align | DT_NOPREFIX);
        if !old.is_null() {
            SelectObject(dc, old);
        }
        if !f.is_null() {
            DeleteObject(f);
        }
    }
    unsafe fn toggle(&self, x: i32, y: i32, t: f32) {
        let enabled = t >= 0.5;
        let p = self.p;
        self.round(
            x,
            y,
            34,
            18,
            9,
            if enabled { p.accent } else { p.base },
            if enabled { p.accent } else { p.quiet },
        );
        let knob = x + 3 + (15.0 * t).round() as i32;
        self.round(
            knob,
            y + 3,
            12,
            12,
            6,
            if enabled { p.ink } else { p.quiet },
            if enabled { p.ink } else { p.quiet },
        );
    }
    unsafe fn focus(&self, r: RECT) {
        DrawFocusRect(self.dc, &r);
    }
}
fn wstr(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}
const ONE: u32 = DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS;
const CENTER: u32 = DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS;
unsafe fn row_string(d: &DRAWITEMSTRUCT) -> String {
    if d.itemID == u32::MAX {
        return String::new();
    }
    let len = SendMessageW(d.hwndItem, LB_GETTEXTLEN, d.itemID as usize, 0);
    if !(0..=33280).contains(&len) {
        return String::new();
    }
    let mut buf = vec![0u16; len as usize + 1];
    let n = SendMessageW(
        d.hwndItem,
        LB_GETTEXT,
        d.itemID as usize,
        buf.as_mut_ptr() as isize,
    );
    if n < 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..(n as usize).min(buf.len())])
}
unsafe fn draw_row(a: &Canvas, d: &DRAWITEMSTRUCT, id: usize) {
    let p = a.p;
    let h = a.height();
    let w = a.width();
    let v = row_string(d);
    let parts: Vec<&str> = v.split('\t').collect();
    let picked = (d.itemState & ODS_SELECTED) != 0;
    let focus = d.itemState & ODS_FOCUS != 0 && GetFocus() == d.hwndItem;
    if id == PROFILES {
        a.rect(0, 0, w, h, p.panel);
        if v.is_empty() {
            return;
        }
        if picked && PAGE.get() != Page::General {
            a.round(1, 2, w - 2, h - 6, 8, p.active, p.line);
        }
        let title = parts.first().copied().unwrap_or("");
        let count = parts.get(1).copied().unwrap_or("");
        let is_primary = parts.get(2).is_some_and(|s| !s.is_empty());
        let fg = if picked && PAGE.get() != Page::General {
            p.selected_text
        } else {
            p.text
        };
        let muted = if picked && PAGE.get() != Page::General && p.high {
            fg
        } else {
            p.muted
        };
        a.round(11, (h - 30) / 2, 30, 30, 8, p.card, p.line);
        a.txt(
            "▤",
            11,
            (h - 30) / 2,
            30,
            30,
            17,
            false,
            if p.high { p.text } else { p.accent },
            CENTER,
        );
        let tail = if is_primary { 24 } else { 5 };
        a.txt(title, 51, 8, w - 51 - tail, 24, 14, true, fg, ONE);
        a.txt(count, 51, 31, w - 51 - tail, 23, 12, false, muted, ONE);
        if is_primary {
            a.txt("★", w - 25, 0, 20, h, 14, true, fg, CENTER);
        }
    } else {
        a.rect(0, 0, w, h, p.base);
        if v.is_empty() {
            return;
        }
        let base = if picked {
            if p.high {
                p.active
            } else {
                p.panel
            }
        } else {
            p.card
        };
        let fg = if picked && p.high {
            p.selected_text
        } else {
            p.text
        };
        let quiet = if picked && p.high { fg } else { p.quiet };
        let count = SendMessageW(d.hwndItem, LB_GETCOUNT, 0, 0).max(0) as u32;
        let top = d.itemID == 0;
        let last = d.itemID.saturating_add(1) >= count;
        let save = SaveDC(a.dc);
        if save != 0 {
            IntersectClipRect(a.dc, a.r.left, a.r.top, a.r.right, a.r.bottom);
        }
        if save != 0 && (top || last) {
            let y = if top { 0 } else { -10 };
            a.round(0, y, w, h - y + if last { 0 } else { 10 }, 9, base, p.line);
        } else {
            a.rect(0, 0, w, h, base);
            a.rect(0, 0, 1, h, p.line);
            a.rect(w - 1, 0, 1, h, p.line);
        }
        if !top {
            a.rect(0, 0, w, 1, p.line);
        }
        if save != 0 {
            RestoreDC(a.dc, save);
        }
        let rank = parts.first().copied().unwrap_or("");
        let name = parts.get(1).copied().unwrap_or("");
        let path = parts.get(2).copied().unwrap_or("");
        a.txt(rank, 9, 0, 27, h, 13, false, quiet, CENTER);
        a.txt("⠿", 38, 0, 19, h, 14, false, quiet, CENTER);
        a.round(77, (h - 31) / 2, 31, 31, 7, p.card, p.line);
        let icon = icons::row(d.itemData);
        let at = a.rr(81, (h - 22) / 2, 22, 22);
        let painted = !icon.is_null()
            && DrawIconEx(
                a.dc,
                at.left,
                at.top,
                icon,
                at.right - at.left,
                at.bottom - at.top,
                0,
                null_mut(),
                DI_NORMAL,
            ) != 0;
        if !painted {
            let mark = if path.to_ascii_lowercase().ends_with(".lnk") {
                "↗"
            } else {
                "▷"
            };
            a.txt(mark, 77, (h - 31) / 2, 31, 31, 18, false, p.text, CENTER);
        }
        let room = w - 119 - if picked { 116 } else { 0 };
        a.txt(name, 119, 9, room, 23, 13, true, fg, ONE);
        a.txt(
            path,
            119,
            31,
            room,
            21,
            11,
            false,
            if picked && p.high { fg } else { p.muted },
            ONE,
        );
    }
    if focus {
        a.focus(a.rr(3, 3, w - 6, h - 6));
    }
}
pub(in super::super) unsafe fn draw_item(lp: isize) -> isize {
    if lp == 0 {
        return 0;
    }
    let d = &*(lp as *const DRAWITEMSTRUCT);
    if d.hDC.is_null()
        || d.hwndItem.is_null()
        || !matches!(d.CtlType, ODT_LISTBOX | ODT_BUTTON | ODT_STATIC)
    {
        return 0;
    }
    let a = Canvas {
        dc: d.hDC,
        d: GetDpiForWindow(d.hwndItem).max(96) as i32,
        r: d.rcItem,
        p: pal(),
    };
    let id = d.CtlID as usize;
    let p = a.p;
    let w = a.width();
    let h = a.height();
    if d.CtlType == ODT_LISTBOX {
        draw_row(&a, d, id);
        return 1;
    }
    let t = text(d.hwndItem);
    if d.CtlType == ODT_BUTTON {
        let disabled = d.itemState & ODS_DISABLED != 0;
        let pressed = d.itemState & ODS_SELECTED != 0;
        let primary = matches!(id, SAVE | NEW_PROFILE | COMMIT_APP);
        let outside = if matches!(id, 14 | GENERAL | RUN | 33 | SAVE) {
            p.panel
        } else {
            p.base
        };
        a.rect(0, 0, w, h, outside);
        let mut bg = if primary {
            p.accent
        } else if (id == GENERAL && PAGE.get() == Page::General) || id == PRIMARY {
            p.active
        } else {
            p.card
        };
        if disabled {
            bg = p.panel;
        } else if pressed {
            bg = if primary { p.active } else { p.line };
        }
        let foreground = if disabled {
            p.disabled
        } else if primary && !pressed {
            p.ink
        } else if bg == p.active {
            p.selected_text
        } else {
            p.text
        };
        if id == STARTUP {
            a.rect(0, 0, w, h, p.card);
            a.rect(0, h - 1, w, 1, p.line);
            a.toggle(w - 53, (h - 18) / 2, motion::progress(STARTUP_ON.get()));
            if d.itemState & ODS_FOCUS != 0 {
                a.focus(a.rr(w - 57, (h - 26) / 2, 42, 26));
            }
            return 1;
        } else if matches!(id, THEME | PLACE_VALUE) {
            a.rect(0, 0, w, h, p.card);
            a.rect(0, h - 1, w, 1, p.line);
            a.round(5, (h - 34) / 2, w - 18, 34, 7, bg, p.line);
            a.txt(&t, 14, 0, w - 48, h, 12, false, foreground, ONE);
            a.txt("⌄", w - 36, 0, 18, h, 15, false, foreground, CENTER);
            if d.itemState & ODS_FOCUS != 0 {
                a.focus(a.rr(8, (h - 28) / 2, w - 24, 28));
            }
            return 1;
        } else if id == PRIMARY {
            a.round(0, 0, w, h, 5, p.active, p.active);
        } else if id == GENERAL && PAGE.get() != Page::General && !pressed {
            a.rect(0, 0, w, 1, p.line);
        } else {
            if matches!(id, ROW_UP | ROW_DOWN | ROW_MINUS) {
                let row = if p.high { p.active } else { p.panel };
                a.rect(0, 0, w, h, row);
            }
            a.round(
                0,
                0,
                w,
                h,
                7,
                bg,
                if primary && !disabled {
                    p.accent
                } else {
                    p.line
                },
            );
        }
        let label = match id {
            14 => "+",
            MORE => "···",
            GENERAL => "⚙   Общие настройки",
            ROW_UP => "⌃",
            ROW_DOWN => "⌄",
            ROW_MINUS => "···",
            ADD_CLOSE => "×",
            _ => &t,
        };
        let pad = if matches!(id, PRIMARY | 21 | RUN | NEW_PROFILE | GENERAL) {
            10
        } else {
            3
        };
        a.txt(
            label,
            pad,
            0,
            w - 2 * pad,
            h,
            if matches!(id, 14 | MORE | ROW_UP | ROW_DOWN | ROW_MINUS) {
                17
            } else if id == PRIMARY {
                11
            } else if id == ADD_CLOSE {
                18
            } else if id == GENERAL {
                14
            } else {
                12
            },
            !matches!(id, PRIMARY | GENERAL | ROW_UP | ROW_DOWN | ROW_MINUS),
            if id == PRIMARY && !disabled && !p.high {
                p.accent
            } else if id == GENERAL && PAGE.get() != Page::General && !disabled {
                p.muted
            } else {
                foreground
            },
            if id == GENERAL { ONE } else { CENTER },
        );
        if d.itemState & ODS_FOCUS != 0 {
            a.focus(a.rr(3, 3, w - 6, h - 6));
        }
        return 1;
    }
    let outside = if matches!(id, 12 | FOOT | NOTE) {
        p.panel
    } else {
        p.base
    };
    a.rect(0, 0, w, h, outside);
    match id {
        TITLE | ADD_TITLE => a.txt(
            &t,
            0,
            0,
            w,
            h,
            if id == ADD_TITLE { 24 } else { 28 },
            true,
            p.text,
            ONE,
        ),
        DESC | ADD_DESC | ADD_HINT => a.txt(&t, 0, 0, w, h, 13, false, p.muted, ONE),
        12 | SECTION | APPEARANCE => a.txt(&t, 0, 0, w, h, 12, true, p.quiet, ONE),
        FOOT if PAGE.get() == Page::Profiles => {
            a.toggle(0, (h - 18) / 2, if STARTUP_ON.get() { 1.0 } else { 0.0 });
            a.txt(&t, 43, 0, w - 43, h, 12, false, p.muted, ONE);
        }
        FOOT | NOTE => a.txt(
            &t,
            0,
            0,
            w,
            h,
            12,
            false,
            p.muted,
            if id == NOTE {
                DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS
            } else {
                ONE
            },
        ),
        HINT if PAGE.get() == Page::Profiles
            && IsWindowVisible(GetDlgItem(GetParent(d.hwndItem), NEW_PROFILE as i32)) != 0 =>
        {
            a.txt(
                &t,
                8,
                0,
                w - 16,
                h,
                14,
                false,
                p.muted,
                DT_CENTER | DT_WORDBREAK | DT_END_ELLIPSIS,
            )
        }
        HINT => a.txt(&t, 0, 0, w, h, 12, false, p.muted, ONE),
        EMPTY => a.txt(&t, 0, 0, w, h, 25, true, p.text, CENTER),
        MARK => {
            a.round(0, 0, w, h, 16, p.active, p.line);
            let icon =
                SendMessageW(GetParent(d.hwndItem), WM_GETICON, ICON_BIG as usize, 0) as HICON;
            let icon = if icon.is_null() {
                GetClassLongPtrW(GetParent(d.hwndItem), GCLP_HICON) as HICON
            } else {
                icon
            };
            if !icon.is_null() {
                DrawIconEx(
                    a.dc,
                    a.r.left + a.dx(12),
                    a.r.top + a.dx(12),
                    icon,
                    a.dx(40),
                    a.dx(40),
                    0,
                    null_mut(),
                    DI_NORMAL,
                );
            } else {
                a.txt("▷", 0, 0, w, h, 30, true, p.selected_text, CENTER);
            }
        }
        APP_LIST_EMPTY => {
            a.round(0, 0, w, h, 9, p.card, p.line);
            a.txt(&t, 16, 6, w - 32, h - 12, 14, false, p.muted, CENTER);
        }
        GENERAL_HINT => a.txt(&t, 0, 0, w, h, 12, false, p.muted, ONE),
        PLACE | THEME_LABEL | AUTOSTART_LABEL => {
            a.rect(0, 0, w, h, p.card);
            a.rect(0, h - 1, w, 1, p.line);
            a.txt(&t, 13, 7, w - 22, 22, 14, true, p.text, ONE);
            let sub = match id {
                PLACE => "Только в свободной области основной панели задач.",
                THEME_LABEL => "Высокая контрастность Windows имеет приоритет.",
                _ => "Появится только значок. Профили сами не запускаются.",
            };
            a.txt(
                sub,
                13,
                33,
                w - 22,
                h - 35,
                12,
                false,
                p.muted,
                DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS,
            );
        }
        _ => a.txt(&t, 0, 0, w, h, 14, true, p.text, ONE),
    }
    1
}

pub(super) unsafe fn paint_add_app(h: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(h, &mut ps);
    if dc.is_null() {
        return;
    }
    let mut client = RECT::default();
    GetClientRect(h, &mut client);
    let p = pal();
    let a = Canvas {
        dc,
        d: GetDpiForWindow(h).max(96) as i32,
        r: client,
        p,
    };
    a.round(0, 0, a.width(), a.height(), 12, p.base, p.line);
    for id in [PATH, APP_NAME] {
        let r = add_app::field(id);
        let border = if GetFocus() == GetDlgItem(h, id as i32) {
            p.accent
        } else {
            p.line
        };
        a.round(
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            7,
            p.card,
            border,
        );
    }
    EndPaint(h, &ps);
}
