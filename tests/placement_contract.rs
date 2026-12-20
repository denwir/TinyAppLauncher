use applauncher::{verified_slot, verified_slot_near_tray, Rect};

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
    Rect {
        left,
        top,
        right,
        bottom,
    }
}

fn inside(child: &Rect, parent: &Rect) -> bool {
    child.left >= parent.left
        && child.right <= parent.right
        && child.top >= parent.top
        && child.bottom <= parent.bottom
}

fn separate(a: &Rect, b: &Rect) -> bool {
    a.right <= b.left || a.left >= b.right || a.bottom <= b.top || a.top >= b.bottom
}

#[test]
fn taskbar_slot_is_vertically_centered_with_clearance_on_both_sides() {
    let (panel, group, tray) = (
        rect(0, 100, 1_000, 148),
        rect(390, 100, 510, 148),
        rect(850, 100, 1_000, 148),
    );
    let slot = verified_slot(panel, group, tray, &[], 32, 8).expect("free slot");
    assert_eq!(
        (slot.left, slot.top, slot.right, slot.bottom),
        (518, 108, 550, 140)
    );
}

#[test]
fn one_pixel_intersection_cannot_be_ignored() {
    let (panel, group, tray) = (
        rect(0, 100, 1_000, 148),
        rect(390, 100, 510, 148),
        rect(850, 100, 1_000, 148),
    );
    let obstacle = rect(549, 139, 570, 148);
    let slot = verified_slot(panel, group, tray, &[obstacle], 32, 8)
        .expect("there is ample free space beyond the obstacle");
    assert!(separate(&slot, &obstacle));
    assert_ne!(
        (slot.left, slot.top, slot.right, slot.bottom),
        (518, 108, 550, 140),
        "the preferred slot overlaps the obstacle by one pixel"
    );
}

#[test]
fn physical_coordinates_on_a_negative_origin_do_not_jump_to_a_different_screen() {
    let (panel, group, tray) = (
        rect(-1_920, 980, 0, 1_040),
        rect(-1_400, 980, -850, 1_040),
        rect(-480, 980, 0, 1_040),
    );
    let slot = verified_slot(panel, group, tray, &[], 40, 10).expect("scaled free slot");
    assert!(inside(&slot, &panel));
    assert!(slot.left >= group.right + 10);
    assert!(slot.right <= tray.left - 10);
    assert_eq!((slot.right - slot.left, slot.bottom - slot.top), (40, 40));
}

#[test]
fn occupied_or_too_narrow_gap_does_not_create_a_click_target() {
    let panel = rect(0, 100, 1_000, 148);
    let group = rect(390, 100, 510, 148);
    let tray = rect(850, 100, 1_000, 148);
    assert!(verified_slot(panel, group, tray, &[rect(510, 100, 850, 148)], 32, 8).is_none());
    let close_tray = rect(557, 100, 1_000, 148);
    assert!(verified_slot(panel, group, close_tray, &[], 32, 8).is_none());
}

#[test]
fn malformed_or_conflicting_geometry_never_produces_a_slot() {
    let panel = rect(0, 100, 1_000, 148);
    let group = rect(390, 100, 510, 148);
    let tray = rect(850, 100, 1_000, 148);

    assert!(verified_slot(rect(1_000, 100, 0, 148), group, tray, &[], 32, 8).is_none());
    assert!(verified_slot(panel, rect(390, 99, 510, 148), tray, &[], 32, 8).is_none());
    assert!(verified_slot(panel, group, rect(500, 100, 1_000, 148), &[], 32, 8).is_none());
    assert!(verified_slot(panel, group, tray, &[rect(550, 101, 540, 142)], 32, 8).is_none());
    assert!(verified_slot(panel, group, tray, &[], 0, 8).is_none());
    assert!(verified_slot(panel, group, tray, &[], 32, -1).is_none());
}

#[test]
fn tray_adjacent_mode_avoids_existing_widget_in_older_initial_gap() {
    let (panel, group, tray) = (
        rect(0, 1392, 3440, 1440),
        rect(1280, 1392, 2170, 1440),
        rect(3092, 1392, 3440, 1440),
    );
    let existing_widget = rect(2176, 1392, 2295, 1440);
    let slot = verified_slot_near_tray(panel, group, tray, &[existing_widget], 34, 6)
        .expect("free slot beside tray, not over the existing widget");
    assert_eq!(slot, rect(3052, 1399, 3086, 1433));
    assert!(separate(&slot, &existing_widget));
}

#[test]
fn tray_adjacent_mode_retreats_left_for_a_one_pixel_obstacle_in_the_margin() {
    let (panel, group, tray) = (
        rect(0, 100, 1000, 148),
        rect(390, 100, 510, 148),
        rect(850, 100, 1000, 148),
    );
    let obstacle = rect(842, 139, 843, 140);
    let slot = verified_slot_near_tray(panel, group, tray, &[obstacle], 32, 8)
        .expect("room beside the obstruction");
    assert_eq!(slot, rect(802, 108, 834, 140));
    assert!(slot.right + 8 <= obstacle.left);
}

#[test]
fn tray_adjacent_mode_hides_when_every_slot_or_the_minimum_gap_is_obstructed() {
    let panel = rect(0, 100, 1000, 148);
    let group = rect(390, 100, 510, 148);
    let tray = rect(850, 100, 1000, 148);
    let occupied = rect(557, 100, 850, 148);
    assert!(verified_slot_near_tray(panel, group, tray, &[occupied], 32, 8).is_none());
    let close_tray = rect(557, 100, 1000, 148);
    assert!(verified_slot_near_tray(panel, group, close_tray, &[], 32, 8).is_none());
}

#[test]
fn tray_adjacent_mode_retains_dpi_scaled_size_and_negative_monitor_coordinates() {
    let (panel, group, tray) = (
        rect(-1920, 980, 0, 1040),
        rect(-1400, 980, -850, 1040),
        rect(-480, 980, 0, 1040),
    );
    let slot = verified_slot_near_tray(panel, group, tray, &[], 51, 9)
        .expect("150% DPI slot in physical screen coordinates");
    assert_eq!(slot, rect(-540, 984, -489, 1035));
    assert!(inside(&slot, &panel));
}
