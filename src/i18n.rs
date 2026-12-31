//! Translate application-owned templates before inserting any profile or site data.
use crate::storage::Language;
use std::{collections::HashMap, sync::OnceLock};

pub fn template(source: &str, language: Language) -> String {
    if language == Language::Ru {
        return source.into();
    }
    static TRANSLATIONS: OnceLock<HashMap<char, Vec<(&str, &str)>>> = OnceLock::new();
    let translations = TRANSLATIONS.get_or_init(|| {
        let mut translations = HashMap::<char, Vec<(&str, &str)>>::new();
        for (russian, english) in include_str!("../ui/strings.tsv")
            .lines()
            .filter_map(|line| line.split_once('\t'))
        {
            if let Some(first) = russian.chars().next() {
                translations
                    .entry(first)
                    .or_default()
                    .push((russian, english));
            }
        }
        for entries in translations.values_mut() {
            entries.sort_unstable_by_key(|(russian, _)| std::cmp::Reverse(russian.len()));
        }
        translations
    });
    fn is_cyrillic(c: char) -> bool {
        ('\u{0400}'..='\u{04ff}').contains(&c)
    }

    let mut text = String::with_capacity(source.len());
    let mut rest = source;
    let mut previous = None;
    while let Some(current) = rest.chars().next() {
        if !previous.is_some_and(is_cyrillic) {
            if let Some((english, suffix)) = translations.get(&current).and_then(|entries| {
                entries.iter().find_map(|(russian, english)| {
                    let suffix = rest.strip_prefix(russian)?;
                    (!suffix.starts_with(is_cyrillic)).then_some((english, suffix))
                })
            }) {
                text.push_str(english);
                rest = suffix;
                previous = None;
                continue;
            }
        }
        text.push(current);
        rest = &rest[current.len_utf8()..];
        previous = Some(current);
    }
    text.replace("lang=\"ru\"", "lang=\"en\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dictionary_has_one_translation_per_row() {
        for (index, line) in include_str!("../ui/strings.tsv").lines().enumerate() {
            if line.is_empty() {
                continue;
            }
            assert_eq!(line.matches('\t').count(), 1, "strings.tsv:{}", index + 1);
        }
    }

    #[test]
    fn vpn_diagnostics_are_localized_without_confusing_key_and_connectivity() {
        for (source, expected) in [
            ("HTTPS через VPN подтверждён: 42 мс", "HTTPS through the VPN verified: 42 ms"),
            ("VPN остановился", "VPN stopped"),
            ("Некорректный UUID в ключе. Скопируйте полный ключ из приложения провайдера.",
             "The key contains an invalid UUID. Copy the full key from your provider's app."),
            ("Не удалось сохранить защищённые настройки VPN. Маршрут не изменён.",
             "Could not save protected VPN settings. The route is unchanged."),
            ("Сайт проверки ответил, но не вернул HTTP 204. Соединение не подтверждено.",
             "The check site responded but did not return HTTP 204. Connectivity is not confirmed."),
        ] {
            assert_eq!(template(source, Language::En), expected);
            assert_eq!(template(source, Language::Ru), source);
        }
    }

    #[test]
    fn english_notices_and_download_search_are_independent() {
        for (source, expected) in [
            (
                "Достигнут предел открытых окон.",
                "The open window limit has been reached.",
            ),
            ("Поиск загрузок", "Search downloads"),
            (
                "Проверьте имя папки. Имена папок должны быть уникальными.",
                "Check the folder name. Folder names must be unique.",
            ),
        ] {
            assert_eq!(template(source, Language::En), expected);
            assert_eq!(template(source, Language::Ru), source);
        }
    }
}
