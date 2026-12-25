use super::*;
use std::os::windows::ffi::OsStringExt;
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};

const TITLE_TEXT: Text = ("Добавить приложение", "Add application");
const WIDTH: i32 = 560;
const HEIGHT: i32 = 363;
const BOX_HEIGHT: i32 = 35;
pub(super) const PATH_HELP: usize = 90;
pub(super) const NAME_HELP: usize = 91;
const PATH_FORMATS: Text = ("Файл .exe или ярлык .lnk", "An .exe file or .lnk shortcut");
const CONTROLS: &[(usize, &str, Text, u32)] = &[
    (ADD_TITLE, "STATIC", TITLE_TEXT, LABEL),
    (
        ADD_DESC,
        "STATIC",
        (
            "Укажите программу или ярлык, который нужно запускать.",
            "Choose the application or shortcut to launch.",
        ),
        LABEL,
    ),
    (
        PATH_LABEL,
        "STATIC",
        (
            "Путь к приложению или ярлыку",
            "Path to the application or shortcut",
        ),
        LABEL,
    ),
    (PATH, "EDIT", ("", ""), WS_TABSTOP | ES_AUTOHSCROLL as u32),
    (BROWSE, "BUTTON", ("Обзор…", "Browse…"), BTN),
    (PATH_HELP, "STATIC", PATH_FORMATS, LABEL),
    (
        NAME_LABEL,
        "STATIC",
        ("Название в списке", "Display name"),
        LABEL,
    ),
    (
        APP_NAME,
        "EDIT",
        ("", ""),
        WS_TABSTOP | ES_AUTOHSCROLL as u32,
    ),
    (NAME_HELP, "STATIC", ("", ""), LABEL),
    (
        ADD_HINT,
        "STATIC",
        (
            "Новая запись появится в конце списка.",
            "The new application will appear at the end of the list.",
        ),
        LABEL,
    ),
    (ABORT_APP, "BUTTON", ("Отмена", "Cancel"), BTN),
    (COMMIT_APP, "BUTTON", ("Добавить", "Add"), BTN),
    (ADD_CLOSE, "BUTTON", ("Закрыть", "Close"), BTN),
];

#[repr(C, align(4))]
struct Template {
    header: DLGTEMPLATE,
    menu: u16,
    class: u16,
    title: u16,
}

struct Dialog {
    scrim: HWND,
    frame: Cell<HWND>,
    font: Cell<HFONT>,
    result: RefCell<Option<AppEntry>>,
}

thread_local! {
    static ACTIVE: Cell<HWND> = const { Cell::new(null_mut()) };
}

pub(in crate::native) fn is_open() -> bool {
    !ACTIVE.get().is_null()
}

pub(in crate::native) unsafe fn focus() {
    let h = ACTIVE.get();
    if !h.is_null() {
        SetForegroundWindow(GetLastActivePopup(h));
    }
}

pub(super) fn field(id: usize) -> RECT {
    let (top, right) = if id == PATH { (116, 439) } else { (207, 536) };
    RECT {
        left: 24,
        top,
        right,
        bottom: top + BOX_HEIGHT,
    }
}

fn px(value: i32, dpi: i32) -> i32 {
    (value * dpi + 48) / 96
}

pub(in crate::native) unsafe fn place(owner: HWND) {
    let h = ACTIVE.get();
    if h.is_null() || GetWindow(h, GW_OWNER) != owner {
        return;
    }
    let data = &*(GetWindowLongPtrW(h, GWLP_USERDATA) as *const Dialog);
    let mut bounds = RECT::default();
    let mut origin = POINT::default();
    if GetClientRect(owner, &mut bounds) == 0 || ClientToScreen(owner, &mut origin) == 0 {
        return;
    }
    let dpi = GetDpiForWindow(owner).max(96) as i32;
    let (width, height) = (px(WIDTH, dpi), px(HEIGHT, dpi));
    SetWindowPos(
        data.scrim,
        h,
        origin.x,
        origin.y,
        bounds.right,
        bounds.bottom,
        SWP_NOACTIVATE | SWP_SHOWWINDOW,
    );
    SetWindowPos(
        h,
        null_mut(),
        origin.x + (bounds.right - width) / 2,
        origin.y + (bounds.bottom - height) / 2,
        width,
        height,
        SWP_NOACTIVATE | SWP_NOZORDER,
    );
    crate::native::corners::position(h, data.frame.get());
}

unsafe fn update_frame(h: HWND, data: &Dialog) {
    let old = data.frame.replace(null_mut());
    if !old.is_null() {
        DestroyWindow(old);
    }
    let p = paint::pal();
    let dpi = GetDpiForWindow(h).max(96) as i32;
    let frame = crate::native::corners::attach(h, dpi, p.base, p.line);
    data.frame.set(frame);
    if !frame.is_null() && IsWindowVisible(h) != 0 {
        ShowWindow(frame, SW_SHOWNOACTIVATE);
    }
}

pub(super) unsafe fn refresh_theme() {
    let h = ACTIVE.get();
    if h.is_null() {
        return;
    }
    let data = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Dialog;
    if let Some(data) = data.as_ref() {
        update_frame(h, data);
        RedrawWindow(h, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
    }
}

unsafe fn layout(h: HWND, data: &Dialog) {
    let dpi = GetDpiForWindow(h).max(96) as i32;
    let u = |n| px(n, dpi);
    let font = paint::font(14, 400, dpi);
    let mut line_height = u(18);
    if !font.is_null() {
        let dc = GetDC(h);
        if !dc.is_null() {
            let old = SelectObject(dc, font);
            let mut metrics = TEXTMETRICW::default();
            if GetTextMetricsW(dc, &mut metrics) != 0 {
                line_height = metrics.tmHeight;
            }
            SelectObject(dc, old);
            ReleaseDC(h, dc);
        }
        for &(id, ..) in CONTROLS {
            SendMessageW(GetDlgItem(h, id as i32), WM_SETFONT, font as usize, 0);
        }
        let old = data.font.replace(font);
        if !old.is_null() {
            DeleteObject(old);
        }
    }
    for (id, x, y, width, height) in [
        (ADD_TITLE, 24, 21, 458, 38),
        (ADD_CLOSE, 506, 23, 30, 30),
        (ADD_DESC, 24, 61, 512, 24),
        (PATH_LABEL, 24, 92, 415, 22),
        (BROWSE, 447, 116, 89, BOX_HEIGHT),
        (PATH_HELP, 24, 153, 512, 19),
        (NAME_LABEL, 24, 181, 512, 22),
        (NAME_HELP, 24, 244, 512, 19),
        (ADD_HINT, 24, 267, 512, 25),
        (ABORT_APP, 345, 305, 83, 34),
        (COMMIT_APP, 438, 305, 98, 34),
    ] {
        MoveWindow(GetDlgItem(h, id as i32), u(x), u(y), u(width), u(height), 0);
    }
    for id in [PATH, APP_NAME] {
        let r = field(id);
        let y = u(r.top) + (u(r.bottom) - u(r.top) - line_height) / 2;
        // A single-line EDIT ignores EM_SETRECT. Center its native text area
        // inside the painted field using the selected font's actual metrics.
        MoveWindow(
            GetDlgItem(h, id as i32),
            u(r.left + 10),
            y,
            u(r.right - 10) - u(r.left + 10),
            line_height,
            0,
        );
    }
    update_frame(h, data);
    RedrawWindow(h, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
}

unsafe fn pick(owner: HWND) -> Option<AppEntry> {
    let mut buf = vec![0u16; 32768];
    let filter: Vec<u16> = tr!(
        "Приложения (*.exe; *.lnk)\0*.exe;*.lnk\0\0",
        "Applications (*.exe; *.lnk)\0*.exe;*.lnk\0\0"
    )
    .encode_utf16()
    .collect();
    let title = w(localize(TITLE_TEXT));
    let mut of: OPENFILENAMEW = std::mem::zeroed();
    of.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    of.hwndOwner = owner;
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
        let code = CommDlgExtendedError();
        if code != 0 {
            error(
                owner,
                &trf!(
                    "Не удалось открыть диалог выбора файла (0x{code:X}).",
                    "Could not open the file picker (0x{code:X})."
                ),
            );
        }
        return None;
    }
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    let path = PathBuf::from(std::ffi::OsString::from_wide(&buf[..end]));
    if !launch::local_app(&path) {
        error(
            owner,
            tr!(
                "Выберите локальный файл EXE или LNK.",
                "Choose a local EXE or LNK file."
            ),
        );
        return None;
    }
    let name = path.file_stem()?.to_string_lossy().into_owned();
    Some(AppEntry { name, path })
}

unsafe extern "system" fn dialog_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    if msg == WM_INITDIALOG {
        SetWindowLongPtrW(h, GWLP_USERDATA, lp);
        let data = &*(lp as *const Dialog);
        SetWindowTextW(h, w(localize(TITLE_TEXT)).as_ptr());
        for &(id, class, title, style) in CONTROLS {
            let child = CreateWindowExW(
                0,
                w(class).as_ptr(),
                w(localize(title)).as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                0,
                0,
                1,
                1,
                h,
                id as HMENU,
                GetModuleHandleW(null()),
                null(),
            );
            if child.is_null() {
                EndDialog(h, -1);
                return 1;
            }
            if class == "BUTTON" {
                attach_button_hover(child);
            }
        }
        SendDlgItemMessageW(h, PATH as i32, EM_SETLIMITTEXT, 32766, 0);
        SendDlgItemMessageW(h, APP_NAME as i32, EM_SETLIMITTEXT, MAX_LABEL_CHARS * 2, 0);
        SendMessageW(h, DM_SETDEFID, COMMIT_APP, 0);
        ACTIVE.set(h);
        place(GetWindow(h, GW_OWNER));
        layout(h, data);
        SetFocus(GetDlgItem(h, PATH as i32));
        return 0;
    }

    match msg {
        WM_DPICHANGED => {
            let data = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Dialog;
            if let Some(data) = data.as_ref() {
                layout(h, data);
            }
        }
        WM_DRAWITEM => return paint::draw_item(lp),
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => return colors(h, msg, wp, lp),
        WM_ERASEBKGND => return 1,
        WM_SHOWWINDOW | WM_PAINT => {
            let data = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Dialog;
            if let Some(data) = data.as_ref() {
                if msg == WM_PAINT {
                    paint::paint_add_app(h, data.frame.get());
                } else {
                    let frame = data.frame.get();
                    if !frame.is_null() {
                        ShowWindow(frame, if wp == 0 { SW_HIDE } else { SW_SHOWNOACTIVATE });
                    }
                }
            }
        }
        WM_LBUTTONDOWN => {
            let point = POINT {
                x: lp as i16 as i32,
                y: (lp >> 16) as i16 as i32,
            };
            let dpi = GetDpiForWindow(h).max(96) as i32;
            for id in [PATH, APP_NAME] {
                let r = field(id);
                let field = RECT {
                    left: px(r.left, dpi),
                    top: px(r.top, dpi),
                    right: px(r.right, dpi),
                    bottom: px(r.bottom, dpi),
                };
                if PtInRect(&field, point) != 0 {
                    SetFocus(GetDlgItem(h, id as i32));
                    break;
                }
            }
        }
        WM_CLOSE => {
            EndDialog(h, IDCANCEL as isize);
        }
        WM_COMMAND => {
            let id = wp & 0xffff;
            match id {
                PATH | APP_NAME => {
                    if (wp >> 16) as u32 == EN_CHANGE {
                        let (help, message) = if id == PATH {
                            (PATH_HELP, localize(PATH_FORMATS))
                        } else {
                            (NAME_HELP, "")
                        };
                        SetDlgItemTextW(h, help as i32, w(message).as_ptr());
                    } else if matches!((wp >> 16) as u32, EN_SETFOCUS | EN_KILLFOCUS) {
                        InvalidateRect(h, null(), 0);
                    }
                }
                BROWSE => {
                    if let Some(entry) = pick(h) {
                        SetDlgItemTextW(h, PATH as i32, w(&entry.path.to_string_lossy()).as_ptr());
                        SetDlgItemTextW(h, APP_NAME as i32, w(&entry.name).as_ptr());
                        SetFocus(GetDlgItem(h, APP_NAME as i32));
                        SendDlgItemMessageW(h, APP_NAME as i32, EM_SETSEL, 0, -1);
                    }
                }
                COMMIT_APP => {
                    let name = text(GetDlgItem(h, APP_NAME as i32));
                    let name = name.trim();
                    let path = PathBuf::from(text(GetDlgItem(h, PATH as i32)).trim());
                    let invalid = if !launch::local_app(&path) {
                        Some((
                            PATH,
                            tr!(
                                "Выберите локальный абсолютный путь к EXE или LNK.",
                                "Choose an absolute local path to an EXE or LNK file."
                            ),
                        ))
                    } else if name.is_empty()
                        || name.chars().count() > MAX_LABEL_CHARS
                        || name.chars().any(char::is_control)
                    {
                        Some((
                            APP_NAME,
                            tr!(
                                "Укажите название приложения длиной от 1 до 160 символов.",
                                "Enter an application name between 1 and 160 characters."
                            ),
                        ))
                    } else {
                        None
                    };
                    if let Some((id, message)) = invalid {
                        let help = if id == PATH { PATH_HELP } else { NAME_HELP };
                        SetDlgItemTextW(h, help as i32, w(message).as_ptr());
                        SetFocus(GetDlgItem(h, id as i32));
                    } else {
                        let data = &*(GetWindowLongPtrW(h, GWLP_USERDATA) as *const Dialog);
                        data.result.replace(Some(AppEntry {
                            name: name.into(),
                            path,
                        }));
                        EndDialog(h, IDOK as isize);
                    }
                }
                ABORT_APP | ADD_CLOSE => {
                    EndDialog(h, IDCANCEL as isize);
                }
                _ => return 0,
            }
        }
        WM_NCDESTROY => {
            ACTIVE.set(null_mut());
            return 0;
        }
        _ => return 0,
    }
    1
}

unsafe extern "system" fn scrim_proc(
    h: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    _: usize,
) -> isize {
    match msg {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            paint::fill(dc, ps.rcPaint, 0);
            EndPaint(h, &ps);
            return 0;
        }
        WM_NCDESTROY => {
            RemoveWindowSubclass(h, Some(scrim_proc), id);
        }
        _ => {}
    }
    DefSubclassProc(h, msg, wp, lp)
}

pub(super) unsafe fn show(owner: HWND) -> Option<AppEntry> {
    let inst = GetModuleHandleW(null());
    let scrim = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
        w("STATIC").as_ptr(),
        null(),
        WS_POPUP | WS_DISABLED,
        0,
        0,
        1,
        1,
        owner,
        null_mut(),
        inst,
        null(),
    );
    if scrim.is_null()
        || SetWindowSubclass(scrim, Some(scrim_proc), 1, 0) == 0
        || SetLayeredWindowAttributes(scrim, 0, 142, LWA_ALPHA) == 0
    {
        if !scrim.is_null() {
            DestroyWindow(scrim);
        }
        error(
            owner,
            tr!(
                "Не удалось открыть окно добавления приложения.",
                "Could not open the Add application window."
            ),
        );
        return None;
    }

    let template = Template {
        header: DLGTEMPLATE {
            style: WS_POPUP | WS_CLIPCHILDREN,
            dwExtendedStyle: WS_EX_TOOLWINDOW | WS_EX_CONTROLPARENT,
            cdit: 0,
            x: 0,
            y: 0,
            cx: 1,
            cy: 1,
        },
        menu: 0,
        class: 0,
        title: 0,
    };
    let data = Dialog {
        scrim,
        frame: Cell::new(null_mut()),
        font: Cell::new(null_mut()),
        result: RefCell::new(None),
    };
    let result = DialogBoxIndirectParamW(
        inst,
        &template.header,
        owner,
        Some(dialog_proc),
        (&data as *const Dialog) as LPARAM,
    );
    DestroyWindow(scrim);
    let font = data.font.get();
    if !font.is_null() {
        DeleteObject(font);
    }
    if result == -1 {
        error(
            owner,
            tr!(
                "Не удалось открыть окно добавления приложения.",
                "Could not open the Add application window."
            ),
        );
    }
    data.result.into_inner()
}
