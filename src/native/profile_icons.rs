use super::Text;
use applauncher::ProfileIcon;

pub(super) const CHOICES: [(ProfileIcon, Text, &str); 24] = [
    (
        ProfileIcon::Default,
        ("По умолчанию", "Default"),
        "\u{E8FD}",
    ),
    (ProfileIcon::Briefcase, ("Работа", "Work"), "\u{E821}"),
    (ProfileIcon::Code, ("Разработка", "Development"), "\u{E943}"),
    (ProfileIcon::Game, ("Игры", "Games"), "\u{E7FC}"),
    (ProfileIcon::Globe, ("Интернет", "Internet"), "\u{E774}"),
    (ProfileIcon::Music, ("Музыка", "Music"), "\u{E8D6}"),
    (ProfileIcon::Camera, ("Фото", "Photos"), "\u{E722}"),
    (ProfileIcon::Edit, ("Творчество", "Creative"), "\u{E70F}"),
    (ProfileIcon::Folder, ("Файлы", "Files"), "\u{E8B7}"),
    (ProfileIcon::Calendar, ("Календарь", "Calendar"), "\u{E787}"),
    (ProfileIcon::Education, ("Учёба", "Education"), "\u{E7BE}"),
    (ProfileIcon::Mail, ("Почта", "Mail"), "\u{E715}"),
    (ProfileIcon::Video, ("Видео", "Video"), "\u{E714}"),
    (ProfileIcon::People, ("Команда", "Team"), "\u{E716}"),
    (ProfileIcon::Cloud, ("Облако", "Cloud"), "\u{E753}"),
    (
        ProfileIcon::Shield,
        ("Безопасность", "Security"),
        "\u{EA18}",
    ),
    (ProfileIcon::Home, ("Дом", "Home"), "\u{E80F}"),
    (ProfileIcon::Travel, ("Путешествия", "Travel"), "\u{E709}"),
    (ProfileIcon::Shopping, ("Покупки", "Shopping"), "\u{E7BF}"),
    (ProfileIcon::Heart, ("Здоровье", "Health"), "\u{EB51}"),
    (
        ProfileIcon::Calculator,
        ("Расчёты", "Calculator"),
        "\u{E8EF}",
    ),
    (ProfileIcon::Printer, ("Печать", "Print"), "\u{E749}"),
    (ProfileIcon::Package, ("Посылки", "Packages"), "\u{E7B8}"),
    (ProfileIcon::Car, ("Авто", "Car"), "\u{E804}"),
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
