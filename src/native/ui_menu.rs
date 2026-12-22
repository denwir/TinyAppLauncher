//! The editor menus use native menu tracking with the editor palette for their rows.
use super::{paint, *};

#[derive(Clone, Copy)]
pub(super) struct Item {
    pub id: usize,
    pub label: &'static str,
    pub glyph: &'static str,
    pub enabled: bool,
    pub checked: bool,
}

impl Item {
    pub(super) const fn new(id: usize, label: &'static str) -> Self {
        Self {
            id,
            label,
            glyph: "",
            enabled: true,
            checked: false,
        }
    }
}

struct Menu {
    handle: HMENU,
    items: Vec<Item>,
    dpi: i32,
    icons_only: bool,
}
thread_local! { static ACTIVE: RefCell<Option<Menu>> = const { RefCell::new(None) }; }

pub(super) unsafe fn track(owner: HWND, anchor: HWND, items: &[Item]) -> usize {
    track_menu(owner, anchor, items, false)
}

pub(super) unsafe fn track_icons(owner: HWND, anchor: HWND, items: &[Item]) -> usize {
    track_menu(owner, anchor, items, true)
}

unsafe fn track_menu(owner: HWND, anchor: HWND, items: &[Item], icons_only: bool) -> usize {
    let mut bounds = RECT::default();
    if GetWindowRect(anchor, &mut bounds) == 0 {
        return 0;
    }
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return 0;
    }
    let brush = CreateSolidBrush(paint::pal().card);
    let background = MENUINFO {
        cbSize: size_of::<MENUINFO>() as u32,
        fMask: MIM_BACKGROUND,
        hbrBack: brush,
        ..Default::default()
    };
    SetMenuInfo(menu, &background);
    let added = items.iter().enumerate().all(|(index, item)| {
        let mut label = w(item.label);
        let info = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_FTYPE | MIIM_ID | MIIM_STATE | MIIM_STRING,
            fType: MFT_OWNERDRAW
                | if icons_only && index != 0 && index.is_multiple_of(6) {
                    MFT_MENUBREAK
                } else {
                    0
                },
            fState: if item.enabled {
                MFS_ENABLED
            } else {
                MFS_DISABLED
            } | if item.checked {
                MFS_CHECKED
            } else {
                MFS_UNCHECKED
            },
            wID: item.id as u32,
            dwTypeData: label.as_mut_ptr(),
            ..Default::default()
        };
        InsertMenuItemW(menu, index as u32, 1, &info) != 0
    });
    let selected = if added {
        ACTIVE.replace(Some(Menu {
            handle: menu,
            items: items.to_vec(),
            dpi: GetDpiForWindow(anchor).max(96) as i32,
            icons_only,
        }));
        let command = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTALIGN | TPM_TOPALIGN,
            bounds.right,
            bounds.bottom,
            0,
            owner,
            null(),
        );
        ACTIVE.replace(None);
        command as usize
    } else {
        0
    };
    DestroyMenu(menu);
    if !brush.is_null() {
        DeleteObject(brush);
    }
    selected
}

pub(in super::super) unsafe fn measure(lp: isize) -> isize {
    let Some(measure) = (lp as *mut MEASUREITEMSTRUCT).as_mut() else {
        return 0;
    };
    if measure.CtlType != ODT_MENU {
        return 0;
    }
    ACTIVE.with_borrow(|active| {
        let Some(menu) = active else { return 0 };
        if !menu
            .items
            .iter()
            .any(|item| item.id == measure.itemID as usize)
        {
            return 0;
        }
        let (width, height) = if menu.icons_only { (44, 44) } else { (208, 32) };
        measure.itemWidth = ((width * menu.dpi + 48) / 96) as u32;
        measure.itemHeight = ((height * menu.dpi + 48) / 96) as u32;
        1
    })
}

pub(super) unsafe fn draw(draw: &DRAWITEMSTRUCT) -> isize {
    if draw.hDC.is_null() {
        return 0;
    }
    ACTIVE.with_borrow(|active| {
        let Some(menu) = active.as_ref().filter(|menu| menu.handle == draw.hwndItem) else {
            return 0;
        };
        let Some(item) = menu
            .items
            .iter()
            .find(|item| item.id == draw.itemID as usize)
        else {
            return 0;
        };
        let p = paint::pal();
        let r = draw.rcItem;
        let a = paint::Canvas {
            dc: draw.hDC,
            d: menu.dpi,
            r,
            p,
        };
        let selected = draw.itemState & ODS_SELECTED != 0;
        let color = if selected {
            p.selected_text
        } else if item.enabled {
            p.text
        } else {
            p.disabled
        };
        paint::fill(draw.hDC, r, if selected { p.active } else { p.card });
        let width = (r.right - r.left) * 96 / menu.dpi;
        let height = (r.bottom - r.top) * 96 / menu.dpi;
        if menu.icons_only {
            a.symbol(item.glyph, r, 20, color);
            if item.checked {
                a.symbol("\u{E73E}", a.rr(width - 17, 0, 15, 16), 10, color);
            }
            return 1;
        }
        let left = if item.glyph.is_empty() { 12 } else { 35 };
        if !item.glyph.is_empty() {
            a.symbol(item.glyph, a.rr(10, 0, 20, height), 16, color);
        }
        a.txt(
            item.label,
            left,
            0,
            width - left - 34,
            height,
            13,
            false,
            color,
            paint::ONE,
        );
        if item.checked {
            a.symbol("\u{E73E}", a.rr(width - 29, 0, 20, height), 14, color);
        }
        1
    })
}
