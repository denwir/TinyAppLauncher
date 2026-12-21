use applauncher::{
    verified_slot, verified_slot_near_tray, verified_widget_slot, Rect, WidgetPlacement,
};

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
    Rect {
        left,
        top,
        right,
        bottom,
    }
}

#[test]
fn positions_choose_the_requested_edge_of_the_taskbar_gap() {
    let panel = rect(-600, 100, 400, 148);
    let group = rect(-100, 100, 80, 148);
    let tray = rect(300, 100, 400, 148);
    let start_and_search = rect(-600, 100, -500, 148);
    for (placement, expected_x) in [
        (WidgetPlacement::Left, -494),
        (WidgetPlacement::Right, 262),
        (WidgetPlacement::BeforeIcons, -138),
        (WidgetPlacement::NextToIcons, 86),
    ] {
        assert_eq!(
            verified_widget_slot(panel, group, tray, &[start_and_search], 32, 6, placement),
            Some(rect(expected_x, 108, expected_x + 32, 140))
        );
    }
}

#[test]
fn alternate_slots_stay_on_the_requested_side_and_clear_other_widgets() {
    let panel = rect(0, 100, 1000, 148);
    let group = rect(420, 100, 560, 148);
    let tray = rect(900, 100, 1000, 148);
    let overlay = rect(859, 105, 897, 143);
    assert_eq!(
        verified_widget_slot(
            panel,
            group,
            tray,
            &[overlay],
            32,
            6,
            WidgetPlacement::Right
        ),
        Some(rect(821, 108, 853, 140))
    );
    let full_right = rect(560, 105, 900, 143);
    for placement in [WidgetPlacement::Right, WidgetPlacement::NextToIcons] {
        assert_eq!(
            verified_widget_slot(panel, group, tray, &[full_right], 32, 6, placement),
            None
        );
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
fn larger_square_checks_its_added_width_and_height() {
    let panel = rect(0, 100, 1000, 148);
    let group = rect(390, 100, 510, 148);
    let tray = rect(850, 100, 1000, 148);
    let placement = WidgetPlacement::NextToIcons;
    let find = |occupied: &[Rect], size| {
        verified_widget_slot(panel, group, tray, occupied, size, 6, placement)
    };

    assert_eq!(find(&[], 40), Some(rect(516, 104, 556, 144)));
    let overlap = rect(556, 104, 557, 105);
    assert_eq!(find(&[overlap], 40), Some(rect(563, 104, 603, 144)));
    assert_eq!(find(&[overlap], 34), Some(rect(516, 107, 550, 141)));

    let border = rect(0, 0, 1000, 109);
    assert_eq!(find(&[border], 40), None);
    assert_eq!(find(&[border], 34), Some(rect(516, 109, 550, 143)));
}

#[test]
fn taskbar_slot_can_fit_below_a_maximized_windows_input_border() {
    let panel = rect(0, 1392, 3440, 1440);
    let group = rect(1280, 1392, 2160, 1440);
    let tray = rect(3092, 1392, 3440, 1440);
    let border = rect(-8, -8, 3448, 1400);
    let position = WidgetPlacement::BeforeIcons;
    assert_eq!(
        verified_widget_slot(panel, group, tray, &[border], 34, 6, position),
        Some(rect(1240, 1400, 1274, 1434)),
    );
    assert_eq!(
        verified_widget_slot(
            panel,
            group,
            tray,
            &[rect(-8, -8, 3448, 1407)],
            34,
            6,
            position
        ),
        None,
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
