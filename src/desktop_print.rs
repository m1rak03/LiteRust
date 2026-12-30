//! Print-panel document identity, printing, and PDF output.

#[cfg(windows)]
use super::windows_platform;
use super::{Browser, PdfLayout};

impl Browser {
    /// Opaque document identity for a print-panel session. A tab ID alone does
    /// not distinguish reloads, redirects or a recreated page WebView.
    pub(super) fn print_source(&self) -> Option<String> {
        let id = self.active_id();
        let page = self.pages.get(&id)?;
        if page.workspace != self.workspace_id() || page.loading || page.printing() {
            return None;
        }
        Some(format!(
            "{}:{}:{id}:{}:{}",
            self.print_window_instance,
            page.workspace,
            page.generation,
            page.navigation_serial.get()
        ))
    }

    pub(super) fn confirm_print_source(&self, expected: &str) -> bool {
        if self.print_source().as_deref() == Some(expected) {
            return true;
        }
        self.notice_localized(
            "Источник печати изменился. Заново откройте печать на нужной странице.",
        );
        false
    }

    pub(super) fn print_page(&self) {
        let Some(page) = self.pages.get(&self.active_id()) else {
            self.notice_localized(
                "Откройте нужную страницу, дождитесь загрузки и заново откройте печать.",
            );
            return;
        };
        if page.loading || page.printing() {
            self.notice_localized("Дождитесь завершения текущей операции.");
            return;
        }
        #[cfg(windows)]
        if windows_platform::print_preview(&page.view).is_ok() {
            return;
        }
        if page.view.print().is_err() {
            self.notice_localized("Не удалось открыть окно печати.");
        }
    }

    #[cfg(windows)]
    pub(super) fn print_pdf(
        &self,
        header: &str,
        footer: &str,
        captions: bool,
        backgrounds: bool,
        layout: PdfLayout,
    ) {
        let Some(page) = self.pages.get(&self.active_id()) else {
            return;
        };
        if page.loading || page.printing.get() {
            self.notice_localized("Дождитесь завершения текущей операции.");
            return;
        }
        if !(25..=200).contains(&layout.scale_percent) || layout.margin_mm > 40 {
            self.notice(self.ui_language.pick(
                "Недопустимый масштаб или поля PDF.",
                "Invalid PDF scale or margins.",
            ));
            return;
        }
        if header.contains('\0')
            || footer.contains('\0')
            || header.len() > 1024
            || footer.len() > 1024
        {
            self.notice_localized("Сократите текст колонтитулов.");
            return;
        }
        let result = windows_platform::choose_pdf(&page.view).and_then(|path| {
            if let Some(path) = path {
                windows_platform::print_pdf(
                    &page.view,
                    path,
                    windows_platform::PdfOptions {
                        header,
                        footer,
                        captions,
                        backgrounds,
                        layout,
                    },
                    page.printing.clone(),
                    self.proxy.clone(),
                )?;
            }
            Ok(())
        });
        if page.printing() {
            self.sync_toolbar();
        }
        if let Err(err) = result {
            self.notice(&format!(
                "{}: {err}",
                self.ui_language
                    .pick("Не удалось сохранить PDF", "Unable to save PDF")
            ));
        }
    }

    #[cfg(not(windows))]
    pub(super) fn print_pdf(
        &self,
        _header: &str,
        _footer: &str,
        _captions: bool,
        _backgrounds: bool,
        _layout: PdfLayout,
    ) {
        self.print_page();
    }
}
