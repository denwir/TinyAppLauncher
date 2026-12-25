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
fn blend(from: u32, to: u32, amount: f32) -> u32 {
    [0, 8, 16].into_iter().fold(0, |color, shift| {
        let a = ((from >> shift) & 255) as f32;
        let b = ((to >> shift) & 255) as f32;
        color | (((a + (b - a) * amount).round() as u32) << shift)
    })
}
fn active_hover(p: Palette, amount: f32) -> u32 {
    if p.high {
        p.active
    } else {
        blend(p.active, p.accent, amount * 0.16)
    }
}
fn active_hover_border(p: Palette, amount: f32) -> u32 {
    if p.high && amount > 0.0 {
        p.selected_text
    } else {
        blend(p.line, p.accent, amount * 0.4)
    }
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
    typography::font(typography::TEXT, size, weight, d)
}
pub(super) unsafe fn fill(dc: HDC, r: RECT, color: u32) {
    SetDCBrushColor(dc, color);
    FillRect(dc, &r, GetStockObject(DC_BRUSH) as HBRUSH);
}
pub(super) struct Canvas {
    pub(super) dc: HDC,
    pub(super) d: i32,
    pub(super) r: RECT,
    pub(super) p: Palette,
}
impl Canvas {
    fn dx(&self, v: i32) -> i32 {
        (v * self.d + 48).div_euclid(96)
    }
    pub(super) fn rr(&self, x: i32, y: i32, w: i32, h: i32) -> RECT {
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
    unsafe fn round(&self, r: RECT, backing: u32, bg: u32, border: u32) {
        corners::control(self.dc, r, self.d, backing, bg, border);
    }
    unsafe fn setting_row(&self, id: usize) {
        let save = SaveDC(self.dc);
        let mut r = self.r;
        let upper = matches!(
            id,
            STARTUP | AUTOSTART_LABEL | THEME | THEME_LABEL | LANGUAGE_LABEL | LANGUAGE_VALUE
        );
        if save != 0 {
            IntersectClipRect(self.dc, r.left, r.top, r.right, r.bottom);
            // Only the outside corners of a settings card are exposed.
            let join = corners::radius(self.d);
            if matches!(
                id,
                AUTOSTART_LABEL | PLACE | THEME_LABEL | LANGUAGE_LABEL | PROFILE_LAYOUT_LABEL
            ) {
                r.right += join;
            } else {
                r.left -= join;
            }
            if upper {
                r.bottom += join;
            }
            if matches!(
                id,
                PLACE
                    | PLACE_VALUE
                    | LANGUAGE_LABEL
                    | LANGUAGE_VALUE
                    | PROFILE_LAYOUT_LABEL
                    | PROFILE_LAYOUT_VALUE
            ) {
                r.top -= join;
            }
        }
        self.round(r, self.p.base, self.p.card, self.p.line);
        if upper {
            fill(
                self.dc,
                RECT {
                    top: self.r.bottom - 1,
                    ..self.r
                },
                self.p.line,
            );
        }
        if save != 0 {
            RestoreDC(self.dc, save);
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn txt(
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
        let s = wstr(s);
        draw_text(dc, &s, self.rr(x, y, w, h), c, align);
        if !old.is_null() {
            SelectObject(dc, old);
        }
        if !f.is_null() {
            DeleteObject(f);
        }
    }
    pub(super) unsafe fn symbol(&self, glyph: &str, rect: RECT, size: i32, color: u32) {
        let font = typography::font(typography::SYMBOLS, size, FW_NORMAL as i32, self.d);
        if font.is_null() {
            return;
        }
        let old = SelectObject(self.dc, font);
        draw_text(self.dc, &wstr(glyph), rect, color, CENTER);
        SelectObject(self.dc, old);
        DeleteObject(font);
    }
    unsafe fn symbol_label(&self, glyph: &str, label: &str, id: usize, color: u32) {
        let (text_size, icon_size, bold) = match id {
            PRIMARY => (11, 13, false),
            GENERAL => (14, 16, false),
            _ => (12, 14, true),
        };
        let font = font(text_size, if bold { 700 } else { 400 }, self.d);
        let old = if font.is_null() {
            null_mut()
        } else {
            SelectObject(self.dc, font)
        };
        let chars = wstr(label);
        let mut extent = SIZE::default();
        GetTextExtentPoint32W(self.dc, chars.as_ptr(), chars.len() as i32, &mut extent);
        let padding = self.dx(10);
        let icon_width = self.dx(icon_size + 2);
        let advance = icon_width + self.dx(6);
        let start = if id == GENERAL {
            self.r.left + padding
        } else {
            self.r.left + ((self.r.right - self.r.left - extent.cx - advance) / 2).max(padding)
        };
        draw_text(
            self.dc,
            &chars,
            RECT {
                left: start + advance,
                right: self.r.right - padding,
                ..self.r
            },
            color,
            ONE,
        );
        if !old.is_null() {
            SelectObject(self.dc, old);
        }
        if !font.is_null() {
            DeleteObject(font);
        }
        self.symbol(
            glyph,
            RECT {
                left: start,
                right: start + icon_width,
                ..self.r
            },
            icon_size,
            color,
        );
    }
    unsafe fn toggle(&self, x: i32, y: i32, t: f32, backing: u32, focused: bool, hot: bool) {
        let enabled = t >= 0.5;
        let p = self.p;
        let track = if enabled { p.accent } else { p.base };
        let edge = if enabled { p.accent } else { p.quiet };
        let ink = if enabled { p.ink } else { p.text };
        let border = if hot && !focused {
            if p.high {
                ink
            } else {
                blend(edge, ink, 0.65)
            }
        } else {
            corners::focus_border(focused, track, edge, p.accent, ink)
        };
        self.round(self.rr(x, y, 34, 18), backing, track, border);
        let knob = x + 3 + (15.0 * t).round() as i32;
        let color = if enabled { p.ink } else { p.quiet };
        self.round(self.rr(knob, y + 3, 12, 12), track, color, color);
    }
    unsafe fn focus(&self, r: RECT) {
        DrawFocusRect(self.dc, &r);
    }
}
fn wstr(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}
unsafe fn draw_text(dc: HDC, chars: &[u16], mut rect: RECT, color: u32, align: u32) {
    if chars.is_empty() || rect.left >= rect.right || rect.top >= rect.bottom {
        return;
    }
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, color);
    DrawTextW(
        dc,
        chars.as_ptr(),
        chars.len() as i32,
        &mut rect,
        align | DT_NOPREFIX,
    );
}
pub(super) const ONE: u32 = DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS;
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
        let selected = picked && PAGE.get() == Page::Profiles;
        let hover = motion::sidebar_amount(PROFILES, d.itemID);
        let row_bg = if selected {
            active_hover(p, hover)
        } else {
            blend(p.panel, p.active, hover)
        };
        if selected || hover > 0.0 || (focus && !p.high) {
            let border = if selected {
                active_hover_border(p, hover)
            } else {
                blend(p.panel, p.line, hover)
            };
            a.round(
                a.rr(1, 2, w - 2, h - 6),
                p.panel,
                row_bg,
                if focus && !p.high { p.accent } else { border },
            );
        }
        let title = parts.first().copied().unwrap_or("");
        let count = parts.get(1).copied().unwrap_or("");
        let is_primary = parts.get(2).is_some_and(|s| !s.is_empty());
        let fg = if selected || (p.high && hover > 0.0) {
            p.selected_text
        } else {
            p.text
        };
        let muted = if p.high && (selected || hover > 0.0) {
            fg
        } else {
            p.muted
        };
        let tile_y = (h - 30) / 2;
        let tile = if selected && !p.high {
            p.active
        } else {
            p.card
        };
        let icon_color = if p.high { p.text } else { p.accent };
        a.round(a.rr(11, tile_y, 30, 30), row_bg, tile, p.line);
        let (_, _, icon) = profile_icons::CHOICES
            .get(d.itemData)
            .unwrap_or(&profile_icons::CHOICES[0]);
        a.symbol(icon, a.rr(11, tile_y, 30, 30), 16, icon_color);
        let tail = if is_primary { 24 } else { 5 };
        a.txt(title, 51, 8, w - 51 - tail, 24, 14, true, fg, ONE);
        a.txt(count, 51, 31, w - 51 - tail, 23, 12, false, muted, ONE);
        if is_primary {
            a.symbol(
                "\u{E735}",
                a.rr(w - 25, 0, 20, h),
                13,
                if p.high { fg } else { p.accent },
            );
        }
    } else {
        a.rect(0, 0, w, h, p.base);
        if v.is_empty() {
            return;
        }
        let (lift, marker) = reorder::feedback(d.itemID as usize);
        let base = if picked {
            if p.high {
                p.active
            } else {
                p.panel
            }
        } else {
            p.card
        };
        let base = blend(base, p.active, lift);
        let highlighted = picked && p.high;
        let fg = if highlighted { p.selected_text } else { p.text };
        let quiet = if highlighted { fg } else { p.quiet };
        let count = SendMessageW(d.hwndItem, LB_GETCOUNT, 0, 0).max(0) as u32;
        let top = d.itemID == 0;
        let last = d.itemID.saturating_add(1) >= count;
        let save = SaveDC(a.dc);
        if save != 0 {
            IntersectClipRect(a.dc, a.r.left, a.r.top, a.r.right, a.r.bottom);
        }
        if save != 0 && (top || last) {
            let join = corners::radius(a.d);
            let r = RECT {
                top: a.r.top - if top { 0 } else { join },
                bottom: a.r.bottom + if last { 0 } else { join },
                ..a.r
            };
            a.round(r, p.base, base, p.line);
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
        if (focus || lift > 0.0) && !p.high {
            a.round(a.rr(2, 2, w - 4, h - 4), base, base, p.accent);
        }
        let rank = parts.first().copied().unwrap_or("");
        let name = parts.get(1).copied().unwrap_or("");
        let path = parts.get(2).copied().unwrap_or("");
        a.txt(rank, 9, 0, 27, h, 13, false, quiet, CENTER);
        a.symbol(
            "\u{E784}",
            a.rr(38, 0, 19, h),
            14,
            blend(quiet, if p.high { fg } else { p.accent }, lift),
        );
        a.round(a.rr(77, (h - 31) / 2, 31, 31), base, p.card, p.line);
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
            let glyph = if path.to_ascii_lowercase().ends_with(".lnk") {
                "\u{E8A7}"
            } else {
                "\u{ECAA}"
            };
            a.symbol(
                glyph,
                a.rr(77, (h - 31) / 2, 31, 31),
                16,
                if p.high { p.text } else { p.accent },
            );
        }
        let room = w - 119 - if picked && !reorder::active() { 116 } else { 0 };
        a.txt(name, 119, 9, room, 23, 13, true, fg, ONE);
        a.txt(
            path,
            119,
            31,
            room,
            21,
            11,
            false,
            if highlighted { fg } else { p.muted },
            ONE,
        );
        if let Some(y) = marker {
            let line = RECT {
                left: a.r.left + a.dx(10),
                right: a.r.right - a.dx(10),
                top: (y - 1).max(a.r.top),
                bottom: (y - 1 + a.dx(2).max(2)).min(a.r.bottom),
            };
            if line.top < line.bottom {
                fill(a.dc, line, p.accent);
            }
        }
    }
    if focus && p.high {
        a.focus(a.rr(3, 3, w - 6, h - 6));
    }
}
pub(in super::super) unsafe fn draw_item(lp: isize) -> isize {
    if lp == 0 {
        return 0;
    }
    let d = &*(lp as *const DRAWITEMSTRUCT);
    if d.CtlType == ODT_MENU {
        return menu::draw(d);
    }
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
        let mut buffer_dc = null_mut();
        let buffer = if id == APPS && reorder::active() {
            BeginBufferedPaint(
                d.hDC,
                &d.rcItem,
                BPBF_COMPATIBLEBITMAP,
                null(),
                &mut buffer_dc,
            )
        } else {
            0
        };
        if buffer != 0 {
            draw_row(&Canvas { dc: buffer_dc, ..a }, d, id);
            EndBufferedPaint(buffer, 1);
        } else {
            draw_row(&a, d, id);
        }
        return 1;
    }
    let t = text(d.hwndItem);
    if d.CtlType == ODT_BUTTON {
        let disabled = d.itemState & ODS_DISABLED != 0;
        let pressed = d.itemState & ODS_SELECTED != 0;
        let focused = !disabled && d.itemState & ODS_FOCUS != 0;
        let hot = !disabled && button_hovered(d.hwndItem);
        let primary = matches!(id, SAVE | NEW_PROFILE | COMMIT_APP);
        let outside = if matches!(id, ROW_UP | ROW_DOWN | ROW_MINUS) && p.high {
            p.active
        } else if matches!(
            id,
            ADD_PROFILE | GENERAL | RUN | 33 | SAVE | ROW_UP | ROW_DOWN | ROW_MINUS
        ) {
            p.panel
        } else {
            p.base
        };
        let mut bg = if primary {
            p.accent
        } else if (id == GENERAL && PAGE.get() == Page::General) || id == PRIMARY {
            p.active
        } else {
            p.card
        };
        let general_selected = id == GENERAL && PAGE.get() == Page::General;
        let general_hover = if id == GENERAL {
            motion::sidebar_amount(GENERAL, 0)
        } else {
            0.0
        };
        if disabled {
            bg = p.panel;
        } else if pressed {
            bg = if primary { p.active } else { p.line };
        } else if hot {
            bg = if p.high {
                p.active
            } else if primary {
                blend(bg, p.ink, 0.14)
            } else {
                blend(bg, p.accent, 0.13)
            };
        } else if general_hover > 0.0 {
            bg = if general_selected {
                active_hover(p, general_hover)
            } else {
                blend(bg, p.active, general_hover)
            };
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
            a.setting_row(id);
            a.toggle(
                w - 53,
                (h - 18) / 2,
                motion::progress(STARTUP_ON.get()),
                p.card,
                focused,
                hot,
            );
            return 1;
        } else if matches!(
            id,
            THEME | PLACE_VALUE | LANGUAGE_VALUE | PROFILE_LAYOUT_VALUE
        ) {
            a.setting_row(id);
            a.round(
                a.rr(5, (h - 34) / 2, w - 18, 34),
                p.card,
                bg,
                corners::focus_border(
                    focused,
                    bg,
                    if hot && !focused { p.accent } else { p.line },
                    p.accent,
                    foreground,
                ),
            );
            a.txt(&t, 14, 0, w - 48, h, 12, false, foreground, ONE);
            a.symbol("\u{E70D}", a.rr(w - 36, 0, 18, h), 12, foreground);
            return 1;
        }
        let (bg, border) = if id == PRIMARY {
            (bg, p.active)
        } else if primary && !disabled {
            (bg, p.accent)
        } else if general_selected && !pressed && !disabled {
            (bg, active_hover_border(p, general_hover))
        } else {
            (bg, p.line)
        };
        // A hover outline also distinguishes buttons whose normal fill is already accented.
        let border = if hot && !pressed && !focused {
            if p.high || primary {
                foreground
            } else {
                p.accent
            }
        } else {
            border
        };
        a.round(
            a.r,
            outside,
            bg,
            corners::focus_border(focused, bg, border, p.accent, foreground),
        );
        let foreground = if matches!(id, PRIMARY | ADD_PROFILE) && !disabled && !pressed && !p.high
        {
            p.accent
        } else if id == GENERAL
            && PAGE.get() != Page::General
            && general_hover == 0.0
            && !disabled
            && !pressed
        {
            p.muted
        } else {
            foreground
        };
        match id {
            ADD_PROFILE => a.symbol("\u{E710}", a.r, 16, foreground),
            PROFILE_ICON => a.symbol(
                profile_icons::glyph(CURRENT_PROFILE_ICON.get()),
                a.r,
                16,
                foreground,
            ),
            MORE | ROW_MINUS => a.symbol("\u{E712}", a.r, 16, foreground),
            ROW_UP => a.symbol("\u{E70E}", a.r, 13, foreground),
            ROW_DOWN => a.symbol("\u{E70D}", a.r, 13, foreground),
            ADD_CLOSE => a.symbol("\u{E711}", a.r, 13, foreground),
            ADD_APP | NEW_PROFILE => a.symbol_label("\u{E710}", &t, id, foreground),
            GENERAL => a.symbol_label("\u{E713}", &t, id, foreground),
            RUN => a.symbol_label("\u{E768}", &t, id, foreground),
            BACK_TO_LIST => a.symbol_label("\u{E72B}", &t, id, foreground),
            PRIMARY => {
                let star = if t == localize(PRIMARY_LABEL) {
                    "\u{E735}"
                } else {
                    "\u{E734}"
                };
                a.symbol_label(star, &t, id, foreground);
            }
            _ => a.txt(&t, 3, 0, w - 6, h, 12, true, foreground, CENTER),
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
        NAME_FRAME => a.round(a.r, p.base, p.card, p.accent),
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
        DESC | ADD_DESC | ADD_HINT | PROFILE_NAME_LABEL => {
            a.txt(&t, 0, 0, w, h, 13, false, p.muted, ONE);
        }
        add_app::PATH_HELP | add_app::NAME_HELP => {
            a.txt(&t, 0, 0, w, h, 12, false, p.text, ONE);
        }
        12 | SECTION | APPEARANCE => a.txt(&t, 0, 0, w, h, 12, true, p.quiet, ONE),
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
        HINT => a.txt(
            &t,
            0,
            0,
            w,
            h,
            12,
            false,
            p.muted,
            DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS,
        ),
        EMPTY => a.txt(&t, 0, 0, w, h, 25, true, p.text, CENTER),
        MARK => {
            a.round(a.r, p.base, p.active, p.line);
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
                a.symbol("\u{E768}", a.r, 28, p.selected_text);
            }
        }
        APP_LIST_EMPTY => {
            a.round(a.r, p.base, p.card, p.line);
            a.txt(&t, 16, 6, w - 32, h - 12, 14, false, p.muted, CENTER);
        }
        GENERAL_HINT => a.txt(
            &t,
            0,
            0,
            w,
            h,
            12,
            false,
            p.muted,
            DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS,
        ),
        LANGUAGE_LABEL | PROFILE_LAYOUT_LABEL => {
            a.setting_row(id);
            a.txt(&t, 13, 0, w - 22, h, 14, true, p.text, ONE);
        }
        PLACE | THEME_LABEL | AUTOSTART_LABEL => {
            a.setting_row(id);
            a.txt(&t, 13, 7, w - 22, 22, 14, true, p.text, ONE);
            let sub = match id {
                PLACE => tr!(
                    "Только в свободной области основной панели задач.",
                    "Uses only free space on the primary taskbar."
                ),
                THEME_LABEL => tr!(
                    "Высокая контрастность Windows имеет приоритет.",
                    "Windows high contrast takes precedence."
                ),
                _ => tr!(
                    "Появится только значок. Профили сами не запускаются.",
                    "Only the icon appears. Profiles start when you choose them."
                ),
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

pub(super) unsafe fn paint_add_app(h: HWND, frame: HWND) {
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
    crate::native::corners::paint_background(dc, client, frame, a.d, p.base, p.line);
    for id in [PATH, APP_NAME] {
        let r = add_app::field(id);
        let border = corners::focus_border(
            GetFocus() == GetDlgItem(h, id as i32),
            p.card,
            p.line,
            p.accent,
            p.text,
        );
        a.round(
            a.rr(r.left, r.top, r.right - r.left, r.bottom - r.top),
            p.base,
            p.card,
            border,
        );
    }
    EndPaint(h, &ps);
}
