use super::*;
use windows_sys::Win32::{
    System::Registry::*,
    UI::{Accessibility::HIGHCONTRASTW, Controls::*},
};
#[path = "ui_add_app.rs"]
pub(super) mod add_app;
#[path = "ui_icons.rs"]
mod icons;
#[path = "ui_motion.rs"]
mod motion;
pub(super) use motion::{attach_button_hover, button_hovered, clear_sidebar};
#[path = "ui_menu.rs"]
pub(super) mod menu;
#[path = "ui_paint.rs"]
mod paint;
#[path = "ui_reorder.rs"]
pub(super) mod reorder;
pub(super) use paint::draw_item;
pub(super) const SAVE: usize = 31;
pub(super) const RUN: usize = 32;
const PROFILES: usize = 13;
const ADD_PROFILE: usize = 14;
const APPS: usize = 20;
const ADD_APP: usize = 21;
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
const STARTUP_REPAIR: usize = 77;
const PATH: usize = 45;
const APP_NAME: usize = 46;
const BROWSE: usize = 47;
const COMMIT_APP: usize = IDOK as usize;
const ABORT_APP: usize = IDCANCEL as usize;
const PATH_LABEL: usize = 50;
const NAME_LABEL: usize = 51;
const ADD_TITLE: usize = 66;
const ADD_DESC: usize = 67;
const ADD_HINT: usize = 68;
const ADD_CLOSE: usize = 69;
const NAME_FRAME: usize = 70;
const PROFILE_NAME_LABEL: usize = 76;
const HINT: usize = 52;
const MARK: usize = 53;
const PRIMARY: usize = 18;
const MORE: usize = 54;
const PROFILE_ICON: usize = 71;
const BACK_TO_LIST: usize = 55;
const FOOT: usize = 56;
const APP_LIST_EMPTY: usize = 57;
const APPEARANCE: usize = 58;
const PLACE_VALUE: usize = 59;
const LANGUAGE_LABEL: usize = 72;
const LANGUAGE_VALUE: usize = 73;
const PROFILE_LAYOUT_LABEL: usize = 74;
const PROFILE_LAYOUT_VALUE: usize = 75;
pub(super) const PROFILE_LAYOUT_TITLE: Text = ("Вид панели профилей", "Profile panel layout");
pub(super) const PROFILE_LAYOUTS: [(ProfileLayout, Text); 2] = [
    (ProfileLayout::List, ("Список", "List")),
    (ProfileLayout::Grid, ("Матрица", "Grid")),
];
const LANGUAGES: [(Language, &str); 2] = [
    (Language::Russian, "Русский"),
    (Language::English, "English"),
];
pub(super) const PLACEMENTS: [(WidgetPlacement, Text); 4] = [
    (WidgetPlacement::Left, ("Слева", "Left")),
    (WidgetPlacement::Right, ("Справа", "Right")),
    (
        WidgetPlacement::BeforeIcons,
        ("Перед значками", "Before taskbar icons"),
    ),
    (
        WidgetPlacement::NextToIcons,
        ("Рядом со значками", "Next to taskbar icons"),
    ),
];
const GENERAL_HINT: usize = 60;
const ROW_MINUS: usize = 22;
const ROW_UP: usize = 23;
const ROW_DOWN: usize = 24;
const PRIMARY_LABEL: Text = ("Основной профиль", "Main profile");
const MAKE_PRIMARY_LABEL: Text = ("Сделать основным", "Set as main");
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
const EDIT: u32 = WS_TABSTOP | ES_AUTOHSCROLL as u32;
const CONTROLS: &[(usize, &str, Text, u32)] = &[
    (12, "STATIC", ("ПРОФИЛИ", "PROFILES"), LABEL),
    (
        ADD_PROFILE,
        "BUTTON",
        ("Создать профиль", "Create profile"),
        BTN,
    ),
    (PROFILES, "LISTBOX", ("Профили", "Profiles"), LIST),
    (
        GENERAL,
        "BUTTON",
        ("Общие настройки", "General settings"),
        BTN,
    ),
    (TITLE, "STATIC", ("", ""), LABEL),
    (DESC, "STATIC", ("", ""), LABEL),
    (
        PROFILE_NAME_LABEL,
        "STATIC",
        ("Название профиля", "Profile name"),
        LABEL,
    ),
    // Win32 puts new siblings below existing ones. The edit stays above its frame.
    (NAME, "EDIT", ("", ""), EDIT),
    (NAME_FRAME, "STATIC", ("", ""), LABEL | WS_CLIPSIBLINGS),
    (
        PROFILE_ICON,
        "BUTTON",
        ("Иконка профиля", "Profile icon"),
        BTN,
    ),
    (PRIMARY, "BUTTON", PRIMARY_LABEL, BTN),
    (MORE, "BUTTON", ("Действия профиля", "Profile actions"), BTN),
    (SECTION, "STATIC", ("", ""), LABEL),
    (
        ADD_APP,
        "BUTTON",
        ("Добавить приложение", "Add application"),
        BTN,
    ),
    (
        APPS,
        "LISTBOX",
        (
            "Приложения в порядке запуска",
            "Applications in launch order",
        ),
        LIST | WS_CLIPSIBLINGS,
    ),
    (
        APP_LIST_EMPTY,
        "STATIC",
        ("В профиле пока нет приложений", "This profile is empty"),
        LABEL,
    ),
    (ROW_UP, "BUTTON", ("Переместить выше", "Move up"), BTN),
    (ROW_DOWN, "BUTTON", ("Переместить ниже", "Move down"), BTN),
    (
        ROW_MINUS,
        "BUTTON",
        ("Действия приложения", "Application actions"),
        BTN,
    ),
    (HINT, "STATIC", ("", ""), LABEL),
    (MARK, "STATIC", ("AppLauncher", "AppLauncher"), LABEL),
    (
        EMPTY,
        "STATIC",
        ("Профилей пока нет", "No profiles yet"),
        LABEL,
    ),
    (
        NEW_PROFILE,
        "BUTTON",
        ("Создать профиль", "Create profile"),
        BTN,
    ),
    (
        AUTOSTART_LABEL,
        "STATIC",
        (
            "Запускать AppLauncher при входе",
            "Start AppLauncher at sign-in",
        ),
        LABEL,
    ),
    (STARTUP, "BUTTON", ("Автозапуск", "Start at sign-in"), BTN),
    (
        STARTUP_REPAIR,
        "BUTTON",
        ("Синхронизировать автозапуск", "Sync startup"),
        BTN,
    ),
    (
        PLACE,
        "STATIC",
        ("Положение виджета", "Widget placement"),
        LABEL,
    ),
    (PLACE_VALUE, "BUTTON", ("Справа", "Right"), BTN),
    (APPEARANCE, "STATIC", ("ВНЕШНИЙ ВИД", "APPEARANCE"), LABEL),
    (
        GENERAL_HINT,
        "STATIC",
        (
            "Если значок скрыт, запустите AppLauncher.exe --settings из папки приложения.",
            "If the icon is hidden, run AppLauncher.exe --settings from the application folder.",
        ),
        LABEL,
    ),
    (THEME_LABEL, "STATIC", ("Тема", "Theme"), LABEL),
    (THEME, "BUTTON", ("Как в Windows", "Windows default"), BTN),
    (
        LANGUAGE_LABEL,
        "STATIC",
        ("Язык интерфейса", "Interface language"),
        LABEL,
    ),
    (LANGUAGE_VALUE, "BUTTON", ("Русский", "Russian"), BTN),
    (PROFILE_LAYOUT_LABEL, "STATIC", PROFILE_LAYOUT_TITLE, LABEL),
    (PROFILE_LAYOUT_VALUE, "BUTTON", ("Список", "List"), BTN),
    (
        BACK_TO_LIST,
        "BUTTON",
        ("К профилям", "Back to profiles"),
        BTN,
    ),
    (FOOT, "STATIC", ("", ""), LABEL),
    (NOTE, "STATIC", ("", ""), LABEL),
    (RUN, "BUTTON", ("Запустить профиль", "Run profile"), BTN),
    (33, "BUTTON", ("Отмена", "Cancel"), BTN),
    (SAVE, "BUTTON", ("Сохранить", "Save"), BTN),
];
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Page {
    #[default]
    Profiles,
    General,
}
thread_local! {
    static PAGE:Cell<Page>=const{Cell::new(Page::Profiles)};
    static CURRENT_PROFILE_ICON:Cell<ProfileIcon>=const{Cell::new(ProfileIcon::Default)};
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
    if language() == Language::English {
        return format!(
            "{n} {}",
            if n == 1 {
                "application"
            } else {
                "applications"
            }
        );
    }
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
unsafe extern "system" fn app_list_proc(
    h: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    sub_id: usize,
    _: usize,
) -> isize {
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass};
    if reorder::handle(h, msg, wp, lp) {
        return isize::from(msg == WM_SETCURSOR);
    }
    match msg {
        WM_KEYDOWN if wp == VK_DELETE as usize => {
            SendMessageW(GetParent(h), WM_COMMAND, ROW_MINUS, 2);
            return 0;
        }
        WM_SYSKEYDOWN if wp == VK_UP as usize || wp == VK_DOWN as usize => {
            SendMessageW(
                GetParent(h),
                WM_COMMAND,
                if wp == VK_UP as usize {
                    ROW_UP
                } else {
                    ROW_DOWN
                },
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
            RemoveWindowSubclass(h, Some(app_list_proc), sub_id);
            BufferedPaintUnInit();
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
            .map(|e| {
                trf!(
                    "Исходный файл не изменён: {e}",
                    "The original file was kept: {e}"
                )
            })
            .unwrap_or_else(|| s.to_owned());
        self.status = message;
        if self.ready {
            self.layout();
        }
    }
    pub(super) unsafe fn set_placement_status(&mut self, status: PlacementStatus) {
        if self.placement_status != status {
            self.placement_status = status;
            if self.ready && PAGE.get() == Page::General {
                self.label(DESC, localize(status.label()));
            }
        }
    }

    unsafe fn list(&self, id: usize, msg: u32, wp: usize, lp: isize) -> isize {
        SendMessageW(self.ctl(id), msg, wp, lp)
    }
    pub(super) unsafe fn init_ui(&mut self) {
        let inst = GetModuleHandleW(null());
        for &(id, class, title, style) in CONTROLS {
            let control = CreateWindowExW(
                0,
                w(class).as_ptr(),
                w(localize(title)).as_ptr(),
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
            if class == "BUTTON" && id != GENERAL && !control.is_null() {
                attach_button_hover(control);
            }
        }
        self.list(NAME, EM_SETLIMITTEXT, MAX_LABEL_CHARS * 2, 0);
        if windows_sys::Win32::UI::Shell::SetWindowSubclass(
            self.ctl(APPS),
            Some(app_list_proc),
            1,
            0,
        ) != 0
        {
            BufferedPaintInit();
        }
        icons::attach(self.host);
        motion::attach(self.ctl(STARTUP));
        motion::attach_sidebar(self.ctl(PROFILES), self.ctl(GENERAL));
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
        add_app::refresh_theme();
        motion::sync_windows_preferences(high);
        let palette = paint::pal();
        // Keep Windows snap, title controls and keyboard system menu, but
        // continue the approved panel palette through the native caption.
        super::corners::native(self.host, high);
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
        let dirty = self.has_unsaved_changes();
        let changed = tr!("Есть несохранённые изменения", "You have unsaved changes");
        let note = match (self.status.is_empty(), dirty) {
            (true, true) => changed.to_owned(),
            (false, true) => format!("{changed}\n{}", self.status),
            _ => self.status.clone(),
        };
        if !note.is_empty() {
            self.label(NOTE, &note);
        }
        self.label(
            RUN,
            if dirty {
                tr!("Запустить сохранённый профиль", "Run saved profile")
            } else {
                tr!("Запустить профиль", "Run profile")
            },
        );
        EnableWindow(self.ctl(SAVE), (dirty && self.load_error.is_none()) as i32);
        EnableWindow(self.ctl(33), dirty as i32);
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
            let left = x * d / 96;
            let top = y * d / 96;
            MoveWindow(
                ctl,
                left,
                top,
                ((x + w) * d / 96 - left).max(1),
                ((y + h) * d / 96 - top).max(1),
                0,
            );
            if IsWindowVisible(ctl) == 0 {
                ShowWindow(ctl, SW_SHOWNA);
            }
            shown.push(id);
        };
        pos(12, 24, 22, side - 80, 29);
        pos(ADD_PROFILE, side - 44, 22, 29, 29);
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
            let button_size = 32;
            let button_top = 24;
            let button_gap = 10;
            let menu_left = x + area - button_size;
            let primary_left = menu_left - button_gap - badge;
            let icon_left = primary_left - button_gap - button_size;
            let title_width = icon_left - x - 5;
            if rename {
                pos(PROFILE_NAME_LABEL, x, 7, title_width, 18);
                pos(NAME_FRAME, x, 27, title_width, 34);
                pos(NAME, x + 10, 34, title_width - 20, 20);
            } else {
                pos(TITLE, x, 20, title_width, 41);
            }
            pos(
                PROFILE_ICON,
                icon_left,
                button_top,
                button_size,
                button_size,
            );
            pos(PRIMARY, primary_left, button_top, badge, button_size);
            pos(MORE, menu_left, button_top, button_size, button_size);
            pos(DESC, x, 63, area, 24);
            pos(SECTION, x, 106, area - add - 12, 34);
            if n == 0 {
                pos(APP_LIST_EMPTY, x, 138, area, 56);
                pos(ADD_APP, x + (area - add) / 2, 208, add, 34);
            } else {
                pos(ADD_APP, width - 27 - add, 106, add, 34);
                let list_h = (n as i32 * 59).min((foot - 198).max(59));
                pos(APPS, x, 150, area, list_h);
                pos(HINT, x, 150 + list_h + 9, area, 28);
                // Buttons are positioned independently below from the native selected row.
            }
            let run_width = if dirty { 255 } else { 168 };
            if IsWindowEnabled(self.ctl(RUN)) != 0 {
                pos(RUN, width - 220 - run_width, height - 49, run_width, 34);
            }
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
            if dirty {
                pos(33, width - 224, height - 48, 86, 34);
                pos(SAVE, width - 130, height - 48, 106, 34);
            }
        } else {
            pos(TITLE, x, 20, area, 46);
            pos(DESC, x, 69, area, 24);
            pos(SECTION, x, 93, area, 22);
            pos(AUTOSTART_LABEL, x, 115, area - 98, 56);
            pos(STARTUP, width - 125, 115, 98, 56);
            pos(PLACE, x, 171, area - 172, 56);
            pos(PLACE_VALUE, width - 199, 171, 172, 56);
            pos(APPEARANCE, x, 231, area, 24);
            pos(THEME_LABEL, x, 255, area - 152, 56);
            pos(THEME, width - 179, 255, 152, 56);
            pos(LANGUAGE_LABEL, x, 311, area - 152, 40);
            pos(LANGUAGE_VALUE, width - 179, 311, 152, 40);
            pos(PROFILE_LAYOUT_LABEL, x, 351, area - 152, 40);
            pos(PROFILE_LAYOUT_VALUE, width - 179, 351, 152, 40);
            if self.can_repair_startup() {
                pos(
                    STARTUP_REPAIR,
                    x,
                    394,
                    area.min(245),
                    (foot - 394).clamp(24, 34),
                );
            } else if foot >= 423 {
                pos(GENERAL_HINT, x, 398, area, (foot - 398).min(44));
            }
            pos(33, width - 224, height - 48, 86, 34);
            pos(SAVE, width - 130, height - 48, 106, 34);
        }
        let foot_width = if page == Page::Profiles && !self.draft.profiles.is_empty() {
            width - if dirty { 497 } else { 410 }
        } else {
            width - 270
        };
        if note.is_empty() {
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
            && !reorder::active()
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
                    tr!("Основной", "Main")
                } else {
                    ""
                }
            );
            let item = self.list(PROFILES, LB_ADDSTRING, 0, w(&a).as_ptr() as isize);
            if item >= 0 {
                self.list(
                    PROFILES,
                    LB_SETITEMDATA,
                    item as usize,
                    profile_icons::index(p.icon) as isize,
                );
            }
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
        self.label(
            AUTOSTART_LABEL,
            &format!(
                "{}\n{}",
                tr!(
                    "Запускать AppLauncher при входе",
                    "Start AppLauncher at sign-in"
                ),
                self.startup_status.label()
            ),
        );
        CURRENT_PROFILE_ICON.set(p.map_or(ProfileIcon::Default, |p| p.icon));
        let (title, desc, section, hint) = match page {
            Page::General => (
                tr!("Общие настройки", "General settings"),
                localize(self.placement_status.label()),
                "WINDOWS".to_string(),
                "",
            ),
            Page::Profiles => {
                if let Some(p) = p {
                    (
                        p.name.as_str(),
                        tr!(
                            "Приложения запускаются сверху вниз, без пауз.",
                            "Applications launch in order without delays."
                        ),
                        trf!(
                            "ПОРЯДОК ЗАПУСКА  /  {}",
                            "LAUNCH ORDER  /  {}",
                            p.apps.len()
                        ),
                        tr!(
                            "Выберите приложение и используйте стрелки или перетащите строку за ручку.",
                            "Select an application and use the arrows, or drag the row by its handle."
                        ),
                    )
                } else if !editable {
                    (
                        tr!("Настройки недоступны", "Settings unavailable"),
                        tr!(
                            "Не удалось прочитать конфигурацию. Исходный файл не изменён.",
                            "Could not read the configuration. The original file was kept."
                        ),
                        String::new(),
                        tr!(
                            "Исправьте файл настроек и перезапустите AppLauncher.",
                            "Fix the configuration file and restart AppLauncher."
                        ),
                    )
                } else {
                    (
                        "",
                        "",
                        String::new(),
                        tr!("Создайте профиль, добавьте приложения и расставьте их в нужном порядке.", "Create a profile, add applications, and arrange them in order."),
                    )
                }
            }
        };
        for (id, txt) in [
            (TITLE, title),
            (
                PROFILE_ICON,
                &trf!(
                    "Иконка профиля — {}",
                    "Profile icon — {}",
                    localize(
                        profile_icons::CHOICES[profile_icons::index(CURRENT_PROFILE_ICON.get())].1
                    ),
                ),
            ),
            (DESC, desc),
            (SECTION, &section),
            (HINT, hint),
            (
                NEW_PROFILE,
                if editable {
                    tr!("Создать профиль", "Create profile")
                } else {
                    tr!("Показать путь к файлу", "Show config path")
                },
            ),
            (
                FOOT,
                if page == Page::General {
                    tr!(
                        "Изменения вступят в силу после сохранения",
                        "Save to apply your changes"
                    )
                } else if p.is_some() {
                    tr!("Все изменения сохранены", "All changes saved")
                } else {
                    ""
                },
            ),
            (
                PRIMARY,
                if p.is_some_and(|p| Some(p.id) == self.draft.primary) {
                    localize(PRIMARY_LABEL)
                } else {
                    localize(MAKE_PRIMARY_LABEL)
                },
            ),
            (
                STARTUP,
                if self.draft.startup {
                    tr!("Запуск запрошен", "Start at sign-in requested")
                } else {
                    tr!("Запуск не запрошен", "Start at sign-in not requested")
                },
            ),
            (
                THEME,
                match self.draft.theme {
                    Theme::System => tr!("Как в Windows", "Windows default"),
                    Theme::Dark => tr!("Тёмная", "Dark"),
                    Theme::Light => tr!("Светлая", "Light"),
                },
            ),
            (
                LANGUAGE_VALUE,
                if self.draft.language == Language::Russian {
                    LANGUAGES[0].1
                } else {
                    LANGUAGES[1].1
                },
            ),
            (
                PLACE_VALUE,
                PLACEMENTS
                    .iter()
                    .find(|(position, _)| *position == self.draft.widget_placement)
                    .map_or(tr!("Справа", "Right"), |(_, label)| localize(*label)),
            ),
            (
                PROFILE_LAYOUT_VALUE,
                if self.layout_error.is_some() {
                    tr!("Восстановить вид…", "Recover layout…")
                } else {
                    PROFILE_LAYOUTS
                        .iter()
                        .find(|(layout, _)| *layout == self.draft_layout)
                        .map_or(tr!("Список", "List"), |(_, label)| localize(*label))
                },
            ),
            (
                EMPTY,
                if editable {
                    tr!("Профилей пока нет", "No profiles yet")
                } else {
                    tr!("Редактирование недоступно", "Editing unavailable")
                },
            ),
        ] {
            self.label(id, txt);
        }
        if !RENAMING.get() {
            self.label(NAME, p.map_or("", |p| &p.name));
        }
        if let Some(err) = &self.load_error {
            self.label(
                NOTE,
                &trf!(
                    "Исходный файл не изменён: {err}",
                    "The original file was kept: {err}"
                ),
            );
        }
        for id in [
            ADD_PROFILE,
            ADD_APP,
            STARTUP,
            PLACE_VALUE,
            PROFILE_LAYOUT_VALUE,
            THEME,
            LANGUAGE_VALUE,
            MORE,
            PROFILE_ICON,
            PRIMARY,
        ] {
            EnableWindow(self.ctl(id), editable as i32);
        }
        EnableWindow(self.ctl(STARTUP_REPAIR), self.can_repair_startup() as i32);
        let can_run = p
            .and_then(|draft| saved_profile(&self.config, draft.id))
            .is_some_and(|saved| !saved.apps.is_empty());
        EnableWindow(self.ctl(RUN), can_run as i32);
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
        self.draft_layout = self.profile_layout;
        self.sel = self
            .draft
            .primary
            .and_then(|id| self.draft.profiles.iter().position(|p| p.id == id))
            .unwrap_or(0);
        RENAMING.set(false);
        self.set_status("");
        self.refresh();
    }
    fn has_unsaved_changes(&self) -> bool {
        self.config != self.draft || self.profile_layout != self.draft_layout
    }

    pub(super) unsafe fn may_close(&self) -> bool {
        !self.has_unsaved_changes()
            || confirm(
                self.host,
                tr!(
                    "Отменить несохранённые изменения?",
                    "Discard unsaved changes?"
                ),
            )
    }
    pub(super) unsafe fn set_widget_placement(&mut self, placement: WidgetPlacement) {
        let mut saved = self.config.clone();
        saved.widget_placement = placement;
        let changed = saved != self.config;
        if self.save_widget_choice(saved) {
            self.draft.widget_placement = placement;
            if changed {
                request_recheck();
            }
            self.refresh_widget_choice();
        }
    }

    pub(super) unsafe fn set_profile_layout(&mut self, layout: ProfileLayout) {
        if self.load_error.is_some() {
            self.open();
            return;
        }
        if !self.ensure_layout_readable() {
            return;
        }
        if let Err(message) = self.persist_profile_layout(layout) {
            error(self.host, &message);
            return;
        }
        self.draft_layout = layout;
        self.refresh_widget_choice();
    }

    // Called only for a user-initiated layout action; never during startup or an unrelated save.
    unsafe fn ensure_layout_readable(&mut self) -> bool {
        let Some(details) = &self.layout_error else {
            return true;
        };
        let path = self.path.with_file_name("profile-layout.json");
        if !confirm(self.host, &trf!(
            "Не удалось прочитать вид панели:\n{}\n{details}\n\nПереместить повреждённый файл в резервную папку рядом с ним и восстановить прежний или стандартный вид? Профили не будут изменены.",
            "Could not read the panel layout:\n{}\n{details}\n\nMove the damaged file to a backup folder beside it and restore the previous or default layout? Profiles will not change.",
            path.display()
        )) { return false; }
        match recover_profile_layout(&self.path, self.config.language) {
            Ok((layout, backup)) => {
                self.profile_layout = layout;
                self.draft_layout = layout;
                self.layout_error = None;
                self.set_status(&trf!(
                    "Исходный вид сохранён: {}",
                    "Original layout backed up to: {}",
                    backup.display()
                ));
                self.refresh_widget_choice();
                true
            }
            Err(message) => {
                error(self.host, &message);
                false
            }
        }
    }

    unsafe fn persist_profile_layout(&mut self, layout: ProfileLayout) -> Result<(), String> {
        if self.profile_layout != layout {
            if let Err(message) = save_profile_layout(
                &self.path,
                self.profile_layout,
                layout,
                self.config.language,
            ) {
                self.layout_error = load_profile_layout(&self.path).err();
                self.refresh_widget_choice();
                return Err(message);
            }
            self.profile_layout = layout;
            surface::close();
        }
        Ok(())
    }

    unsafe fn save_widget_choice(&mut self, saved: Config) -> bool {
        if self.load_error.is_some() {
            self.open();
            return false;
        }
        if self.config != saved {
            if let Err(message) = save_config_if_current(&self.path, &self.config, &saved) {
                error(self.host, &message);
                return false;
            }
            self.config = saved;
        }
        true
    }

    unsafe fn refresh_widget_choice(&mut self) {
        if self.ready {
            self.update_page();
            self.layout();
        }
    }
    fn can_repair_startup(&self) -> bool {
        self.load_error.is_none()
            && self.config.startup == self.draft.startup
            && self.startup_status.needs_sync(self.config.startup)
    }

    pub(super) unsafe fn refresh_startup_status(&mut self) {
        if PAGE.get() == Page::General {
            self.startup_status = launch::startup_status();
            if self.ready {
                self.update_page();
            }
        }
    }

    unsafe fn prepare_startup(
        &self,
        enabled: bool,
    ) -> Option<Result<launch::StartupPlan, launch::StartupError>> {
        match launch::plan_startup(enabled) {
            Ok(plan) if plan.other_copy() => {
                let question = if enabled {
                    tr!("Автозапуск настроен для другой копии AppLauncher. Заменить её этой копией?", "Another copy of AppLauncher starts at sign-in. Replace it with this copy?")
                } else {
                    tr!("Автозапуск настроен для другой копии AppLauncher. Удалить её запись автозапуска?", "Another copy of AppLauncher starts at sign-in. Remove its startup entry?")
                };
                confirm(self.host, question).then(|| Ok(plan.confirm()))
            }
            result => Some(result),
        }
    }

    unsafe fn repair_startup(&mut self) {
        if !self.can_repair_startup() {
            return;
        }
        let Some(plan) = self.prepare_startup(self.config.startup) else {
            return;
        };
        let result = plan.and_then(launch::apply_startup);
        self.refresh_startup_status();
        self.set_status(match &result {
            Ok(()) => tr!("Запись автозапуска проверена.", "Startup entry checked."),
            Err(_) => tr!("Автозапуск не изменён.", "Startup was not changed."),
        });
        if let Err(message) = result {
            error(self.host, &message.to_string());
        }
    }

    unsafe fn save(&mut self) {
        if self.load_error.is_some() {
            error(self.host,&trf!("Исходные настройки сохранены. Исправьте или переместите файл и перезапустите AppLauncher:\n{}", "The original settings were kept. Fix or move the file and restart AppLauncher:\n{}",self.path.display()));
            return;
        }
        if let Err(e) = self.draft.validate() {
            error(self.host, &e);
            return;
        }
        if self.config == self.draft && self.profile_layout != self.draft_layout {
            // A layout-only edit must not rewrite/migrate config.json or reconcile autostart.
            if let Err(message) = self.persist_profile_layout(self.draft_layout) {
                error(self.host, &message);
            } else {
                self.set_status(tr!("Вид панели сохранён.", "Profile panel layout saved."));
            }
            return;
        }
        let enabled = self.draft.startup;
        let change = if self.config.startup == enabled {
            None
        } else {
            match self.prepare_startup(enabled) {
                Some(plan) => Some(plan),
                None => {
                    self.draft.startup = self.config.startup;
                    self.refresh();
                    self.set_status(tr!(
                        "Автозапуск не изменён. Остальные правки можно сохранить.",
                        "Startup settings were kept. You can still save the other changes."
                    ));
                    return;
                }
            }
        };
        if let Err(e) = save_config_if_current(&self.path, &self.config, &self.draft) {
            error(self.host, &e);
            return;
        }
        let placement_changed = self.config.widget_placement != self.draft.widget_placement;
        let language_changed = self.config.language != self.draft.language;
        // A visible picker describes the previous saved profiles. Revoke its
        // queued row action before making the edited configuration current.
        surface::close();
        self.config = self.draft.clone();
        if language_changed {
            set_language(self.config.language);
            SetWindowTextW(self.host, w(localize(EDITOR_TITLE)).as_ptr());
            for &(id, class, title, _) in CONTROLS {
                if class != "EDIT" && !title.0.is_empty() {
                    self.label(id, localize(title));
                }
            }
            about::refresh_language();
        }
        if placement_changed {
            request_recheck();
        }
        let layout_error = self.persist_profile_layout(self.draft_layout).err();
        let startup_error = change.and_then(|plan| plan.and_then(launch::apply_startup).err());
        self.refresh_startup_status();
        self.refresh();
        if let Some(message) = &startup_error {
            error(self.host, &message.to_string());
        }
        if let Some(message) = layout_error {
            self.set_status(tr!(
                "Вид панели не сохранён.",
                "Profile panel layout was not saved."
            ));
            error(self.host, &message);
        } else if startup_error.is_some() {
            self.set_status(tr!(
                "Настройки сохранены. Автозапуск не обновлён.",
                "Settings saved. Could not update startup."
            ));
        } else {
            self.set_status(tr!("Настройки сохранены.", "Settings saved."));
        }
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
    pub(super) unsafe fn command(&mut self, id: usize, event: usize) {
        if self.load_error.is_some()
            && !matches!(
                id,
                PROFILES | GENERAL | BACK_TO_LIST | NEW_PROFILE | 33 | 34 | APPS
            )
        {
            return;
        }
        match id {
            NEW_PROFILE if self.load_error.is_some() => {
                error(
                    self.host,
                    &trf!(
                        "Файл не изменён. Исправьте его и перезапустите AppLauncher:\n{}",
                        "The file was kept. Fix it and restart AppLauncher:\n{}",
                        self.path.display()
                    ),
                );
            }
            GENERAL if event == 0 => {
                RENAMING.set(false);
                PAGE.set(Page::General);
                self.refresh_startup_status();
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
                self.layout();
            }
            NAME if event == EN_KILLFOCUS as usize && RENAMING.replace(false) => {
                self.update_page();
                self.layout();
            }
            ADD_PROFILE | NEW_PROFILE => {
                if self.draft.profiles.len() >= 128 {
                    error(
                        self.host,
                        tr!("Достигнут предел профилей.", "Profile limit reached."),
                    );
                    return;
                }
                let id = next_profile_id(&self.config, &self.draft);
                self.draft.profiles.push(Profile {
                    id,
                    name: trf!("Профиль {id}", "Profile {id}"),
                    apps: vec![],
                    icon: ProfileIcon::Default,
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
            PROFILE_ICON => {
                let Some(profile) = self.draft.profiles.get(self.sel) else {
                    return;
                };
                let items = profile_icons::CHOICES.map(|(icon, name, glyph)| menu::Item {
                    id: profile_icons::index(icon) + 1,
                    label: localize(name),
                    glyph,
                    checked: icon == profile.icon,
                    enabled: true,
                });
                let selected = menu::track_icons(self.host, self.ctl(PROFILE_ICON), &items);
                if let Some((icon, ..)) = selected
                    .checked_sub(1)
                    .and_then(|i| profile_icons::CHOICES.get(i))
                {
                    self.draft.profiles[self.sel].icon = *icon;
                    let list = self.ctl(PROFILES);
                    self.list(
                        PROFILES,
                        LB_SETITEMDATA,
                        self.sel,
                        profile_icons::index(*icon) as isize,
                    );
                    InvalidateRect(list, null(), 0);
                    self.update_page();
                    self.layout();
                    InvalidateRect(self.ctl(PROFILE_ICON), null(), 0);
                }
            }
            MORE => {
                let nonprimary = self
                    .draft
                    .profiles
                    .get(self.sel)
                    .is_some_and(|p| Some(p.id) != self.draft.primary);
                match menu::track(
                    self.host,
                    self.ctl(MORE),
                    &[
                        menu::Item::new(60, tr!("Переименовать", "Rename")),
                        menu::Item {
                            enabled: nonprimary,
                            ..menu::Item::new(PRIMARY, tr!("Сделать основным", "Set as main"))
                        },
                        menu::Item::new(15, tr!("Удалить профиль", "Delete profile")),
                    ],
                ) {
                    60 => self.rename(),
                    15 => self.command(15, 0),
                    PRIMARY => self.command(PRIMARY, 0),
                    _ => {}
                }
            }
            15 => {
                if let Some(selected) = self.draft.profiles.get(self.sel) {
                    let mut message = String::from(tr!(
                        "Удалить профиль из списка? Изменение вступит в силу после сохранения.",
                        "Remove this profile from the list? Save to apply the change."
                    ));
                    if self.draft.primary == Some(selected.id) {
                        if let Some(next) = self.draft.profiles.iter().find(|p| p.id != selected.id)
                        {
                            message.push_str(&trf!(
                                "\nНовым основным станет «{}».",
                                "\n“{}” will become the main profile.",
                                next.name
                            ));
                        }
                    }
                    if !confirm(self.host, &message) {
                        return;
                    }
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
            ADD_APP => {
                PostMessageW(self.host, ADD_APPLICATION, 0, 0);
            }
            ROW_MINUS if event != 2 => {
                if self.actions_menu(
                    ROW_MINUS,
                    &[(
                        ROW_MINUS,
                        tr!("Убрать из профиля…", "Remove from profile…"),
                        true,
                    )],
                ) == ROW_MINUS
                    && confirm(
                        self.host,
                        tr!(
                            "Убрать приложение из профиля? Изменение вступит в силу после сохранения.",
                            "Remove the application from the profile? The change takes effect after saving."
                        ),
                    )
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
            STARTUP_REPAIR => self.repair_startup(),
            STARTUP => {
                let previous = self.draft.startup;
                self.draft.startup = !previous;
                motion::start(self.ctl(STARTUP), previous, self.draft.startup);
                self.set_status("");
                self.update_page();
                self.layout();
            }
            PLACE_VALUE => {
                let items = std::array::from_fn::<_, { PLACEMENTS.len() }, _>(|i| menu::Item {
                    checked: self.draft.widget_placement == PLACEMENTS[i].0,
                    ..menu::Item::new(64 + i, localize(PLACEMENTS[i].1))
                });
                let selected = menu::track(self.host, self.ctl(PLACE_VALUE), &items);
                if let Some((position, _)) =
                    selected.checked_sub(64).and_then(|i| PLACEMENTS.get(i))
                {
                    self.draft.widget_placement = *position;
                    self.set_status("");
                    self.update_page();
                    self.layout();
                }
            }
            PROFILE_LAYOUT_VALUE => {
                // Recovery is a separate, explicitly confirmed action. The next click chooses a layout.
                if self.layout_error.is_some() {
                    self.ensure_layout_readable();
                    return;
                }
                let items =
                    std::array::from_fn::<_, { PROFILE_LAYOUTS.len() }, _>(|i| menu::Item {
                        checked: self.draft_layout == PROFILE_LAYOUTS[i].0,
                        ..menu::Item::new(64 + i, localize(PROFILE_LAYOUTS[i].1))
                    });
                let selected = menu::track(self.host, self.ctl(PROFILE_LAYOUT_VALUE), &items);
                if let Some((layout, _)) = selected
                    .checked_sub(64)
                    .and_then(|i| PROFILE_LAYOUTS.get(i))
                {
                    self.draft_layout = *layout;
                    self.set_status("");
                    self.update_page();
                    self.layout();
                }
            }
            THEME => {
                let themes = [
                    (Theme::System, tr!("Как в Windows", "Windows default")),
                    (Theme::Dark, tr!("Тёмная", "Dark")),
                    (Theme::Light, tr!("Светлая", "Light")),
                ];
                let items = std::array::from_fn::<_, 3, _>(|i| menu::Item {
                    checked: self.draft.theme == themes[i].0,
                    ..menu::Item::new(61 + i, themes[i].1)
                });
                let selected = menu::track(self.host, self.ctl(THEME), &items);
                let Some((theme, _)) = selected.checked_sub(61).and_then(|i| themes.get(i)) else {
                    return;
                };
                self.draft.theme = *theme;
                self.update_page();
                self.apply_theme();
                self.layout();
            }
            SAVE => self.save(),
            LANGUAGE_VALUE => {
                let items = std::array::from_fn::<_, { LANGUAGES.len() }, _>(|i| menu::Item {
                    checked: self.draft.language == LANGUAGES[i].0,
                    ..menu::Item::new(i + 1, LANGUAGES[i].1)
                });
                let selected = menu::track(self.host, self.ctl(LANGUAGE_VALUE), &items);
                if let Some((language, _)) = selected.checked_sub(1).and_then(|i| LANGUAGES.get(i))
                {
                    self.draft.language = *language;
                    self.update_page();
                    self.layout();
                }
            }
            RUN if PAGE.get() == Page::Profiles => {
                if let Some(id) = self.draft.profiles.get(self.sel).map(|p| p.id) {
                    self.dispatch_saved(id);
                }
            }
            33 => {
                if self.may_close() {
                    self.reset_draft();
                }
            }
            34 if self.exiting || self.may_close() => self.request_exit(),
            _ => {}
        }
    }
}

pub(super) unsafe fn add_application(owner: HWND) {
    if add_app::is_open() {
        add_app::focus();
        return;
    }
    let mut profile = None;
    with(|s| {
        if s.ready && s.load_error.is_none() && PAGE.get() == Page::Profiles {
            profile = s.draft.profiles.get(s.sel).map(|p| (p.id, p.apps.len()));
        }
    });
    let Some((id, count)) = profile else {
        return;
    };
    if count >= 256 {
        error(
            owner,
            tr!("Достигнут предел приложений.", "Application limit reached."),
        );
        return;
    }
    let previous_focus = GetFocus();
    if let Some(entry) = add_app::show(owner) {
        with(|s| {
            if let Some(p) = s.draft.profiles.get_mut(s.sel).filter(|p| p.id == id) {
                p.apps.push(entry);
                let i = p.apps.len() - 1;
                s.sync_profiles();
                s.refresh_apps(Some(i));
                SetFocus(s.ctl(APPS));
            }
        });
    } else if !previous_focus.is_null() && IsChild(owner, previous_focus) != 0 {
        SetFocus(previous_focus);
    }
}
