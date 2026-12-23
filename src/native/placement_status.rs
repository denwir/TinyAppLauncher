//! Presentation only: never use this status to authorize a placement or click.
use super::Text;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PlacementStatus {
    Unchecked,
    Ready,
    AutoHide,
    Foreground,
    Busy,
    Taskbar,
    Automation,
    NoSpace,
    Timeout,
    Notifications,
    Failed,
}

impl PlacementStatus {
    pub(super) fn hidden(reason: &str) -> Self {
        match reason {
            "appbar-auto-hide" => Self::AutoHide,
            "foreground" => Self::Foreground,
            "foreground-transition" | "changed" => Self::Busy,
            "shell"
            | "monitor"
            | "tray"
            | "appbar-other-edge"
            | "appbar-position-unverified"
            | "appbar-geometry-mismatch" => Self::Taskbar,
            "com"
            | "automation-unavailable"
            | "automation-tree"
            | "unknown-element-bounds"
            | "task-buttons" => Self::Automation,
            "no-gap" | "native-hit" | "automation-hit" => Self::NoSpace,
            reason if reason.starts_with("overlap-") => Self::NoSpace,
            "timeout" => Self::Timeout,
            _ => Self::Failed,
        }
    }

    pub(super) fn label(self) -> Text {
        match self {
            Self::Unchecked => ("Размещение ещё не проверено", "Placement not checked yet"),
            Self::Ready => (
                "Место для кнопки подтверждено",
                "Button placement confirmed",
            ),
            Self::AutoHide => (
                "Скрыта: автоскрытие панели задач",
                "Hidden: taskbar auto-hide is on",
            ),
            Self::Foreground => (
                "Скрыта: окно перекрывает панель",
                "Hidden: a window covers the taskbar",
            ),
            Self::Busy => (
                "Скрыта: панель задач меняется",
                "Hidden: taskbar is changing",
            ),
            Self::Taskbar => (
                "Скрыта: панель не подтверждена",
                "Hidden: taskbar not verified",
            ),
            Self::Automation => (
                "Скрыта: элементы панели не распознаны",
                "Hidden: taskbar controls not verified",
            ),
            Self::NoSpace => (
                "Скрыта: свободное место не подтверждено",
                "Hidden: no verified free space",
            ),
            Self::Timeout => (
                "Скрыта: проверка не успела завершиться",
                "Hidden: placement check timed out",
            ),
            Self::Notifications => (
                "Скрыта: нет уведомлений панели задач",
                "Hidden: taskbar notifications unavailable",
            ),
            Self::Failed => (
                "Скрыта: проверка размещения не удалась",
                "Hidden: placement could not be verified",
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hidden_reasons_are_localized_and_never_report_success() {
        for (code, expected) in [
            ("automation-tree", PlacementStatus::Automation),
            ("appbar-auto-hide", PlacementStatus::AutoHide),
            ("foreground", PlacementStatus::Foreground),
            ("overlap-control", PlacementStatus::NoSpace),
            ("timeout", PlacementStatus::Timeout),
            ("future-code", PlacementStatus::Failed),
        ] {
            let state = PlacementStatus::hidden(code);
            assert!(state == expected);
            let (ru, en) = state.label();
            assert!(ru.starts_with("Скрыта:") && en.starts_with("Hidden:"));
        }
    }
}
