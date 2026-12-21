use applauncher::ProfileIcon;

pub(super) const CHOICES: [(ProfileIcon, &str, &str); 9] = [
    (ProfileIcon::Default, "По умолчанию", "\u{E8FD}"),
    (ProfileIcon::Briefcase, "Работа", "\u{E821}"),
    (ProfileIcon::Code, "Разработка", "\u{E943}"),
    (ProfileIcon::Game, "Игры", "\u{E7FC}"),
    (ProfileIcon::Globe, "Интернет", "\u{E774}"),
    (ProfileIcon::Music, "Музыка", "\u{E8D6}"),
    (ProfileIcon::Camera, "Фото", "\u{E722}"),
    (ProfileIcon::Edit, "Творчество", "\u{E70F}"),
    (ProfileIcon::Folder, "Файлы", "\u{E8B7}"),
];

pub(super) fn index(icon: ProfileIcon) -> usize {
    CHOICES
        .iter()
        .position(|choice| choice.0 == icon)
        .unwrap_or(0)
}

pub(super) fn glyph(icon: ProfileIcon) -> &'static str {
    CHOICES[index(icon)].2
}
