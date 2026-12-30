//! Native identity/geometry/order evidence; never a new semantic UIA proof.
use super::*;

const LIMIT: usize = 256;

#[derive(Debug, PartialEq, Eq)]
struct Child {
    hwnd: isize,
    pid: u32,
    thread: u32,
    parent: isize,
    previous: isize,
    next: isize,
    bounds: Rect,
    visible: bool,
    style: u32,
    exstyle: u32,
    class: String,
    dpi: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Snapshot(Vec<Child>);
// An unordered metadata snapshot is deliberately a distinct type: it can
// permit a bounded settle but must never publish an order receipt.
pub(super) struct Metadata(Snapshot);

impl Snapshot {
    fn lookup(&self, hwnd: isize) -> Option<&Child> {
        self.0
            .binary_search_by_key(&hwnd, |c| c.hwnd)
            .ok()
            .map(|i| &self.0[i])
    }
    pub(super) fn contains_native_child(&self, hwnd: isize, pid: u32, tid: u32) -> bool {
        self.lookup(hwnd)
            .is_some_and(|c| c.pid == pid && c.thread == tid && c.style & WS_CHILD != 0)
    }
    fn outside_neighbor(&self, c: &Child, source: u32, prev: bool) -> Option<isize> {
        let next = |node: &Child| if prev { node.previous } else { node.next };
        let mut h = next(c);
        for _ in 0..=self.0.len() {
            if h == 0 {
                return Some(0);
            }
            if h == c.hwnd {
                return None;
            }
            let n = self.lookup(h)?;
            if n.parent != c.parent {
                return None;
            }
            if n.pid != source {
                return Some(h);
            }
            h = next(n);
        }
        None
    }
    // Per-stamp reciprocal native links can be individually true but not
    // form one atomic projection when disjoint source siblings move during
    // enumeration. Check the non-source neighbor's reverse projection too.
    fn reciprocal_outside_neighbor(&self, c: &Child, source: u32, prev: bool) -> Option<isize> {
        let h = self.outside_neighbor(c, source, prev)?;
        if h == 0 {
            return Some(0);
        }
        let neighbor = self.lookup(h)?;
        (self.outside_neighbor(neighbor, source, !prev)? == c.hwnd).then_some(h)
    }
    pub(super) fn source_summary(&self, source: u32) -> Vec<(isize, u32, Rect, bool)> {
        self.0
            .iter()
            .filter(|c| c.pid == source)
            .take(16)
            .map(|c| (c.hwnd, c.thread, c.bounds, c.visible))
            .collect()
    }
    /// Only metadata equality plus a live disjoint source witness. This
    /// is insufficient to authorize intent until reciprocal order is settled.
    pub(super) fn compatible_metadata(
        &self,
        now: &Metadata,
        source: u32,
        tid: u32,
        protected: Rect,
    ) -> Result<(), &'static str> {
        self.same_metadata(&now.0, source, tid, protected)
    }
    /// Metadata only for a bounded visual focus hold. It is not a native
    /// order receipt and cannot by itself authorize a gesture.
    pub(super) fn same_visual_metadata(&self, now: &Metadata) -> bool {
        self.compare_metadata(&now.0).is_ok()
    }
    fn compare_metadata(&self, now: &Self) -> Result<(), &'static str> {
        if self.0.len() != now.0.len() {
            return Err("child-count");
        }
        for (a, b) in self.0.iter().zip(&now.0) {
            if a.hwnd != b.hwnd
                || a.pid != b.pid
                || a.thread != b.thread
                || a.parent != b.parent
                || a.bounds != b.bounds
                || a.visible != b.visible
                || a.style != b.style
                || a.exstyle != b.exstyle
                || a.class != b.class
                || a.dpi != b.dpi
            {
                return Err("native-change");
            }
        }
        Ok(())
    }
    fn same_metadata(
        &self,
        now: &Self,
        source: u32,
        tid: u32,
        protected: Rect,
    ) -> Result<(), &'static str> {
        self.compare_metadata(now)?;
        let mut witnessed = false;
        for a in &self.0 {
            if a.pid == source {
                if a.visible && (!a.bounds.valid() || a.bounds.intersects(protected)) {
                    return Err("source-overlap");
                }
                witnessed |= a.visible && a.thread == tid && a.style & WS_CHILD != 0;
            }
        }
        if witnessed {
            Ok(())
        } else {
            Err("no-source-child")
        }
    }
    /// Siblings owned by the emitting process may have raised themselves.
    /// No identity, geometry, visibility, style, or other sibling order can change.
    pub(super) fn compatible_foreign_order(
        &self,
        now: &Self,
        source: u32,
        tid: u32,
        protected: Rect,
    ) -> Result<(), &'static str> {
        self.same_metadata(now, source, tid, protected)?;
        let mut current_torn = false;
        let mut other_order = false;
        for (a, b) in self.0.iter().zip(&now.0) {
            if a.pid != source {
                // The first adjacent HWND may be unchanged while an
                // intermediate source sibling moved. Compare the entire
                // normalized projection, distinguishing old invalid evidence
                // from an incoherent newly captured order.
                for prev in [true, false] {
                    let before = self
                        .reciprocal_outside_neighbor(a, source, prev)
                        .ok_or("prior-sibling-chain")?;
                    match now.reciprocal_outside_neighbor(b, source, prev) {
                        Some(after) => other_order |= before != after,
                        None => current_torn = true,
                    }
                }
            }
        }
        // Never allow an early torn current link to hide corrupt prior
        // evidence or a readable non-source order change elsewhere.
        if other_order {
            Err("other-order")
        } else if current_torn {
            Err("current-sibling-chain")
        } else {
            Ok(())
        }
    }
}

pub(super) fn parent_reorder(event: u32, object: i32, child: i32, hwnd: HWND, shell: HWND) -> bool {
    !shell.is_null()
        && hwnd == shell
        && event == EVENT_OBJECT_REORDER
        && object == OBJID_WINDOW
        && child == 0
}

struct Scan {
    shell: HWND,
    badge: HWND,
    count: usize,
    verify_order: bool,
    failed: Option<&'static str>,
    children: Vec<Child>,
}

unsafe fn child_stamp(hwnd: HWND, scan: &Scan) -> Result<Child, &'static str> {
    let parent = GetAncestor(hwnd, GA_PARENT);
    let previous = GetWindow(hwnd, GW_HWNDPREV);
    let next = GetWindow(hwnd, GW_HWNDNEXT);
    let mut pid = 0;
    let thread = GetWindowThreadProcessId(hwnd, &mut pid);
    let mut bounds = RECT::default();
    let mut class = [0u16; 96];
    let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
    let dpi = GetDpiForWindow(hwnd);
    if parent.is_null()
        || GetAncestor(hwnd, GA_ROOT) != scan.shell
        || GetParent(hwnd) != parent
        || pid == 0
        || thread == 0
        || len <= 0
        || len as usize >= class.len() - 1
        || GetWindowRect(hwnd, &mut bounds) == 0
        || dpi == 0
    {
        return Err("native-identity");
    }
    if scan.verify_order
        && ((!previous.is_null()
            && (GetAncestor(previous, GA_PARENT) != parent
                || GetWindow(previous, GW_HWNDNEXT) != hwnd))
            || (!next.is_null()
                && (GetAncestor(next, GA_PARENT) != parent
                    || GetWindow(next, GW_HWNDPREV) != hwnd)))
    {
        return Err("native-order-race");
    }
    let mut exstyle = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    if hwnd == scan.badge {
        // Only the exact own child may toggle this verified pass-through bit.
        exstyle &= !WS_EX_TRANSPARENT;
    }
    Ok(Child {
        hwnd: hwnd as isize,
        pid,
        thread,
        parent: parent as isize,
        previous: previous as isize,
        next: next as isize,
        bounds: crate::placement::r(bounds),
        visible: IsWindowVisible(hwnd) != 0,
        style: GetWindowLongPtrW(hwnd, GWL_STYLE) as u32,
        exstyle,
        class: String::from_utf16(&class[..len as usize]).map_err(|_| "native-class")?,
        dpi,
    })
}

unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> windows_sys::core::BOOL {
    let scan = &mut *(data as *mut Scan);
    scan.count += 1;
    if scan.count > LIMIT || IsWindow(hwnd) == 0 {
        scan.failed = Some("native-limit-or-missing");
        return 0;
    }
    let stamp = match child_stamp(hwnd, scan) {
        Ok(stamp) => stamp,
        Err(reason) => {
            scan.failed = Some(reason);
            return 0;
        }
    };
    scan.children.push(stamp);
    1
}

pub(super) unsafe fn capture(shell: HWND, badge: HWND) -> Option<Snapshot> {
    capture_once(shell, badge, true).ok()
}

/// The sibling list is not atomic. Retry only a reciprocal-link race, at
/// most twice within a tiny synchronous budget; all other failures fail closed.
pub(super) unsafe fn capture_reorder(shell: HWND, badge: HWND) -> Result<Snapshot, &'static str> {
    let started = std::time::Instant::now();
    for _ in 0..2 {
        match capture_once(shell, badge, true) {
            Err("native-order-race") if started.elapsed() < std::time::Duration::from_millis(2) => {
                continue
            }
            other => return other,
        }
    }
    capture_once(shell, badge, true)
}

pub(super) unsafe fn capture_metadata(shell: HWND, badge: HWND) -> Result<Metadata, &'static str> {
    capture_once(shell, badge, false).map(Metadata)
}

unsafe fn capture_once(
    shell: HWND,
    badge: HWND,
    verify_order: bool,
) -> Result<Snapshot, &'static str> {
    if shell.is_null() || IsWindow(shell) == 0 || !badge_child::local(badge) {
        return Err("native-shell-or-badge");
    }
    let mut scan = Scan {
        shell,
        badge,
        count: 0,
        verify_order,
        failed: None,
        children: Vec::new(),
    };
    EnumChildWindows(shell, Some(visit), (&mut scan as *mut Scan) as LPARAM);
    if let Some(reason) = scan.failed {
        return Err(reason);
    }
    if IsWindow(shell) == 0
        || !scan
            .children
            .iter()
            .any(|c| c.hwnd == badge as isize && c.visible)
    {
        return Err("native-shell-or-badge");
    }
    // Enumeration traversal order is not our order proof. Compare the actual
    // sibling handles and reciprocal links recorded for each child, including visibility changes.
    scan.children.sort_unstable_by_key(|child| child.hwnd);
    if scan
        .children
        .windows(2)
        .any(|pair| pair[0].hwnd == pair[1].hwnd)
    {
        return Err("native-duplicate-child");
    }
    Ok(Snapshot(scan.children))
}

pub(super) unsafe fn badge_hits(badge: HWND, (x, y, width, height): Slot) -> bool {
    [width / 4, width / 2, width * 3 / 4].into_iter().all(|dx| {
        [height / 4, height / 2, height * 3 / 4]
            .into_iter()
            .all(|dy| {
                WindowFromPoint(POINT {
                    x: x + dx,
                    y: y + dy,
                }) == badge
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_native_parent_self_reorder_qualifies() {
        let shell = 1usize as HWND;
        assert!(parent_reorder(
            EVENT_OBJECT_REORDER,
            OBJID_WINDOW,
            0,
            shell,
            shell
        ));
        assert!(!parent_reorder(
            EVENT_OBJECT_REORDER,
            OBJID_CLIENT,
            0,
            shell,
            shell
        ));
        assert!(!parent_reorder(
            EVENT_OBJECT_REORDER,
            OBJID_WINDOW,
            1,
            shell,
            shell
        ));
        assert!(!parent_reorder(
            EVENT_OBJECT_LOCATIONCHANGE,
            OBJID_WINDOW,
            0,
            shell,
            shell
        ));
        assert!(!parent_reorder(
            EVENT_OBJECT_REORDER,
            OBJID_WINDOW,
            0,
            2usize as HWND,
            shell
        ));
    }

    fn child() -> Child {
        Child {
            hwnd: 2,
            pid: 3,
            thread: 4,
            parent: 1,
            previous: 0,
            next: 5,
            bounds: Rect {
                left: 10,
                top: 20,
                right: 50,
                bottom: 60,
            },
            visible: true,
            style: WS_CHILD | WS_VISIBLE,
            exstyle: WS_EX_LAYERED,
            class: "Fixture".into(),
            dpi: 96,
        }
    }

    #[test]
    fn context_focus_target_requires_exact_native_child_identity() {
        let c = child();
        let snapshot = Snapshot(vec![c]);
        assert!(snapshot.contains_native_child(2, 3, 4));
        assert!(!snapshot.contains_native_child(5, 3, 4));
        assert!(!snapshot.contains_native_child(2, 5, 4));
        assert!(!snapshot.contains_native_child(2, 3, 5));
        let mut no_child = child();
        no_child.style &= !WS_CHILD;
        assert!(!Snapshot(vec![no_child]).contains_native_child(2, 3, 4));
    }

    // Actual structural comparison, not a time/cadence simulation. IDs 10
    // and 12 are the source's windows; the other two must keep mutual order.
    fn ordered(ids: &[isize]) -> Snapshot {
        let mut v = vec![];
        for (i, &id) in ids.iter().enumerate() {
            let mut c = child();
            c.hwnd = id;
            c.pid = if id == 10 || id == 12 { 75 } else { 41 };
            c.thread = if c.pid == 75 { 85 } else { 90 };
            c.style |= WS_CHILD;
            c.previous = i.checked_sub(1).map_or(0, |j| ids[j]);
            c.next = ids.get(i + 1).copied().unwrap_or(0);
            v.push(c);
        }
        v.sort_unstable_by_key(|c| c.hwnd);
        Snapshot(v)
    }
    #[test]
    fn only_a_verified_disjoint_source_may_reorder_its_own_siblings() {
        let a = ordered(&[10, 11, 12, 13]);
        let b = ordered(&[12, 10, 11, 13]);
        let area = Rect {
            left: 100,
            top: 20,
            right: 140,
            bottom: 60,
        };
        assert_eq!(a.compatible_foreign_order(&b, 75, 85, area), Ok(()));
        assert_eq!(
            a.compatible_foreign_order(&b, 75, 86, area),
            Err("no-source-child")
        );
        assert!(a.compatible_foreign_order(&b, 55, 85, area).is_err());
        assert_eq!(
            a.compatible_foreign_order(&ordered(&[12, 13, 10, 11]), 75, 85, area),
            Err("other-order")
        );
        assert_eq!(
            a.compatible_foreign_order(&b, 75, 85, child().bounds),
            Err("source-overlap")
        );
        assert!(a
            .compatible_foreign_order(&ordered(&[12, 10, 11]), 75, 85, area)
            .is_err());
        let mut b = ordered(&[12, 10, 11, 13]);
        b.0[0].visible = false;
        assert!(a.compatible_foreign_order(&b, 75, 85, area).is_err());
        let mut b = ordered(&[12, 10, 11, 13]);
        b.0[0].dpi = 120;
        assert!(a.compatible_foreign_order(&b, 75, 85, area).is_err());
    }

    #[test]
    fn visual_focus_metadata_cannot_substitute_order_or_changed_geometry() {
        let before = ordered(&[10, 11, 12, 13]);
        let mut altered = ordered(&[12, 13, 10, 11]);
        assert!(before.same_visual_metadata(&Metadata(ordered(&[12, 13, 10, 11]))));
        altered.0[0].bounds.right += 1;
        assert!(!before.same_visual_metadata(&Metadata(altered)));
    }
    #[test]
    fn unordered_metadata_permits_only_a_known_disjoint_unchanged_source() {
        let before = ordered(&[10, 11, 12, 13]);
        let changed_order = ordered(&[12, 13, 10, 11]);
        let area = Rect {
            left: 100,
            top: 20,
            right: 140,
            bottom: 60,
        };
        assert_eq!(
            before.compatible_foreign_order(&changed_order, 75, 85, area),
            Err("other-order")
        );
        assert!(before
            .compatible_metadata(&Metadata(changed_order), 75, 85, area)
            .is_ok());
        let mut changed = ordered(&[12, 10, 11, 13]);
        changed.0[0].bounds.right += 1;
        assert_eq!(
            before.compatible_metadata(&Metadata(changed), 75, 85, area),
            Err("native-change")
        );
        assert_eq!(
            before.compatible_metadata(&Metadata(ordered(&[12, 10, 11, 13])), 75, 86, area),
            Err("no-source-child")
        );
        assert_eq!(
            before.compatible_metadata(
                &Metadata(ordered(&[12, 10, 11, 13])),
                75,
                85,
                child().bounds
            ),
            Err("source-overlap")
        );
    }

    #[test]
    fn only_a_current_incoherent_projected_chain_can_settle() {
        let prior = ordered(&[10, 11, 12, 13]);
        let area = Rect {
            left: 100,
            top: 20,
            right: 140,
            bottom: 60,
        };
        let mut current = ordered(&[10, 11, 12, 13]);
        // Non-source 11's direct next HWND is still 12. The intermediate
        // source sibling chain loops, so equal raw adjacency isn't a receipt.
        current.0.iter_mut().find(|c| c.hwnd == 12).unwrap().next = 12;
        assert_eq!(
            prior.compatible_foreign_order(&current, 75, 85, area),
            Err("current-sibling-chain")
        );
        assert!(prior
            .compatible_metadata(&Metadata(current), 75, 85, area)
            .is_ok());
        let mut broken_prior = ordered(&[10, 11, 12, 13]);
        broken_prior
            .0
            .iter_mut()
            .find(|c| c.hwnd == 12)
            .unwrap()
            .next = 12;
        assert_eq!(
            broken_prior.compatible_foreign_order(&prior, 75, 85, area),
            Err("prior-sibling-chain")
        );
        let mut malformed_current = ordered(&[10, 11, 12, 13, 14]);
        // A plausible existing peer with a wrong reverse projection is a
        // torn snapshot, not evidence that a non-source sibling really moved.
        malformed_current
            .0
            .iter_mut()
            .find(|c| c.hwnd == 13)
            .unwrap()
            .previous = 14;
        assert_eq!(
            ordered(&[10, 11, 12, 13, 14]).compatible_foreign_order(
                &malformed_current,
                75,
                85,
                area
            ),
            Err("current-sibling-chain")
        );
        assert_eq!(
            prior.compatible_foreign_order(&ordered(&[12, 13, 10, 11]), 75, 85, area),
            Err("other-order")
        );
    }

    #[test]
    fn invalid_prior_or_real_other_order_has_priority_over_torn_current_link() {
        let area = Rect {
            left: 100,
            top: 20,
            right: 140,
            bottom: 60,
        };
        let before = ordered(&[10, 11, 12, 13, 14, 15]);
        let mut torn_current = ordered(&[10, 11, 12, 13, 14, 15]);
        torn_current
            .0
            .iter_mut()
            .find(|c| c.hwnd == 12)
            .unwrap()
            .next = 12;
        let mut broken_prior = ordered(&[10, 11, 12, 13, 14, 15]);
        broken_prior
            .0
            .iter_mut()
            .find(|c| c.hwnd == 15)
            .unwrap()
            .previous = 15;
        assert_eq!(
            broken_prior.compatible_foreign_order(&torn_current, 75, 85, area),
            Err("prior-sibling-chain")
        );
        let mut mixed = ordered(&[10, 11, 12, 13, 15, 14]);
        mixed.0.iter_mut().find(|c| c.hwnd == 12).unwrap().next = 12;
        assert_eq!(
            before.compatible_foreign_order(&mixed, 75, 85, area),
            Err("other-order")
        );
        assert_eq!(
            before.compatible_foreign_order(&torn_current, 75, 85, area),
            Err("current-sibling-chain")
        );
    }

    #[test]
    fn every_native_identity_order_and_geometry_change_is_distinct() {
        let base = Snapshot(vec![child()]);
        assert_eq!(base, Snapshot(vec![child()]));
        let mut next = child();
        next.next = 6;
        assert_ne!(base, Snapshot(vec![next]));
        let mut next = child();
        next.bounds.right += 1;
        assert_ne!(base, Snapshot(vec![next]));
        let mut next = child();
        next.pid += 1;
        assert_ne!(base, Snapshot(vec![next]));
        let mut next = child();
        next.parent += 1;
        assert_ne!(base, Snapshot(vec![next]));
        let mut next = child();
        next.visible = false;
        assert_ne!(base, Snapshot(vec![next]));
        assert_ne!(base, Snapshot(Vec::new()));
    }
}
