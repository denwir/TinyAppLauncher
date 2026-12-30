//! Visual compatibility only. A verified foreign native reorder is not a
//! semantic receipt: real profile dispatch still uses the hidden UIA worker.
use super::*;
use std::{
    io::Write,
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_millis(20);
const LIMIT: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, PartialEq, Eq)]
struct Scope {
    // Receipt generation does not advance until the full *native* order is confirmed.
    receipt: u64,
    generation: u64,
    frame: Frame,
    badge: isize,
    fg: isize,
    source: u32,
    thread: u32,
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Settle {
    scope: Scope,
    due: Instant,
    deadline: Instant,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Timing {
    Early,
    Ready,
    Expired,
}
impl Settle {
    fn new(scope: Scope, started: Instant, now: Instant) -> Option<Self> {
        let due = now + WAIT;
        let deadline = started + LIMIT;
        (due < deadline).then_some(Self {
            scope,
            due,
            deadline,
        })
    }
    fn timing(self, now: Instant) -> Timing {
        if now >= self.deadline {
            Timing::Expired
        } else if now < self.due {
            Timing::Early
        } else {
            Timing::Ready
        }
    }
    fn same_source(self, shell: HWND, source: u32, thread: u32, now: Instant) -> bool {
        self.timing(now) != Timing::Expired
            && self.scope.frame.geometry.shell == shell as isize
            && self.scope.source == source
            && self.scope.thread == thread
    }
    fn can_rearm(self, current: Option<Self>, now: Instant, epoch: u64, dirty: bool) -> bool {
        current == Some(self)
            && self.timing(now) == Timing::Ready
            && epoch == self.scope.generation
            && !dirty
    }
    fn live_rearm(self) -> bool {
        self.can_rearm(
            SETTLE.get(),
            Instant::now(),
            EPOCH.load(Ordering::Acquire),
            DIRTY_GEOMETRY.load(Ordering::Acquire),
        )
    }
}
thread_local! {
    static SETTLE: Cell<Option<Settle>>=const{Cell::new(None)};
    // Optional bounded, local diagnostic. Never overwrites an existing file.
    static TRACE: RefCell<Option<(std::fs::File,u32)>> = RefCell::new(
        std::env::var_os("TAL_EXTERNAL_REORDER_TRACE").map(PathBuf::from)
        .filter(|p| p.is_absolute()).and_then(|p| std::fs::OpenOptions::new().create_new(true).write(true).open(p).ok()).map(|f|(f,0)));
}
fn trace(msg: impl FnOnce() -> String) {
    TRACE.with(|trace| {
        if let Ok(mut writer) = trace.try_borrow_mut() {
            if let Some((file, lines)) = writer.as_mut().filter(|(_, n)| *n < 2048) {
                *lines += 1;
                let _ = writeln!(
                    file,
                    "{} {}",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis(),
                    msg()
                );
            }
        }
    });
}

pub(super) fn settling() -> bool {
    SETTLE.get().is_some()
}
pub(super) fn retains_picker() -> bool {
    SETTLE
        .get()
        .is_some_and(|s| s.timing(Instant::now()) != Timing::Expired)
}
pub(super) unsafe fn foreground_changed() -> bool {
    SETTLE
        .get()
        .is_some_and(|s| s.scope.fg != GetForegroundWindow() as isize)
}
pub(super) unsafe fn cancel() {
    if SETTLE.take().is_some() {
        KillTimer(MAIN.load(Ordering::Acquire) as HWND, EXTERNAL_SETTLE_TIMER);
        trace(|| "settle-cancel".into());
    }
}

pub(super) unsafe fn source_pid(thread: u32) -> Option<u32> {
    let h = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, thread);
    if h.is_null() {
        return None;
    }
    let pid = GetProcessIdOfThread(h);
    CloseHandle(h);
    (pid != 0 && pid != GetCurrentProcessId() && pid != SHELL_PID.get()).then_some(pid)
}
impl Scope {
    fn shell(self) -> HWND {
        self.frame.geometry.shell as HWND
    }
    unsafe fn live(self) -> bool {
        native_visual_live(
            self.generation,
            self.frame,
            self.badge as HWND,
            self.fg as HWND,
        )
    }
    unsafe fn final_live(self) -> bool {
        self.live()
            && native_layout::badge_hits(self.badge as HWND, self.frame.slot)
            && EPOCH.load(Ordering::Acquire) == self.generation
            && !DIRTY_GEOMETRY.load(Ordering::Acquire)
            && LAST_FRAME.get() == Some(self.frame)
            && GetWindowLongPtrW(self.badge as HWND, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT == 0
    }
    unsafe fn state_ready(self, state: &State, settled: bool) -> bool {
        !state.probing
            && !state.exiting
            && state.pending.is_none()
            && state.button as isize == self.badge
            && state.authorized
                == if settled {
                    None
                } else {
                    Some((self.generation, self.frame.slot))
                }
    }
    unsafe fn checked_layout(self) -> Result<native_layout::Snapshot, &'static str> {
        if !self.live() {
            return Err("frame-or-foreground");
        }
        let now = native_layout::capture_reorder(self.shell(), self.badge as HWND)?;
        LAST_NATIVE_LAYOUT.with(|cache| {
            let cache = cache.try_borrow().map_err(|_| "native-busy")?;
            let prior = cache
                .as_ref()
                .filter(|p| self.receipt_matches(p))
                .ok_or("no-prior-native")?;
            let result = prior.layout.compatible_foreign_order(
                &now,
                self.source,
                self.thread,
                self.frame.protected(),
            );
            trace(|| {
                format!(
                    "source={} tid={} children={:?} exact_order={} check={result:?}",
                    self.source,
                    self.thread,
                    now.source_summary(self.source),
                    prior.layout == now
                )
            });
            result?;
            Ok(now)
        })
    }
    unsafe fn receipt_matches(self, p: &NativeLayoutProof) -> bool {
        p.generation == self.receipt
            && p.frame == self.frame
            && p.foreground == self.fg
            && p.foreground_pid == crate::placement::pid(self.fg as HWND)
    }
    unsafe fn metadata_matches(self) -> Result<(), &'static str> {
        if !self.final_live() {
            return Err("frame-or-foreground");
        }
        let now = native_layout::capture_metadata(self.shell(), self.badge as HWND)?;
        LAST_NATIVE_LAYOUT.with(|cache| {
            let cache = cache.try_borrow().map_err(|_| "native-busy")?;
            let prior = cache
                .as_ref()
                .filter(|p| self.receipt_matches(p))
                .ok_or("no-prior-native")?;
            prior
                .layout
                .compatible_metadata(&now, self.source, self.thread, self.frame.protected())
        })?;
        if !self.final_live() {
            return Err("frame-changed");
        }
        Ok(())
    }
    unsafe fn verify(self) -> Result<(native_layout::Snapshot, bool), &'static str> {
        let badge = self.badge as HWND;
        if GetWindowLongPtrW(badge, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT != 0 {
            return Err("passive-badge");
        }
        self.checked_layout()?;
        if !native_layout::badge_hits(badge, self.frame.slot) {
            return Err("badge-hits");
        }
        let mut point = POINT::default();
        if GetCursorPos(&mut point) == 0 {
            return Err("cursor");
        }
        let idle = surface::idle()
            && !ARM.get()
            && GetAsyncKeyState(VK_LBUTTON as i32) >= 0
            && GetAsyncKeyState(VK_RBUTTON as i32) >= 0
            && WindowFromPoint(point) != badge;
        // Never toggle mouse hit-testing on an active anchor/row gesture.
        if idle
            && (!visual_mouse_mode(badge, true)
                || crate::placement::explorer_backing(self.shell(), self.frame.protected())
                    != Some(self.frame.backing)
                || !self.live()
                || !visual_mouse_mode(badge, false))
        {
            hide_uncertain_visual(badge);
            return Err("backing");
        }
        let now = self.checked_layout()?;
        if !self.final_live() {
            return Err("frame-changed");
        }
        Ok((now, idle))
    }
    unsafe fn publish(self, now: native_layout::Snapshot, idle: bool) -> Result<(), &'static str> {
        // Only a full reciprocal order receipt can reach here. It advances
        // native intent, not the independent semantic launch receipt.
        LAST_NATIVE_LAYOUT.with(|cache| {
            let mut cache = cache.try_borrow_mut().map_err(|_| "native-busy")?;
            let prior = cache
                .as_mut()
                .filter(|p| self.receipt_matches(p))
                .ok_or("no-prior-native")?;
            prior.layout = now;
            prior.generation = self.generation;
            Ok(())
        })?;
        trace(|| {
            format!(
                "admitted source={} tid={} epoch={} backing={}",
                self.source,
                self.thread,
                self.generation,
                if idle {
                    "fresh-root-hits"
                } else {
                    "prior-root-receipt"
                }
            )
        });
        Ok(())
    }
}

fn recoverable_order_race(reason: &str) -> bool {
    matches!(reason, "native-order-race" | "current-sibling-chain")
}

unsafe fn begin_settle(
    scope: Scope,
    started: Instant,
    reason: &'static str,
) -> Result<(), &'static str> {
    if foreground_visual::active() {
        return Err("foreground-stage-order");
    }
    // Only the specifically observed order-race can call this. Unordered
    // metadata cannot certify a new anchor; it can keep pixels briefly while
    // a one-shot timer waits for the real sibling structure to settle.
    scope.metadata_matches()?;
    let next = scope.generation.checked_add(1).ok_or("generation")?;
    let new_scope = Scope {
        generation: next,
        ..scope
    };
    let hold = Settle::new(new_scope, started, Instant::now()).ok_or("settle-deadline")?;
    if SETTLE.get().is_some()
        || EPOCH
            .compare_exchange(scope.generation, next, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
    {
        return Err("settle-interrupted");
    }
    SETTLE.set(Some(hold));
    // Revoke old input rights before any subsequent native operation. A
    // physical press spanning this interval is deliberately not replayed.
    let ok = STATE.with(|s| {
        s.try_borrow_mut().is_ok_and(|mut s| {
            s.as_mut().is_some_and(|s| {
                if !scope.state_ready(s, false) {
                    return false;
                }
                s.authorized = None;
                true
            })
        })
    });
    if !ok
        || !surface::pause_for_native_settle(
            scope.generation,
            scope.frame.slot,
            scope.badge as HWND,
            hold.deadline,
        )
        || SETTLE.get() != Some(hold)
        || EPOCH.load(Ordering::Acquire) != next
    {
        return Err("settle-interrupted");
    }
    if hold.timing(Instant::now()) == Timing::Expired
        || SetTimer(
            MAIN.load(Ordering::Acquire) as HWND,
            EXTERNAL_SETTLE_TIMER,
            WAIT.as_millis() as u32,
            None,
        ) == 0
    {
        return Err("settle-timer");
    }
    trace(|| {
        format!(
            "settle-start source={} tid={} epoch={} deadline-ms=50 cause={reason}",
            scope.source, scope.thread, next
        )
    });
    Ok(())
}

/// The exact same external source may coalesce during a single settle. No
/// other event, old gesture, or elapsed timer grants launch authority.
pub(super) unsafe fn unchanged_external_client(shell: HWND, thread: u32) -> bool {
    if NATIVE_VISUAL_CHECK.replace(true) {
        return false;
    }
    let started = Instant::now();
    let result = (|| -> Result<(), &'static str> {
        let source = source_pid(thread).ok_or("not-external")?;
        if let Some(hold) = SETTLE.get() {
            if !hold.same_source(shell, source, thread, Instant::now()) {
                return Err("settle-source-or-deadline");
            }
            if !STATE.with(|s| {
                s.try_borrow()
                    .is_ok_and(|s| s.as_ref().is_some_and(|s| hold.scope.state_ready(s, true)))
            }) {
                return Err("settle-busy");
            }
            hold.scope.metadata_matches()?;
            if SETTLE.get() != Some(hold) || hold.timing(Instant::now()) == Timing::Expired {
                return Err("settle-interrupted");
            }
            trace(|| {
                format!(
                    "settle-coalesced source={source} tid={thread} epoch={}",
                    hold.scope.generation
                )
            });
            return Ok(());
        }
        let frame = LAST_FRAME
            .get()
            .filter(|f| f.geometry.shell == shell as isize)
            .ok_or("no-frame")?;
        if frame.backing.iter().any(|&h| h != shell as isize) {
            return Err("non-root-backing");
        }
        let generation = EPOCH.load(Ordering::Acquire);
        let scope = Scope {
            receipt: generation,
            generation,
            frame,
            badge: BUTTON_HANDLE.load(Ordering::Acquire),
            fg: GetForegroundWindow() as isize,
            source,
            thread,
        };
        if !STATE.with(|s| {
            s.try_borrow()
                .is_ok_and(|s| s.as_ref().is_some_and(|s| scope.state_ready(s, false)))
        }) {
            return Err("busy");
        }
        match scope.verify() {
            Ok((now, idle)) => scope.publish(now, idle),
            Err(why) if recoverable_order_race(why) => begin_settle(scope, started, why),
            Err(err) => Err(err),
        }
    })();
    NATIVE_VISUAL_CHECK.set(false);
    if let Err(why) = result {
        trace(|| format!("hint-denied tid={thread} {why}"));
        false
    } else {
        true
    }
}

pub(super) unsafe fn settle_timer() {
    let Some(hold) = SETTLE.get() else {
        return;
    };
    // A canceled old WM_TIMER can still be queued. Never let it advance a
    // newer settle early. A late timer must not rearm the picker at all.
    if hold.timing(Instant::now()) == Timing::Early {
        return;
    }
    KillTimer(MAIN.load(Ordering::Acquire) as HWND, EXTERNAL_SETTLE_TIMER);
    if hold.timing(Instant::now()) == Timing::Expired || NATIVE_VISUAL_CHECK.replace(true) {
        request_recheck();
        return;
    }
    let result = STATE.with(|state| -> Result<(), &'static str> {
        let mut state = state.try_borrow_mut().map_err(|_| "settle-busy")?;
        let s = state
            .as_mut()
            .filter(|s| hold.scope.state_ready(s, true))
            .ok_or("settle-busy")?;
        if source_pid(hold.scope.thread) != Some(hold.scope.source) {
            return Err("settle-source-changed");
        }
        let (now, idle) = hold.scope.verify()?;
        if !hold.scope.final_live() || !hold.live_rearm() {
            return Err("settle-interrupted");
        }
        hold.scope.publish(now, idle)?;
        // A callback or delayed GUI/trace can invalidate the receipt while
        // checking. Never publish input after cancellation/epoch/deadline.
        if !hold.live_rearm() {
            return Err("settle-interrupted");
        }
        SETTLE.set(None);
        s.authorized = Some((hold.scope.generation, hold.scope.frame.slot));
        surface::finish_recheck(s.authorized);
        trace(|| format!("settle-rearmed epoch={}", hold.scope.generation));
        if surface::idle() && badge_under_cursor(s.button) {
            ARM.set(false);
            PostMessageW(s.button, WM_MOUSEMOVE, 0, 0);
        }
        Ok(())
    });
    NATIVE_VISUAL_CHECK.set(false);
    if let Err(reason) = result {
        trace(|| format!("settle-failed {reason}"));
        request_recheck();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_current_order_incoherence_can_enter_settle() {
        assert!(recoverable_order_race("native-order-race"));
        assert!(recoverable_order_race("current-sibling-chain"));
        for reason in [
            "prior-sibling-chain",
            "other-order",
            "native-change",
            "native-identity",
            "source-overlap",
            "no-source-child",
            "child-count",
            "frame-or-foreground",
            "not-external",
        ] {
            assert!(!recoverable_order_race(reason));
        }
    }
    #[test]
    fn timer_receipt_rejects_reentry_cancellation_new_epoch_and_late_message() {
        let now = Instant::now();
        let frame = taskbar_frame::test_frame();
        let scope = Scope {
            receipt: 7,
            generation: 8,
            frame,
            badge: 99,
            fg: 55,
            source: 33,
            thread: 44,
        };
        let hold = Settle::new(scope, now, now).unwrap();
        let newer = Settle::new(
            Scope {
                generation: 9,
                ..scope
            },
            now + Duration::from_millis(1),
            now + Duration::from_millis(1),
        )
        .unwrap();
        assert!(hold.can_rearm(Some(hold), now + WAIT, 8, false));
        assert!(!hold.can_rearm(Some(hold), now + Duration::from_millis(19), 8, false));
        assert!(!hold.can_rearm(Some(hold), now + LIMIT, 8, false));
        assert!(!hold.can_rearm(None, now + WAIT, 8, false));
        assert!(!hold.can_rearm(Some(newer), now + WAIT, 8, false));
        assert!(!hold.can_rearm(Some(hold), now + WAIT, 9, false));
        assert!(!hold.can_rearm(Some(hold), now + WAIT, 8, true));
    }
    #[test]
    fn single_settle_does_not_extend_or_accept_unknown_or_late_source() {
        let now = Instant::now();
        let frame = taskbar_frame::test_frame();
        let scope = Scope {
            receipt: 7,
            generation: 8,
            frame,
            badge: 99,
            fg: 55,
            source: 33,
            thread: 44,
        };
        let hold = Settle::new(scope, now, now).unwrap();
        assert_eq!(hold.timing(now + Duration::from_millis(19)), Timing::Early);
        assert_eq!(hold.timing(now + WAIT), Timing::Ready);
        assert!(hold.same_source(scope.shell(), 33, 44, now + Duration::from_millis(49)));
        assert!(!hold.same_source(scope.shell(), 33, 45, now + WAIT));
        assert!(!hold.same_source(scope.shell(), 34, 44, now + WAIT));
        assert!(!hold.same_source(100usize as HWND, 33, 44, now + WAIT));
        assert!(!hold.same_source(scope.shell(), 33, 44, now + LIMIT));
        assert_eq!(hold.timing(now + LIMIT), Timing::Expired);
        assert_eq!(hold.deadline, now + LIMIT);
        assert!(Settle::new(scope, now, now + Duration::from_millis(30)).is_none());
    }
}
