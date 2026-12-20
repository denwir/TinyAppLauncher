use super::*;
use std::os::windows::ffi::OsStringExt;
use windows_sys::Win32::{
    System::Registry::*,
    UI::{
        Accessibility::HIGHCONTRASTW,
        Controls::{Dialogs::*, *},
    },
};
#[path = "ui_icons.rs"]
mod icons;
#[path = "ui_motion.rs"]
mod motion;
#[path = "ui_paint.rs"]
mod paint;
pub(super) use paint::draw_item;
pub(super) const SAVE: usize = 31;
pub(super) const RUN: usize = 32;
const PROFILES: usize = 13;
const APPS: usize = 20;
const NAME: usize = 17;
const STARTUP: usize = 27;
const THEME: usize = 28;
const GENERAL: usize = 26;
const TITLE: usize = 16;
const DESC: usize = 39;
const SECTION: usize = 19;
const EMPTY: usize = 40;
const NEW_PROFILE: usize = 41;
const THEME_LABEL: usize = 42;
const PLACE: usize = 43;
const AUTOSTART_LABEL: usize = 44;
const PATH: usize = 45;
const APP_NAME: usize = 46;
const BROWSE: usize = 47;
const COMMIT_APP: usize = 48;
const ABORT_APP: usize = 49;
const PATH_LABEL: usize = 50;
const NAME_LABEL: usize = 51;
const HINT: usize = 52;
const MARK: usize = 53;
const PRIMARY: usize = 18;
const MORE: usize = 54;
const BACK_TO_LIST: usize = 55;
const FOOT: usize = 56;
const APP_LIST_EMPTY: usize = 57;
const APPEARANCE: usize = 58;
const PLACE_VALUE: usize = 59;
const GENERAL_HINT: usize = 60;
const ROW_MINUS: usize = 22;
const ROW_UP: usize = 23;
const ROW_DOWN: usize = 24;
const NOTE: usize = 30;
const LIST: u32 = WS_TABSTOP
    | WS_VSCROLL
    | LBS_NOTIFY as u32
    | LBS_OWNERDRAWFIXED as u32
    | LBS_HASSTRINGS as u32
    | LBS_NOINTEGRALHEIGHT as u32;
const BTN: u32 = WS_TABSTOP | BS_OWNERDRAW as u32;
// SS_OWNERDRAW from WinUser.h; avoid importing all Win32_System_SystemServices.
const LABEL: u32 = 0x000D;
const EDIT: u32 = WS_TABSTOP | ES_AUTOHSCROLL as u32 | WS_BORDER;
const CONTROLS: &[(usize, &str, &str, u32)] = &[
    (12, "STATIC", "ПРОФИЛИ", LABEL),
    (14, "BUTTON", "+ Создать профиль", BTN),
    (PROFILES, "LISTBOX", "Профили", LIST),
    (GENERAL, "BUTTON", "Общие настройки", BTN),
    (TITLE, "STATIC", "", LABEL),
    (DESC, "STATIC", "", LABEL),
    (NAME, "EDIT", "", EDIT),
    (PRIMARY, "BUTTON", "Основной профиль", BTN),
    (MORE, "BUTTON", "Действия с профилем", BTN),
    (SECTION, "STATIC", "", LABEL),
    (21, "BUTTON", "+  Добавить приложение", BTN),
    (APPS, "LISTBOX", "Приложения в порядке запуска", LIST),
    (
        APP_LIST_EMPTY,
        "STATIC",
        "В профиле пока нет приложений. Добавьте EXE или ярлык.",
        LABEL,
    ),
    (ROW_UP, "BUTTON", "Переместить выше", BTN),
    (ROW_DOWN, "BUTTON", "Переместить ниже", BTN),
    (ROW_MINUS, "BUTTON", "Действия с приложением", BTN),
    (HINT, "STATIC", "", LABEL),
    (MARK, "STATIC", "AppLauncher", LABEL),
    (EMPTY, "STATIC", "Профилей пока нет", LABEL),
    (NEW_PROFILE, "BUTTON", "+  Создать профиль", BTN),
    (
        AUTOSTART_LABEL,
        "STATIC",
        "Запускать AppLauncher при входе",
        LABEL,
    ),
    (STARTUP, "BUTTON", "Автозапуск", BTN),
    (PLACE, "STATIC", "Размещение кнопки", LABEL),
    (PLACE_VALUE, "STATIC", "Основная панель", LABEL),
    (APPEARANCE, "STATIC", "ВНЕШНИЙ ВИД", LABEL),
    (
        GENERAL_HINT,
        "STATIC",
        "Если панель переполнена, откройте AppLauncher из меню «Пуск».",
        LABEL,
    ),
    (THEME_LABEL, "STATIC", "Тема", LABEL),
    (THEME, "BUTTON", "Как в Windows", BTN),
    (BACK_TO_LIST, "BUTTON", "←  К профилям", BTN),
    (PATH_LABEL, "STATIC", "Путь к приложению или ярлыку", LABEL),
    (PATH, "EDIT", "", EDIT),
    (BROWSE, "BUTTON", "Обзор…", BTN),
    (NAME_LABEL, "STATIC", "Название в списке", LABEL),
    (APP_NAME, "EDIT", "", EDIT),
    (ABORT_APP, "BUTTON", "Отмена", BTN),
    (COMMIT_APP, "BUTTON", "Добавить", BTN),
    (FOOT, "STATIC", "", LABEL),
    (NOTE, "STATIC", "", LABEL),
    (RUN, "BUTTON", "▷  Запустить профиль", BTN),
    (33, "BUTTON", "Отмена", BTN),
    (SAVE, "BUTTON", "Сохранить", BTN),
];
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Page {
    #[default]
    Profiles,
    General,
    Add,
}
thread_local! {
    static PAGE:Cell<Page>=const{Cell::new(Page::Profiles)};
    static STARTUP_ON:Cell<bool>=const{Cell::new(false)};
    static RENAMING:Cell<bool>=const{Cell::new(false)};
}
pub(super) unsafe fn colors(h: HWND, m: u32, wp: usize, lp: isize) -> isize {
    let p = paint::pal();
    let dc = wp as HDC;
    if m == WM_ERASEBKGND {
        let mut r = RECT::default();
        GetClientRect(h, &mut r);
        let d = GetDpiForWindow(h).max(96) as i32;
        let width = r.right * 96 / d;
        let side = side_width(width) * d / 96;
        let bottom = r.bottom - 64 * d / 96;
        paint::fill(dc, r, p.base);
        paint::fill(
            dc,
            RECT {
                right: side,
                bottom,
                ..r
            },
            p.panel,
        );
        paint::fill(
            dc,
            RECT {
                left: side - 1,
                right: side,
                bottom,
                ..r
            },
            p.line,
        );
        paint::fill(dc, RECT { top: bottom, ..r }, p.panel);
        paint::fill(
            dc,
            RECT {
                top: bottom,
                bottom: bottom + 1,
                ..r
            },
            p.line,
        );
        return 1;
    }
    let id = GetDlgCtrlID(lp as HWND) as usize;
    let bg = if id == PROFILES {
        p.panel
    } else if m == WM_CTLCOLOREDIT {
        p.card
    } else {
        p.base
    };
    SetBkColor(dc, bg);
    SetTextColor(dc, p.text);
    SetDCBrushColor(dc, bg);
    GetStockObject(DC_BRUSH) as isize
}
fn side_width(width: i32) -> i32 {
    (width / 4).clamp(170, 258)
}
fn app_count(n: usize) -> String {
    let word = match (n % 10, n % 100) {
        (1, 11) | (2..=4, 12..=14) => "приложений",
        (1, _) => "приложение",
        (2..=4, _) => "приложения",
        _ => "приложений",
    };
    format!("{n} {word}")
}
fn system_dark() -> bool {
    unsafe {
        let mut t = 0u32;
        let mut len = 4;
        RegGetValueW(
            HKEY_CURRENT_USER,
            w("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize").as_ptr(),
            w("AppsUseLightTheme").as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut t as *mut u32).cast(),
            &mut len,
        ) == 0
            && t == 0
    }
}
unsafe fn text(h: HWND) -> String {
    let mut buf = vec![0u16; GetWindowTextLengthW(h).clamp(0, 32767) as usize + 1];
    let n = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32);
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}
// Subclass only the ordered list, never Explorer. The native LISTBOX keeps
// selection, accessibility and scroll handling. Drag capture exists only
// between a press on a row grip and the following release/cancellation.
thread_local! {static DRAG_FROM: Cell<Option<usize>>=const{Cell::new(None)};}
unsafe extern "system" fn app_list_proc(
    h: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    sub_id: usize,
    _: usize,
) -> isize {
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass};
    let under = || {
        let hit = SendMessageW(h, LB_ITEMFROMPOINT, 0, lp);
        if (hit as usize >> 16) & 0xffff != 0 {
            None
        } else {
            Some(hit as usize & 0xffff)
        }
    };
    match msg {
        WM_LBUTTONDOWN
            if ((lp as i16 as i32) * 96 / GetDpiForWindow(h).max(96) as i32) >= 34
                && ((lp as i16 as i32) * 96 / GetDpiForWindow(h).max(96) as i32) < 62 =>
        {
            if let Some(i) =
                under().filter(|i| *i < (SendMessageW(h, LB_GETCOUNT, 0, 0).max(0) as usize))
            {
                SetFocus(h);
                SendMessageW(h, LB_SETCURSEL, i, 0);
                with(|s| s.update_row_actions());
                SetCapture(h);
                DRAG_FROM.set(Some(i));
                return 0;
            }
        }
        WM_LBUTTONUP if DRAG_FROM.get().is_some() => {
            let from = DRAG_FROM.take();
            let to = under();
            if GetCapture() == h {
                ReleaseCapture();
            }
            if let (Some(a), Some(b)) = (from, to) {
                with(|s| {
                    if PAGE.get() != Page::Profiles || s.load_error.is_some() {
                        return;
                    }
                    if let Some(p) = s.draft.profiles.get_mut(s.sel) {
                        if a != b && a < p.apps.len() && b < p.apps.len() {
                            let app = p.apps.remove(a);
                            p.apps.insert(b, app);
                            s.refresh_apps(Some(b));
                        }
                    }
                });
            }
            return 0;
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            DRAG_FROM.set(None);
        }
        WM_KEYDOWN if wp == VK_DELETE as usize => {
            SendMessageW(GetParent(h), WM_COMMAND, ROW_MINUS, 2);
            return 0;
        }
        WM_SYSKEYDOWN if wp == VK_UP as usize || wp == VK_DOWN as usize => {
            SendMessageW(
                GetParent(h),
                WM_COMMAND,
                if wp == VK_UP as usize { 23 } else { 24 },
                0,
            );
            return 0;
        }
        WM_VSCROLL | WM_MOUSEWHEEL | WM_KEYDOWN => {
            let result = DefSubclassProc(h, msg, wp, lp);
            with(|s| s.position_row_actions());
            return result;
        }
        WM_CONTEXTMENU => {
            let screen = POINT {
                x: lp as i16 as i32,
                y: (lp >> 16) as i16 as i32,
            };
            let mut local = screen;
            let index = if lp == -1 {
                let i = SendMessageW(h, LB_GETCURSEL, 0, 0);
                (i >= 0).then_some(i as usize)
            } else if ScreenToClient(h, &mut local) != 0 {
                let point = (local.x as u16 as usize) | ((local.y as u16 as usize) << 16);
                let hit = SendMessageW(h, LB_ITEMFROMPOINT, 0, point as isize) as usize;
                (hit >> 16 == 0 && (hit as isize) < SendMessageW(h, LB_GETCOUNT, 0, 0))
                    .then_some(hit)
            } else {
                None
            };
            if let Some(i) = index {
                SendMessageW(h, LB_SETCURSEL, i, 0);
                with(|s| s.update_row_actions());
                SendMessageW(GetParent(h), WM_COMMAND, ROW_MINUS, 1);
            }
            return 0;
        }
        WM_NCDESTROY => {
            DRAG_FROM.set(None);
            RemoveWindowSubclass(h, Some(app_list_proc), sub_id);
        }
        _ => {}
    }
    DefSubclassProc(h, msg, wp, lp)
}
impl State {
    unsafe fn ctl(&self, id: usize) -> HWND {
        GetDlgItem(self.host, id as i32)
    }
    unsafe fn label(&self, id: usize, s: &str) {
        let h = self.ctl(id);
        SetWindowTextW(h, w(s).as_ptr());
        InvalidateRect(h, null(), 0);
    }
    pub(super) unsafe fn set_status(&mut self, s: &str) {
        let message = self
            .load_error
            .as_ref()
            .map(|e| format!("Исходный файл не изменён: {e}"))
            .unwrap_or_else(|| s.to_owned());
        self.status = message;
        if self.ready {
            self.label(NOTE, &self.status);
            self.layout();
        }
    }
    unsafe fn list(&self, id: usize, msg: u32, wp: usize, lp: isize) -> isize {
        SendMessageW(self.ctl(id), msg, wp, lp)
    }
    pub(super) unsafe fn init_ui(&mut self) {
        let inst = GetModuleHandleW(null());
        for &(id, class, title, style) in CONTROLS {
            CreateWindowExW(
                0,
                w(class).as_ptr(),
                w(title).as_ptr(),
                WS_CHILD | style,
                0,
                0,
                1,
                1,
                self.host,
                id as HMENU,
                inst,
                null(),
            );
        }
        for (id, len) in [(NAME, 160), (APP_NAME, 160), (PATH, 32766)] {
            self.list(id, EM_SETLIMITTEXT, len, 0);
        }
        windows_sys::Win32::UI::Shell::SetWindowSubclass(self.ctl(APPS), Some(app_list_proc), 1, 0);
        icons::attach(self.host);
        motion::attach(self.ctl(STARTUP));
        self.set_font();
        self.apply_theme();
    }
    pub(super) unsafe fn set_font(&mut self) {
        let d = self.dpi as i32;
        let font = paint::font(14, 400, d);
        if font.is_null() {
            return;
        }
        for &(id, ..) in CONTROLS {
            SendMessageW(self.ctl(id), WM_SETFONT, font as usize, 1);
        }
        for (id, ht) in [(PROFILES, 65), (APPS, 59)] {
            self.list(id, LB_SETITEMHEIGHT, 0, (ht * d / 96) as isize);
        }
        for id in [NAME, APP_NAME, PATH] {
            self.list(
                id,
                EM_SETMARGINS,
                3,
                (((9 * d / 96) << 16) | (9 * d / 96)) as isize,
            );
        }
        if !self.font.is_null() {
            DeleteObject(self.font);
        }
        self.font = font;
    }
    pub(super) unsafe fn apply_theme(&self) {
        let mut hc: HIGHCONTRASTW = std::mem::zeroed();
        hc.cbSize = size_of::<HIGHCONTRASTW>() as u32;
        let high = SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            (&mut hc as *mut HIGHCONTRASTW).cast(),
            0,
        ) != 0
            && hc.dwFlags & 1 != 0;
        let dark = !high
            && match self.draft.theme {
                Theme::System => system_dark(),
                Theme::Dark => true,
                Theme::Light => false,
            };
        paint::set_palette(dark, high);
        motion::sync_windows_preferences(high);
        let palette = paint::pal();
        // Keep Windows snap, title controls and keyboard system menu, but
        // continue the approved panel palette through the native caption.
        let corner = if high { 1u32 } else { 2u32 };
        DwmSetWindowAttribute(self.host, 33, (&corner as *const u32).cast(), 4);
        for (attr, color) in [(34, palette.line), (35, palette.panel), (36, palette.text)] {
            let v = if high { u32::MAX } else { color };
            DwmSetWindowAttribute(self.host, attr, (&v as *const u32).cast(), 4);
        }
        let value = dark as i32;
        DwmSetWindowAttribute(self.host, 20, (&value as *const i32).cast(), 4);
        RedrawWindow(
            self.host,
            null(),
            null_mut(),
            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
        );
    }
    pub(super) unsafe fn show_profiles(&mut self) {
        if !self.ready {
            return;
        }
        PAGE.set(Page::Profiles);
        RENAMING.set(false);
        self.refresh();
        SetFocus(self.ctl(if self.draft.profiles.is_empty() {
            NEW_PROFILE
        } else {
            PROFILES
        }));
    }
    pub(super) unsafe fn layout(&self) {
        let mut r = RECT::default();
        GetClientRect(self.host, &mut r);
        let d = self.dpi.max(96) as i32;
        let width = r.right * 96 / d;
        let height = r.bottom * 96 / d;
        let side = side_width(width);
        let foot = height - 64;
        let x = side + 27;
        let area = width - x - 27;
        let mut shown = Vec::with_capacity(CONTROLS.len());
        let mut pos = |id, x: i32, y: i32, w: i32, h: i32| {
            let ctl = self.ctl(id);
            MoveWindow(
                ctl,
                x * d / 96,
                y * d / 96,
                w.max(1) * d / 96,
                h.max(1) * d / 96,
                0,
            );
            if IsWindowVisible(ctl) == 0 {
                ShowWindow(ctl, SW_SHOWNA);
            }
            shown.push(id);
        };
        pos(12, 24, 22, side - 80, 29);
        pos(14, side - 44, 22, 29, 29);
        pos(PROFILES, 15, 67, side - 30, foot - 132);
        pos(GENERAL, 15, foot - 46, side - 30, 35);
        let n = self
            .draft
            .profiles
            .get(self.sel)
            .map_or(0, |p| p.apps.len());
        let page = PAGE.get();
        if page == Page::Profiles && !self.draft.profiles.is_empty() {
            let rename = RENAMING.get();
            // Keep the full label on both current-primary and make-primary states.
            // These are DIPs; they scale with the drawing font.
            let badge = 159;
            let add = 191;
            pos(
                if rename { NAME } else { TITLE },
                x,
                20,
                area - badge - 47,
                41,
            );
            pos(PRIMARY, width - 27 - badge - 39, 27, badge, 24);
            pos(MORE, width - 56, 24, 29, 29);
            pos(DESC, x, 63, area, 24);
            pos(SECTION, x, 106, area - add - 12, 34);
            pos(21, width - 27 - add, 106, add, 34);
            if n == 0 {
                pos(APP_LIST_EMPTY, x, 150, area, 74);
            } else {
                let list_h = (n as i32 * 59).min((foot - 198).max(59));
                pos(APPS, x, 150, area, list_h);
                pos(HINT, x, 150 + list_h + 9, area, 28);
                // Buttons are positioned independently below from the native selected row.
            }
            pos(RUN, width - 388, height - 49, 168, 34);
            pos(33, width - 210, height - 49, 74, 34);
            pos(SAVE, width - 126, height - 49, 109, 34);
        } else if page == Page::Profiles {
            pos(TITLE, x, 22, area, 42);
            pos(DESC, x, 72, area, 48);
            let c = x + area / 2;
            let y = ((foot - 120) / 2 - 55).max(110);
            pos(MARK, c - 32, y, 64, 64);
            pos(EMPTY, x, y + 76, area, 38);
            pos(HINT, x + 8, y + 119, area - 16, 46);
            pos(NEW_PROFILE, c - 105, y + 177, 210, 38);
            if self.draft != self.config {
                pos(33, width - 224, height - 48, 86, 34);
                pos(SAVE, width - 130, height - 48, 106, 34);
            }
        } else if page == Page::General {
            pos(TITLE, x, 20, area, 46);
            pos(DESC, x, 69, area, 24);
            pos(SECTION, x, 106, area, 24);
            pos(AUTOSTART_LABEL, x, 142, area - 98, 68);
            pos(STARTUP, width - 122, 142, 98, 68);
            pos(PLACE, x, 210, area - 144, 65);
            pos(PLACE_VALUE, width - 171, 210, 144, 65);
            pos(APPEARANCE, x, 289, area, 26);
            pos(THEME_LABEL, x, 326, area - 152, 64);
            pos(THEME, width - 179, 326, 152, 64);
            if foot >= 427 {
                pos(GENERAL_HINT, x, 398, area, 24);
            }
            pos(33, width - 224, height - 48, 86, 34);
            pos(SAVE, width - 130, height - 48, 106, 34);
        } else {
            let form = area.min(515);
            let left = x + (area - form) / 2;
            let top = ((foot - 300) / 3).clamp(35, 90);
            pos(TITLE, left, top, form, 38);
            pos(DESC, left, top + 42, form, 31);
            pos(PATH_LABEL, left, top + 91, form, 23);
            pos(PATH, left, top + 121, form - 99, 35);
            pos(BROWSE, left + form - 90, top + 121, 90, 35);
            pos(NAME_LABEL, left, top + 174, form, 23);
            pos(APP_NAME, left, top + 204, form, 35);
            pos(HINT, left, top + 249, form, 26);
            pos(ABORT_APP, width - 232, height - 48, 90, 34);
            pos(COMMIT_APP, width - 134, height - 48, 110, 34);
        }
        let foot_width = if page == Page::Profiles && !self.draft.profiles.is_empty() {
            width - 420
        } else {
            width - 270
        };
        if self.status.is_empty() {
            pos(FOOT, 18, height - 50, foot_width, 37);
        } else {
            pos(NOTE, 18, height - 53, foot_width, 45);
        }
        for &(id, ..) in CONTROLS {
            if !shown.contains(&id) && !matches!(id, ROW_UP | ROW_DOWN | ROW_MINUS) {
                ShowWindow(self.ctl(id), SW_HIDE);
            }
        }
        self.position_row_actions();
        RedrawWindow(
            self.host,
            null(),
            null_mut(),
            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
        );
    }
    unsafe fn position_row_actions(&self) {
        let list = self.ctl(APPS);
        let mut row = RECT::default();
        let mut client = RECT::default();
        let i = self.list(APPS, LB_GETCURSEL, 0, 0);
        let have_row = PAGE.get() == Page::Profiles
            && i >= 0
            && self.list(
                APPS,
                LB_GETITEMRECT,
                i as usize,
                (&mut row as *mut RECT) as isize,
            ) != LB_ERR as isize
            && GetClientRect(list, &mut client) != 0
            && row.top >= 0
            && row.bottom <= client.bottom;
        if have_row {
            MapWindowPoints(list, self.host, (&mut row as *mut RECT).cast(), 2);
        }
        let d = self.dpi.max(96) as i32;
        let size = 29 * d / 96;
        let stride = 34 * d / 96;
        for (index, id) in [ROW_MINUS, ROW_DOWN, ROW_UP].into_iter().enumerate() {
            let button = self.ctl(id);
            if have_row {
                SetWindowPos(
                    button,
                    HWND_TOP,
                    row.right - (13 * d / 96) - size - index as i32 * stride,
                    row.top + (row.bottom - row.top - size) / 2,
                    size,
                    size,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            } else {
                ShowWindow(button, SW_HIDE);
            }
        }
    }
    unsafe fn sync_profiles(&self) {
        let top = self.list(PROFILES, LB_GETTOPINDEX, 0, 0).max(0);
        self.list(PROFILES, LB_RESETCONTENT, 0, 0);
        for p in &self.draft.profiles {
            let a = format!(
                "{}\t{}\t{}",
                p.name,
                app_count(p.apps.len()),
                if self.draft.primary == Some(p.id) {
                    "Основной"
                } else {
                    ""
                }
            );
            self.list(PROFILES, LB_ADDSTRING, 0, w(&a).as_ptr() as isize);
        }
        if !self.draft.profiles.is_empty() {
            self.list(PROFILES, LB_SETTOPINDEX, top as usize, 0);
            self.list(PROFILES, LB_SETCURSEL, self.sel, 0);
        }
    }
    pub(super) unsafe fn refresh(&mut self) {
        if self.load_error.is_some() && self.status.is_empty() {
            self.set_status("");
        }
        self.sel = self.sel.min(self.draft.profiles.len().saturating_sub(1));
        self.sync_profiles();
        self.refresh_apps(None);
        self.apply_theme();
    }
    unsafe fn refresh_apps(&self, select: Option<usize>) {
        let p = self.draft.profiles.get(self.sel);
        self.list(APPS, LB_RESETCONTENT, 0, 0);
        icons::set_apps(self.host, p.map_or(&[], |p| p.apps.as_slice()));
        if let Some(p) = p {
            for (i, a) in p.apps.iter().enumerate() {
                let row = format!(
                    "{:02}\t{}\t{}",
                    i + 1,
                    a.name,
                    a.path.file_name().unwrap_or_default().to_string_lossy()
                );
                let item = self.list(APPS, LB_ADDSTRING, 0, w(&row).as_ptr() as isize);
                if item >= 0 {
                    self.list(APPS, LB_SETITEMDATA, item as usize, (i + 1) as isize);
                }
            }
            if !p.apps.is_empty() {
                self.list(
                    APPS,
                    LB_SETCURSEL,
                    select.unwrap_or(0).min(p.apps.len() - 1),
                    0,
                );
            }
        }
        self.update_page();
        self.layout();
    }
    unsafe fn update_page(&self) {
        let p = self.draft.profiles.get(self.sel);
        let page = PAGE.get();
        let editable = self.load_error.is_none();
        STARTUP_ON.set(self.draft.startup);
        let (title, desc, section, hint) = match page {
            Page::General => (
                "Общие настройки",
                "Запуск AppLauncher и внешний вид.",
                "WINDOWS".to_string(),
                "",
            ),
            Page::Add => (
                "Добавить приложение",
                "Укажите программу или ярлык, который нужно запускать.",
                String::new(),
                "Новая запись появится в конце списка.",
            ),
            Page::Profiles => {
                if let Some(p) = p {
                    (
                        p.name.as_str(),
                        "Приложения запускаются сверху вниз, без пауз.",
                        format!("ПОРЯДОК ЗАПУСКА  /  {}", p.apps.len()),
                        "Перетащите строку за ⠿ или используйте стрелки.",
                    )
                } else if !editable {
                    (
                        "Настройки недоступны",
                        "Не удалось прочитать конфигурацию. Исходный файл не изменён.",
                        String::new(),
                        "Исправьте файл настроек и перезапустите AppLauncher.",
                    )
                } else {
                    (
                        "Начните с первого профиля",
                        "Профиль объединяет приложения, которые вы открываете вместе.",
                        String::new(),
                        "Создайте профиль, добавьте приложения и расставьте их в нужном порядке.",
                    )
                }
            }
        };
        for (id, txt) in [
            (TITLE, title),
            (DESC, desc),
            (SECTION, &section),
            (HINT, hint),
            (
                FOOT,
                if page == Page::General {
                    "Изменения вступят в силу после сохранения"
                } else if self.draft.startup {
                    "Автозапуск AppLauncher · только значок"
                } else {
                    "Автозапуск выключен"
                },
            ),
            (
                PRIMARY,
                if p.is_some_and(|p| Some(p.id) == self.draft.primary) {
                    "★   Основной профиль"
                } else {
                    "☆   Сделать основным"
                },
            ),
            (
                STARTUP,
                if self.draft.startup {
                    "Автозапуск включён"
                } else {
                    "Автозапуск выключен"
                },
            ),
            (
                THEME,
                match self.draft.theme {
                    Theme::System => "Как в Windows",
                    Theme::Dark => "Тёмная",
                    Theme::Light => "Светлая",
                },
            ),
            (
                EMPTY,
                if editable {
                    "Профилей пока нет"
                } else {
                    "Редактирование недоступно"
                },
            ),
        ] {
            self.label(id, txt);
        }
        if !RENAMING.get() {
            self.label(NAME, p.map_or("", |p| &p.name));
        }
        if let Some(err) = &self.load_error {
            self.label(NOTE, &format!("Исходный файл не изменён: {err}"));
        }
        for id in [14, NEW_PROFILE, 21, STARTUP, THEME, SAVE, MORE, PRIMARY] {
            EnableWindow(self.ctl(id), editable as i32);
        }
        EnableWindow(self.ctl(RUN), p.is_some_and(|p| !p.apps.is_empty()) as i32);
        self.update_row_actions();
    }
    unsafe fn update_row_actions(&self) {
        let i = self.list(APPS, LB_GETCURSEL, 0, 0);
        let n = self
            .draft
            .profiles
            .get(self.sel)
            .map_or(0, |p| p.apps.len()) as isize;
        for (id, available) in [
            (22, i >= 0 && i < n),
            (23, i > 0),
            (24, i >= 0 && i + 1 < n),
        ] {
            EnableWindow(
                self.ctl(id),
                (self.load_error.is_none() && available) as i32,
            );
        }
        self.position_row_actions();
    }
    pub(super) unsafe fn reset_draft(&mut self) {
        self.draft = self.config.clone();
        self.sel = self
            .draft
            .primary
            .and_then(|id| self.draft.profiles.iter().position(|p| p.id == id))
            .unwrap_or(0);
        PAGE.set(Page::Profiles);
        RENAMING.set(false);
        self.set_status("");
        self.refresh();
    }
    pub(super) unsafe fn may_close(&self) -> bool {
        self.config == self.draft || confirm(self.host, "Отменить несохранённые изменения?")
    }
    unsafe fn save(&mut self) {
        if self.load_error.is_some() {
            error(self.host,&format!("Исходные настройки сохранены. Исправьте или переместите файл и перезапустите AppLauncher:\n{}",self.path.display()));
            return;
        }
        if let Err(e) = self.draft.validate() {
            error(self.host, &e);
            return;
        }
        let changed = self.config.startup != self.draft.startup;
        if changed {
            if let Err(e) = launch::startup(self.draft.startup) {
                error(self.host, &e);
                return;
            }
        }
        if let Err(mut e) = save_config(&self.path, &self.draft) {
            if changed {
                if let Err(back) = launch::startup(self.config.startup) {
                    e.push_str(&format!("\nНе удалось вернуть автозапуск: {back}"));
                }
            }
            error(self.host, &e);
            return;
        }
        self.config = self.draft.clone();
        self.refresh();
        self.set_status("Настройки сохранены.");
    }
    unsafe fn pick(&self) -> Option<AppEntry> {
        let mut buf = vec![0u16; 32768];
        let filter: Vec<u16> = "Приложения (*.exe; *.lnk)\0*.exe;*.lnk\0\0"
            .encode_utf16()
            .collect();
        let title = w("Добавить приложение");
        let mut of: OPENFILENAMEW = std::mem::zeroed();
        of.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        of.hwndOwner = self.host;
        of.lpstrFilter = filter.as_ptr();
        of.lpstrFile = buf.as_mut_ptr();
        of.nMaxFile = buf.len() as u32;
        of.lpstrTitle = title.as_ptr();
        of.Flags = OFN_EXPLORER
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR
            | OFN_NODEREFERENCELINKS;
        if GetOpenFileNameW(&mut of) == 0 {
            return None;
        }
        let path = PathBuf::from(std::ffi::OsString::from_wide(
            &buf[..buf.iter().position(|c| *c == 0).unwrap_or(buf.len())],
        ));
        if !valid_app_path(&path) {
            error(self.host, "Выберите локальный файл EXE или LNK.");
            return None;
        }
        let name = path.file_stem()?.to_string_lossy().to_string();
        Some(AppEntry { name, path })
    }
    unsafe fn actions_menu(&self, which: usize, items: &[(usize, &str, bool)]) -> usize {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return 0;
        }
        for (id, label, on) in items {
            AppendMenuW(
                menu,
                MF_STRING | if *on { MF_ENABLED } else { MF_GRAYED },
                *id,
                w(label).as_ptr(),
            );
        }
        let mut r = RECT::default();
        GetWindowRect(self.ctl(which), &mut r);
        let selected = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTALIGN | TPM_TOPALIGN,
            r.right,
            r.bottom,
            0,
            self.host,
            null(),
        ) as usize;
        DestroyMenu(menu);
        selected
    }
    unsafe fn rename(&self) {
        RENAMING.set(true);
        self.layout();
        SetFocus(self.ctl(NAME));
        self.list(NAME, EM_SETSEL, 0, -1);
    }
    unsafe fn add_page(&mut self) {
        if self.draft.profiles.get(self.sel).is_none() {
            return;
        }
        self.label(PATH, "");
        self.label(APP_NAME, "");
        RENAMING.set(false);
        PAGE.set(Page::Add);
        self.set_status("");
        self.update_page();
        self.layout();
        SetFocus(self.ctl(BROWSE));
    }
    unsafe fn finish_add(&mut self) {
        let name = text(self.ctl(APP_NAME));
        let name = name.trim();
        let path = PathBuf::from(text(self.ctl(PATH)).trim());
        if !valid_app_path(&path) {
            error(
                self.host,
                "Выберите локальный абсолютный путь к EXE или LNK.",
            );
            return;
        }
        if name.is_empty() || name.chars().count() > 160 || name.chars().any(char::is_control) {
            error(
                self.host,
                "Укажите название приложения длиной от 1 до 160 символов.",
            );
            return;
        }
        let Some(p) = self.draft.profiles.get_mut(self.sel) else {
            return;
        };
        if p.apps.len() >= 256 {
            error(self.host, "Достигнут предел приложений.");
            return;
        }
        p.apps.push(AppEntry {
            name: name.into(),
            path,
        });
        let i = p.apps.len() - 1;
        PAGE.set(Page::Profiles);
        self.sync_profiles();
        self.refresh_apps(Some(i));
        SetFocus(self.ctl(APPS));
    }
    pub(super) unsafe fn command(&mut self, id: usize, event: usize) {
        if self.load_error.is_some()
            && !matches!(id, PROFILES | GENERAL | BACK_TO_LIST | 33 | 34 | APPS)
        {
            return;
        }
        match id {
            GENERAL if event == 0 => {
                RENAMING.set(false);
                PAGE.set(Page::General);
                self.set_status("");
                self.update_page();
                self.layout();
                SetFocus(self.ctl(STARTUP));
            }
            BACK_TO_LIST => self.show_profiles(),
            PROFILES if event == LBN_SELCHANGE as usize || event == LBN_DBLCLK as usize => {
                let i = self.list(PROFILES, LB_GETCURSEL, 0, 0);
                if i >= 0 {
                    self.sel = i as usize;
                    PAGE.set(Page::Profiles);
                    RENAMING.set(false);
                    self.set_status("");
                    self.refresh_apps(None);
                }
            }
            APPS if event == LBN_SELCHANGE as usize => self.update_row_actions(),
            NAME if event == EN_CHANGE as usize && RENAMING.get() => {
                let v = text(self.ctl(NAME));
                if let Some(p) = self.draft.profiles.get_mut(self.sel) {
                    p.name = v.clone();
                }
                self.label(TITLE, &v);
                self.sync_profiles();
            }
            NAME if event == EN_KILLFOCUS as usize && RENAMING.replace(false) => {
                self.update_page();
                self.layout();
            }
            14 | NEW_PROFILE => {
                if self.draft.profiles.len() >= 128 {
                    error(self.host, "Достигнут предел профилей.");
                    return;
                }
                let mut id = 1;
                while self.draft.profiles.iter().any(|p| p.id == id) {
                    id += 1;
                }
                self.draft.profiles.push(Profile {
                    id,
                    name: format!("Профиль {id}"),
                    apps: vec![],
                });
                self.sel = self.draft.profiles.len() - 1;
                if self.draft.primary.is_none() {
                    self.draft.primary = Some(id)
                }
                PAGE.set(Page::Profiles);
                RENAMING.set(false);
                self.set_status("");
                self.refresh();
                self.rename();
            }
            MORE => {
                let nonprimary = self
                    .draft
                    .profiles
                    .get(self.sel)
                    .is_some_and(|p| Some(p.id) != self.draft.primary);
                match self.actions_menu(
                    MORE,
                    &[
                        (60, "Переименовать", true),
                        (PRIMARY, "Сделать основным", nonprimary),
                        (15, "Удалить профиль", true),
                    ],
                ) {
                    60 => self.rename(),
                    15 => self.command(15, 0),
                    PRIMARY => self.command(PRIMARY, 0),
                    _ => {}
                }
            }
            15 => {
                if self.sel < self.draft.profiles.len()
                    && confirm(
                        self.host,
                        "Удалить профиль из списка? Изменение вступит в силу после сохранения.",
                    )
                {
                    let old = self.draft.profiles.remove(self.sel);
                    if self.draft.primary == Some(old.id) {
                        self.draft.primary = self.draft.profiles.first().map(|p| p.id);
                    }
                    self.refresh();
                }
            }
            PRIMARY => {
                if let Some(p) = self.draft.profiles.get(self.sel) {
                    self.draft.primary = Some(p.id);
                    self.refresh();
                }
            }
            21 => self.add_page(),
            BROWSE => {
                if let Some(a) = self.pick() {
                    self.label(PATH, &a.path.to_string_lossy());
                    self.label(APP_NAME, &a.name);
                    SetFocus(self.ctl(APP_NAME));
                    self.list(APP_NAME, EM_SETSEL, 0, -1);
                }
            }
            ABORT_APP => self.show_profiles(),
            COMMIT_APP => self.finish_add(),
            ROW_MINUS if event != 2 => {
                if self.actions_menu(ROW_MINUS, &[(ROW_MINUS, "Убрать из профиля", true)])
                    == ROW_MINUS
                {
                    self.command(ROW_MINUS, 2);
                }
            }
            22..=24 => {
                let i = self.list(APPS, LB_GETCURSEL, 0, 0);
                if i < 0 {
                    return;
                }
                let i = i as usize;
                let Some(p) = self.draft.profiles.get_mut(self.sel) else {
                    return;
                };
                if i >= p.apps.len() {
                    return;
                }
                let n = match id {
                    22 => {
                        p.apps.remove(i);
                        i.min(p.apps.len().saturating_sub(1))
                    }
                    23 if i > 0 => {
                        p.apps.swap(i - 1, i);
                        i - 1
                    }
                    24 if i + 1 < p.apps.len() => {
                        p.apps.swap(i, i + 1);
                        i + 1
                    }
                    _ => i,
                };
                self.sync_profiles();
                self.refresh_apps(Some(n));
                SetFocus(self.ctl(APPS));
            }
            STARTUP => {
                let previous = self.draft.startup;
                self.draft.startup = !previous;
                motion::start(self.ctl(STARTUP), previous, self.draft.startup);
                self.set_status("");
                self.update_page();
                self.layout();
            }
            THEME => {
                let selected = self.actions_menu(
                    THEME,
                    &[
                        (61, "Как в Windows", true),
                        (62, "Тёмная", true),
                        (63, "Светлая", true),
                    ],
                );
                if selected == 0 {
                    return;
                }
                self.draft.theme = match selected {
                    62 => Theme::Dark,
                    63 => Theme::Light,
                    _ => Theme::System,
                };
                self.update_page();
                self.apply_theme();
            }
            SAVE if PAGE.get() == Page::Add => self.finish_add(),
            SAVE => self.save(),
            RUN if PAGE.get() == Page::Profiles => {
                if let Err(e) = self.draft.validate() {
                    error(self.host, &e)
                } else if let Some(p) = self
                    .draft
                    .profiles
                    .get(self.sel)
                    .filter(|p| !p.apps.is_empty())
                    .cloned()
                {
                    self.dispatch(p)
                }
            }
            33 => {
                if self.may_close() {
                    self.reset_draft();
                }
            }
            34 if self.may_close() => PostQuitMessage(0),
            _ => {}
        }
    }
}
