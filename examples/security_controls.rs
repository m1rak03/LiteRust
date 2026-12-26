fn main() {
    let source = if std::env::args().nth(2).as_deref() == Some("dock") {
        include_str!("../ui/dock.html")
    } else {
        include_str!("../ui/toolbar.html")
    };
    let template = source.replace(
        "/* APPEARANCE_SCRIPT */",
        include_str!("../ui/appearance.js"),
    );
    let language = match std::env::args().nth(1).as_deref() {
        Some("en") => literust_browser::storage::Language::En,
        _ => literust_browser::storage::Language::Ru,
    };
    let template = literust_browser::i18n::template(&template, language);
    print!(
        "{}",
        literust_browser::security::control_document(&template).unwrap()
    );
}
