use crate::storage::{escape_html, valid_web_url, BrowserData};
const START_PAGE: &str = include_str!("../ui/start.html");
pub fn valid_background(value: &str) -> bool {
    if value.is_empty() {
        return true;
    }
    if value.len() > 900_000 {
        return false;
    }
    if let Some(data) = value.strip_prefix("data:image/jpeg;base64,") {
        use base64::Engine;
        return base64::engine::general_purpose::STANDARD
            .decode(data)
            .is_ok_and(|bytes| bytes.starts_with(&[0xff, 0xd8, 0xff]));
    }
    value.len() <= 4096
        && value.starts_with("https://")
        && crate::security::safe_top_level_navigation(value)
}
pub fn render(data: &BrowserData, private_mode: bool) -> String {
    render_localized(data, private_mode, data.browser_settings.language, "L")
}

fn render_localized(
    data: &BrowserData,
    private_mode: bool,
    language: crate::storage::Language,
    avatar: &str,
) -> String {
    let defaults = [
        ("https://www.google.com/", "Google"),
        ("https://mail.google.com/", language.pick("Почта", "Mail")),
        ("https://www.youtube.com/", "YouTube"),
        (
            language.pick("https://ru.wikipedia.org/", "https://en.wikipedia.org/"),
            language.pick("Википедия", "Wikipedia"),
        ),
    ];
    let entries: Vec<(&str, &str)> = if data.bookmarks.is_empty() {
        defaults.to_vec()
    } else {
        data.bookmarks
            .iter()
            .take(usize::from(data.customization.validated().shortcut_count))
            .map(|b| (b.url.as_str(), b.title.as_str()))
            .collect()
    };
    let shortcuts=entries.into_iter().filter(|(url,_)|valid_web_url(url)).map(|(url,title)|{
        let title=if title.is_empty(){url}else{title};let initial=title.chars().next().unwrap_or('L');
        let icon=data.custom_icons.get(&format!("site:{url}")).filter(|value|crate::icons::png_bytes(value).is_some()).map(|value|format!("<img alt=\"\" width=\"32\" height=\"32\" src=\"{}\">",escape_html(value))).unwrap_or_else(||escape_html(&initial.to_string()));
        format!("<a class=\"shortcut\" href=\"{}\" title=\"{}\"><span class=\"shortcut-icon\">{}</span><span class=\"shortcut-label\">{}</span></a>",escape_html(url),escape_html(title),icon,escape_html(title))
    }).collect::<String>();
    let presentation = presentation(data, language);
    let mut home = data
        .active_home()
        .cloned()
        .unwrap_or_else(|| crate::home::Dashboard::from_legacy(data));
    if data.active_home().is_none() {
        home.subtitle_text = language
            .pick(
                "Начните с вопроса. Продолжите открытием.",
                "Start with a question. See where it takes you.",
            )
            .into();
    }
    let bookmarks: Vec<_> = data
        .bookmarks
        .iter()
        .take(200)
        .map(|b| crate::home::Tile {
            title: b.title.clone(),
            url: b.url.clone(),
        })
        .collect();
    let template = START_PAGE.replace("/* HOME_SCRIPT */", include_str!("../ui/home-editor.js"));
    // The Russian localization is byte-for-byte the input. Keep the owned
    // assembled template instead of cloning it for every new Home document.
    let template = if language == crate::storage::Language::Ru {
        template
    } else {
        crate::i18n::template(&template, language)
    };
    let background = presentation
        .background
        .map(|source| {
            format!(
                "<img class=\"wallpaper\" alt=\"\" referrerpolicy=\"no-referrer\" src=\"{}\">",
                escape_html(source)
            )
        })
        .unwrap_or_default();
    fill_template(
        &template,
        &[
            ("__LOCALE__", language.pick("ru-RU", "en-US").into()),
            ("__HOME_JSON__", crate::home::script_json(&home)),
            ("__BOOKMARKS_JSON__", crate::home::script_json(&bookmarks)),
            (
                "__HOME_ICONS__",
                crate::home::script_json(&data.custom_icons),
            ),
            ("__EXTRA_STYLE__", presentation.extra_style),
            (
                "__HOUR12__",
                if presentation.hour12 { "true" } else { "false" }.into(),
            ),
            ("__CUSTOM_STYLE__", presentation.custom_style),
            ("<!-- BACKGROUND -->", background),
            ("__SEARCH_NAME__", presentation.search_name),
            ("__SEARCH_URL__", data.search_engine.prefix().into()),
            ("<!-- SHORTCUTS -->", shortcuts),
            ("<!-- LOCAL_PROFILE_AVATAR -->L", avatar.into()),
            (
                "__PROFILE_NOTE__",
                if private_mode {
                    language.pick(
                        "Приватное окно · Вход на сайты не сохраняется после закрытия",
                        "Private window · Site sessions end when you close the window",
                    )
                } else {
                    language.pick(
                        "LiteRust · Сессии сайтов хранятся в вашем профиле",
                        "LiteRust · Site sessions are stored in your profile",
                    )
                }
                .into(),
            ),
        ],
    )
}

#[derive(serde::Serialize)]
struct Presentation<'a> {
    extra_style: String,
    custom_style: String,
    background: Option<&'a str>,
    hour12: bool,
    search_name: String,
    search_label: String,
}

/// The same validated appearance is used by fresh HTML and live Home updates.
fn presentation(data: &BrowserData, language: crate::storage::Language) -> Presentation<'_> {
    let c = data.customization.validated();
    let mut extra = format!(".wallpaper{{object-fit:{};filter:blur({}px)}}{}{}{}",
        if c.wallpaper_contain { "contain" } else { "cover" }, c.wallpaper_blur,
        if c.show_shortcuts { "" } else { ".workspace{display:none!important}" },
        if c.show_services { "" } else { ".header-actions{display:none!important}" },
        match c.home_layout { 1 => "main{grid-template-columns:1fr;max-width:850px;text-align:center}.workspace{text-align:left}.lead{margin-inline:auto}", 2 => ".workspace,.eyebrow,.note{display:none!important}main{grid-template-columns:1fr;max-width:850px}", _ => "" });
    if data.background_style.mode > 0 {
        extra.push_str(&format!(
            "body{{{}}}main,header,footer{{background:var(--bg);border-radius:20px}}",
            data.background_style.css()
        ));
    }
    let custom_style = format!(
        "body{{--wallpaper-dim:{};}}{}{}{}",
        f64::from(data.customization.wallpaper_dim.min(90)) / 100.0,
        if data.customization.animations {
            ""
        } else {
            "*,*::before,*::after{animation:none!important;transition:none!important}"
        },
        if data.customization.show_clock {
            ""
        } else {
            ".clock,.date{display:none}"
        },
        if data.customization.show_greeting {
            ""
        } else {
            "#greeting,.lead{display:none}"
        }
    );
    let background = (data.background_style.mode == 0
        && !data.background.is_empty()
        && valid_background(&data.background))
    .then_some(data.background.as_str());
    let search_name = crate::i18n::template(data.search_engine.name(), language);
    let search_label = format!("{} · {search_name}", language.pick("Поиск", "Search"));
    Presentation {
        extra_style: extra,
        custom_style,
        background,
        hour12: !c.clock_24,
        search_name,
        search_label,
    }
}

/// Change presentation without recreating the document or overwriting its
/// Home editor draft, query, selection, input focus, or undo history.
pub fn presentation_script(data: &BrowserData, language: crate::storage::Language) -> String {
    let json = crate::home::script_json(&presentation(data, language));
    const UPDATE: &str = r#"p=>{
      if(!(location.href==='about:blank'||location.href.startsWith('data:text/html'))||!window.homeState)return;
      const custom=document.getElementById('home-custom-style'),extra=document.getElementById('home-extra-style');
      if(custom&&custom.textContent!==p.custom_style)custom.textContent=p.custom_style;
      if(extra&&extra.textContent!==p.extra_style)extra.textContent=p.extra_style;
      let image=document.querySelector('img.wallpaper');
      if(p.background){
        if(!image){image=document.createElement('img');image.className='wallpaper';image.alt='';image.referrerPolicy='no-referrer';document.body.prepend(image);}
        if(image.getAttribute('src')!==p.background)image.setAttribute('src',p.background);
      }else if(image)image.remove();
      const label=document.querySelector('.search-label');
      if(label&&label.textContent!==p.search_label){label.textContent=p.search_label;window.clearHomeMatches?.();}
      if(window.homeClockHour12!==p.hour12){window.homeClockHour12=p.hour12;window.scheduleHomeClock?.();}
    }"#;
    format!("({UPDATE})({json});")
}

/// Replace tokens only in the trusted template, never in content already
/// inserted into it. Otherwise a bookmark or home title equal to a token can
/// be rewritten, or can break its JSON/script encoding entirely.
fn fill_template(mut template: &str, values: &[(&str, String)]) -> String {
    let mut html = String::with_capacity(template.len());
    while let Some((index, key, value)) = values
        .iter()
        .filter_map(|(key, value)| template.find(key).map(|index| (index, *key, value)))
        .min_by_key(|(index, _, _)| *index)
    {
        html.push_str(&template[..index]);
        html.push_str(value);
        template = &template[index + key.len()..];
    }
    html.push_str(template);
    html
}

pub fn render_with_profile(
    data: &BrowserData,
    private_mode: bool,
    profile: Option<&crate::local_profiles::Profile>,
) -> String {
    render_with_profile_localized(data, private_mode, profile, data.browser_settings.language)
}

pub fn render_with_profile_localized(
    data: &BrowserData,
    private_mode: bool,
    profile: Option<&crate::local_profiles::Profile>,
    language: crate::storage::Language,
) -> String {
    let avatar = profile
        .map(|p| {
            if !private_mode && crate::icons::png_bytes(&p.avatar).is_some() {
                format!("<img alt=\"\" src=\"{}\">", escape_html(&p.avatar))
            } else {
                escape_html(&p.name.chars().next().unwrap_or('L').to_string())
            }
        })
        .unwrap_or_else(|| "L".into());
    render_localized(data, private_mode, language, &avatar)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn injected_home_json_is_never_reinterpreted_as_template_placeholders() {
        let mut data = BrowserData::default();
        let mut home = crate::home::Dashboard {
            title_text: "__BOOKMARKS_JSON__ __HOME_ICONS__ __EXTRA_STYLE__ __SEARCH_NAME__".into(),
            subtitle_text: "__CUSTOM_STYLE__ __HOUR12__ __PROFILE_NOTE__ __SEARCH_URL__".into(),
            ..Default::default()
        };
        home.tiles.push(crate::home::Tile {
            title: "__BOOKMARKS_JSON__ </script> & __HOME_ICONS__".into(),
            url: "https://example.test/__SEARCH_NAME__".into(),
        });
        assert!(home.valid());
        data.home = Some(home.clone());
        data.toggle_bookmark("https://example.test/__HOME_ICONS__", "__PROFILE_NOTE__");
        let html = render(&data, false);
        let expected = crate::home::script_json(&home);
        assert!(
            html.contains(&format!("window.homeState={expected};")),
            "Injected JSON modified by a later replacement"
        );
        let bookmarks = [crate::home::Tile {
            title: "__PROFILE_NOTE__".into(),
            url: "https://example.test/__HOME_ICONS__".into(),
        }];
        assert!(html.contains(&format!(
            "const homeBookmarks={},homeIcons={{}};",
            crate::home::script_json(&bookmarks)
        )));
        assert!(!html.contains("</script> & __HOME_ICONS__"));
    }

    #[test]
    fn live_presentation_matches_fresh_render_and_validates_wallpaper() {
        use crate::storage::{BackgroundStyle, Language};
        let mut data = BrowserData {
            profile: std::rc::Rc::new(crate::storage::ProfileData {
                background: "https://example.test/image?a=1&b=2".into(),
                background_style: BackgroundStyle {
                    mode: 2,
                    color_a: 0x123456,
                    color_b: 0xabcdef,
                    angle: 90,
                },
                ..Default::default()
            }),
            ..Default::default()
        };
        data.customization.wallpaper_blur = 200;
        data.customization.wallpaper_contain = true;
        data.customization.wallpaper_dim = 200;
        data.customization.clock_24 = false;
        data.search_engine = crate::navigation::SearchEngine::Yandex;
        let current = presentation(&data, Language::En);
        assert_eq!(current.background, None);
        assert_eq!(current.search_label, "Search · Yandex");
        assert!(current.hour12);
        assert!(current
            .extra_style
            .contains("linear-gradient(90deg,#123456,#abcdef)"));
        assert!(current
            .extra_style
            .contains("object-fit:contain;filter:blur(20px)"));
        assert!(current.custom_style.contains("--wallpaper-dim:0.9"));
        let html = render_localized(&data, false, Language::En, "L");
        assert!(html.contains(&current.extra_style));
        assert!(html.contains(&current.custom_style));
        let script = presentation_script(&data, Language::En);
        assert!(script.contains(&crate::home::script_json(&current)));
        assert!(!script.contains("example.test/image"));
        assert!(script.contains("location.href==='about:blank'"));
        data.background_style.mode = 0;
        let script = presentation_script(&data, Language::En);
        assert!(script.contains("https://example.test/image?a=1\\u0026b=2"));
        assert!(!script.contains("linear-gradient(90deg,#123456,#abcdef)"));
        data.background = "javascript:alert(1)".into();
        assert!(!presentation_script(&data, Language::En).contains("javascript:"));
        assert_eq!(presentation(&data, Language::En).background, None);
    }

    #[test]
    fn english_template_preserves_user_text_and_private_mode_omits_history() {
        let mut data = BrowserData::default();
        data.browser_settings.language = crate::storage::Language::En;
        data.toggle_bookmark("https://example.org/", "Настройки");
        data.record_visit("https://history.example/", "History entry");
        let normal = render(&data, false);
        assert!(normal.contains("lang=\"en\""));
        assert!(normal.contains("<title>New tab</title>"));
        assert!(normal.contains("Настройки"));
        // History is now queried on demand, never embedded in home HTML.
        assert!(!normal.contains("https://history.example/"));
        assert!(!render(&data, true).contains("https://history.example/"));
    }

    #[test]
    fn safe_shortcuts_and_profile_note() {
        let mut data = BrowserData::default();
        data.toggle_bookmark("https://example.com/", "<img src=x onerror=alert(1)>");
        let html = render(&data, false);
        assert!(!html.contains("<img src=x"));
        assert!(html.contains("&lt;img"));
        assert!(html.contains("https://example.com/"));
        assert!(!html.contains("<!-- SHORTCUTS -->"));
        assert!(render(&data, true).contains("Вход на сайты не сохраняется"));
        for i in 0..20 {
            data.toggle_bookmark(&format!("https://example.com/{i}"), "Test");
        }
        assert_eq!(
            render(&data, false).matches("class=\"shortcut\"").count(),
            10
        );
    }
    #[test]
    fn backgrounds_reject_active_content_and_escape_attributes() {
        for value in [
            "javascript:alert(1)",
            "file:///C:/secret",
            "data:image/svg+xml,<svg/>",
            "http://example.org/a.png",
            "https://user:pass@example.org/a",
        ] {
            assert!(!valid_background(value));
        }
        assert!(valid_background(""));
        assert!(!valid_background(&"x".repeat(900_001)));
        let data = BrowserData {
            profile: std::rc::Rc::new(crate::storage::ProfileData {
                background: "https://example.org/image?a=1&b=2".into(),
                ..Default::default()
            }),
            ..BrowserData::default()
        };
        assert!(valid_background(&data.background));
        let html = render(&data, false);
        assert!(html.contains("a=1&amp;b=2"));
        assert!(html.contains("referrerpolicy=\"no-referrer\""));
        let old: BrowserData = serde_json::from_str("{}").unwrap();
        assert!(old.background.is_empty());
    }
    #[test]
    fn colored_background_overrides_image_and_preserves_account_entry() {
        let mut data = BrowserData {
            profile: std::rc::Rc::new(crate::storage::ProfileData {
                background: "https://example.org/a.jpg".into(),
                ..Default::default()
            }),
            ..BrowserData::default()
        };
        data.background_style = crate::storage::BackgroundStyle {
            mode: 2,
            color_a: 0x123456,
            color_b: 0xabcdef,
            angle: 90,
        };
        let html = render(&data, false);
        assert!(html.contains("background:linear-gradient(90deg,#123456,#abcdef)!important"));
        assert!(!html.contains("src=\"https://example.org/a.jpg"));
        assert!(html.contains("href=\"literust://accounts\" aria-label=\"Локальный профиль\""));
        data.background_style.mode = 0;
        assert!(render(&data, false).contains("src=\"https://example.org/a.jpg"));
    }
    #[test]
    fn selected_provider_is_rendered() {
        let data = BrowserData {
            profile: std::rc::Rc::new(crate::storage::ProfileData {
                search_engine: crate::navigation::SearchEngine::Yandex,
                ..Default::default()
            }),
            ..BrowserData::default()
        };
        let html = render(&data, false);
        assert!(html.contains("Поиск · Яндекс"));
        assert!(html.contains("homeSend({action:'navigate',value:q})"));
        assert!(html.contains("Поиск · Яндекс"));
        assert!(!html.contains("__SEARCH_"));
    }
    #[test]
    fn default_services_and_signin() {
        let html = render(&BrowserData::default(), false);
        assert_eq!(html.matches("class=\"shortcut\"").count(), 4);
        assert!(html.contains("class=\"sign-in profile-avatar\" href=\"literust://accounts\""));
        assert!(html.contains("Поиск · Google"));
    }
}
