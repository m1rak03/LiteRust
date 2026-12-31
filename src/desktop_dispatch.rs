//! Dispatch of typed native events to their owning browser windows.

use super::*;

pub(super) fn dispatch_window_browser_event<'a>(
    browser: &mut Browser,
    mut peers: impl Iterator<Item = &'a Browser>,
    event: AppEvent,
) {
    // A VPN change can interrupt active transfers or restart the process.
    // Refuse before mutation if a download or print is busy in ANY window.
    if matches!(&event, AppEvent::Ui(UiCommand::VpnApply { .. }))
        && (browser.office.blocked()
            || browser.pages.values().any(LivePage::busy)
            || peers.any(|peer| peer.office.blocked() || peer.pages.values().any(LivePage::busy)))
    {
        browser.notice(browser.ui_language.pick(
            "Завершите загрузки и печать во всех окнах перед изменением VPN.",
            "Finish downloads and printing in all windows before changing the VPN.",
        ));
        browser.sync_toolbar();
        return;
    }
    dispatch_browser_event(browser, event);
}

pub(super) fn dispatch_browser_event(browser: &mut Browser, event: AppEvent) {
    match event {
        #[cfg(windows)]
        AppEvent::PencilCommand(command) => browser.pencil_command(command),
        #[cfg(windows)]
        AppEvent::PencilEvent(event) => browser.pencil_event(event),
        #[cfg(windows)]
        AppEvent::NativeLinkSelected(request) => browser.open_link_selected(request),
        #[cfg(windows)]
        AppEvent::ConfirmLinkGroup {
            preview,
            title,
            color,
        } => browser.confirm_link_group(preview, title, color),
        #[cfg(windows)]
        AppEvent::HeadingCommand(command) => browser.heading_command(command),
        #[cfg(windows)]
        AppEvent::HeadingReply(reply) => browser.heading_reply(reply),
        #[cfg(windows)]
        AppEvent::ExternalUrl(url) => browser.new_tab(Some(&url)),
        #[cfg(windows)]
        AppEvent::OfficePdfReaderStatus { id, status } => browser.office_reader_status(id, status),
        #[cfg(windows)]
        AppEvent::OfficePdfReaderTimeout { id } => browser.office_reader_timeout(id),
        AppEvent::OfficeCloseChecked {
            window_review,
            session,
            tab,
            allowed,
        } => browser.office_close_checked(session, tab, window_review, allowed),
        AppEvent::InitializePages => {
            if std::mem::take(&mut browser.initial_page_pending) {
                if browser.pages.is_empty() {
                    browser.show_active();
                }
                let id = browser.active_id();
                if let Some(page) = browser.pages.get(&id) {
                    startup_trace::phase(StartupPhase::PageControllerReady);
                    browser.first_document = Some((id, page.generation));
                }
            }
        }
        #[cfg(windows)]
        AppEvent::LiveRevisitCdp(reply) => browser.live_revisit_reply(reply),
        AppEvent::CheckpointCopy(command) => browser.copy_command(command),
        AppEvent::Ui(cmd) => {
            #[cfg(windows)]
            let selected = browser.prepare_explicit_revisit(&cmd);
            browser.handle(cmd);
            #[cfg(windows)]
            browser.finish_explicit_revisit(selected);
        }
        AppEvent::SuggestionsReady(results) => browser.suggestions_ready(results),
        AppEvent::ProfilesScanned { revision, result } => {
            browser.on_profiles_scanned(revision, result)
        }
        AppEvent::InternalCommand {
            tab_id,
            generation,
            navigation_serial,
            command,
        } => {
            if browser.matching_view(tab_id, generation) {
                match command {
                    UiCommand::CancelHomeSuggest { request } => {
                        // Cancellation may arrive after changing focus. Match the
                        // original trusted source, not a different current document.
                        browser.cancel_home_suggestions(
                            request,
                            tab_id,
                            generation,
                            navigation_serial,
                        );
                    }
                    command => {
                        // Every trusted home command is document-scoped, not
                        // just suggestions. A queued save/search must not act on
                        // a newer document in the same reused tab/controller.
                        if browser.active_id() == tab_id
                            && browser.home_document() == Some((generation, navigation_serial))
                        {
                            browser.handle(command);
                        }
                    }
                }
            }
        }
        AppEvent::PageEvidenceCdp {
            nonce,
            stage,
            response,
        } => browser.page_evidence_cdp(nonce, stage, response),
        AppEvent::OfficeSelectionCaptured {
            request,
            document,
            evidence,
        } => browser.office_selection_captured(request, document, evidence),
        AppEvent::TranslationSelected {
            document,
            request,
            text,
        } => {
            if request == browser.translation_request
                && browser.panel.as_deref() == Some("tools")
                && browser.translation_document() == Some(document)
            {
                browser.translation_preview(text.as_deref(), Some(document));
                browser.translation_selection = text.map(|text| (document, text));
            }
        }
        AppEvent::WindowCloseReading {
            serial,
            site,
            reading,
        } => browser.window_close_reading(serial, site, reading),
        AppEvent::SmartCloseAssessed { ticket, form } => browser.smart_close_assessed(ticket, form),
        AppEvent::CheckpointRefreshAssessed { request, clean } => {
            browser.finish_checkpoint_refresh(request, clean)
        }
        AppEvent::CheckpointScroll { ticket, position } => {
            browser.checkpoint_scroll_result(ticket, position)
        }
        AppEvent::ReleaseAssessed { request, position } => {
            browser.apply_release_result(request, position)
        }
        #[cfg(windows)]
        AppEvent::ResourcesMeasured(sample) => browser.display_resources(&sample),
        #[cfg(windows)]
        AppEvent::SavePageFinished { saved, cancelled } => {
            if saved {
                browser.notice_localized("Страница сохранена.");
            } else if !cancelled {
                browser.notice_localized("WebView2 не смог сохранить страницу.");
            }
            browser.enforce_page_budget();
            browser.sync_toolbar();
        }
        #[cfg(windows)]
        AppEvent::OfficePreviewReady { request, revision } => {
            browser.office_preview_ready(request, revision)
        }
        #[cfg(windows)]
        AppEvent::OfficePreviewVerified { request, revision } => {
            browser.office_preview_verified(request, revision)
        }
        #[cfg(windows)]
        AppEvent::OfficePreviewTimeout { request, revision } => {
            browser.office_preview_timeout(request, revision)
        }
        #[cfg(windows)]
        AppEvent::OfficePdfFinished { request, success } => {
            browser.office_pdf_finished(request, success)
        }
        #[cfg(windows)]
        AppEvent::PdfFinished { path, success } => {
            browser.enforce_page_budget();
            browser.sync_toolbar();
            if success {
                browser.notice(&format!(
                    "{}: {}",
                    browser.ui_language.pick("PDF сохранён", "PDF saved"),
                    path.display()
                ));
            } else {
                browser.notice_localized("WebView2 не смог сохранить PDF.");
            }
        }
        AppEvent::VpnProbed { worker_id, result } => {
            if browser.vpn_worker_id != Some(worker_id) || !browser.vpn_probing {
                return;
            }
            browser.vpn_worker_id = None;
            browser.vpn_probing = false;
            browser.vpn_probe = if !browser.vpn_running
                || (browser.vpn_vault.system_scope && !browser.system_vpn_running())
            {
                "VPN остановился".into()
            } else {
                match result {
                    Ok(ms) => format!("HTTPS через VPN подтверждён: {ms} мс"),
                    Err(message) => message.into(),
                }
            };
            browser.sync_toolbar();
        }
        AppEvent::VpnImported { worker_id, result } => {
            if browser.vpn_worker_id != Some(worker_id) || !browser.vpn_importing {
                return;
            }
            browser.vpn_worker_id = None;
            browser.vpn_importing = false;
            match result {
                Ok(nodes) => {
                    let active = browser.vpn_vault.enabled;
                    let next = if active {
                        if !browser.vpn_running || browser.private_mode {
                            browser.vpn_import_failed("Импорт недоступен в этом режиме VPN");
                            browser.sync_toolbar();
                            return;
                        }
                        match literust_browser::vpn_hot::append_while_active(
                            &browser.vpn_vault,
                            nodes,
                        ) {
                            Ok(next) => next,
                            Err(message) => {
                                browser.vpn_import_failed(message);
                                browser.sync_toolbar();
                                return;
                            }
                        }
                    } else {
                        vpn::Vault {
                            nodes,
                            enabled: false,
                            selected: 0,
                            system_scope: browser.vpn_vault.system_scope,
                        }
                    };
                    let previous =
                        std::mem::replace(&mut browser.vpn_vault, std::rc::Rc::new(next));
                    #[cfg(windows)]
                    if literust_browser::vpn_platform::save(&profile_root(), &browser.vpn_vault)
                        .is_err()
                    {
                        browser.vpn_vault = previous;
                        browser.vpn_import_failed("Не удалось сохранить VPN-ключи");
                    } else if active {
                        browser.notice_localized("Список VPN обновлён. Выберите сервер для переключения без перезапуска.");
                    } else {
                        browser.notice_localized("Серверы импортированы и защищены учётной записью Windows. Выберите сервер и подключитесь.");
                    }
                    #[cfg(not(windows))]
                    {
                        browser.vpn_vault = previous;
                        browser.vpn_import_failed("VPN-хаб доступен в Windows-сборке");
                    }
                }
                Err(message) => browser.vpn_import_failed(message),
            }
            browser.sync_toolbar();
        }
        #[cfg(windows)]
        AppEvent::PageFocused { tab_id, generation } => {
            if browser.panel.as_deref() == Some("vpn")
                && browser.pages.get(&tab_id).is_some_and(|p| {
                    p.generation == generation && windows_platform::has_page_focus(&p.view)
                })
            {
                let _ = browser.toolbar.evaluate_script("window.openPanel?.(null);");
            }
            if browser.ready
                && !browser.appearance_open
                && browser.pages.get(&tab_id).is_some_and(|page| {
                    page.generation == generation && windows_platform::has_page_focus(&page.view)
                })
            {
                if let Some(pane) = browser.data.split.and_then(|split| split.pane(tab_id)) {
                    browser.focus_split_pane(pane);
                }
            }
        }
        AppEvent::HistoryMode(request) => browser.history_mode_request = Some(request),
        AppEvent::HistoryVisit {
            tab_id,
            generation,
            workspace,
            navigation_serial,
            token,
            id,
        } => {
            browser.visit_history_node(tab_id, generation, workspace, navigation_serial, token, id);
        }
        #[cfg(windows)]
        AppEvent::NativeHistoryStarted {
            tab_id,
            generation,
            serial,
        } => browser.native_history_started(tab_id, generation, serial),
        #[cfg(windows)]
        AppEvent::NativeHistoryGap {
            tab_id,
            generation,
            serial,
        } => {
            if let Some(page) = browser.pages.get_mut(&tab_id).filter(|p| {
                p.generation == generation
                    && p.navigation_serial.get() == serial
                    && p.history.borrow().can_end_loading_hint()
            }) {
                page.loading = false;
                browser.sync_toolbar();
            }
        }
        #[cfg(windows)]
        AppEvent::ObservationInvalidated { tab_id, generation } => {
            if browser.active_id() == tab_id
                && browser.matching_view(tab_id, generation)
                && browser.panel.as_deref() == Some("tools")
            {
                browser.sync_toolbar();
            }
        }
        #[cfg(windows)]
        AppEvent::NativeHistoryTitle {
            tab_id,
            generation,
            update,
        } => browser.native_history_title(tab_id, generation, update),
        #[cfg(windows)]
        AppEvent::NativeHistoryFinished {
            tab_id,
            generation,
            event,
        } => browser.native_history_finished(tab_id, generation, event),
        AppEvent::Page {
            tab_id,
            generation,
            url,
            loading,
        } => {
            browser.on_wry_page(tab_id, generation, url, loading);
        }
        AppEvent::Title {
            tab_id,
            generation,
            title,
        } => {
            #[cfg(windows)]
            if browser
                .pages
                .get(&tab_id)
                .is_some_and(|page| page._history_observer.is_some())
            {
                return;
            }
            browser.on_title(tab_id, generation, title);
        }
        AppEvent::Popup {
            tab_id,
            generation,
            url,
        } => browser.page_popup(tab_id, generation, &url),
        AppEvent::DownloadStarted { id, url, file } => browser.on_download_start(id, url, file),
        AppEvent::DownloadState {
            id,
            file,
            status,
            progress,
        } => browser.on_download_state(id, &file, status, progress),
        #[cfg(windows)]
        AppEvent::DownloadBytesChanged => {
            if browser.panel.as_deref() == Some("downloads-manager") {
                browser.sync_manager();
            }
        }
        #[cfg(windows)]
        AppEvent::PageAudioChanged { tab_id, generation } => {
            if browser.matching_view(tab_id, generation) {
                let now = std::time::Instant::now();
                browser.update_background_hints(now);
                browser.refresh_release_candidates();
                if browser.enforce_page_budget() {
                    browser.sync_toolbar();
                }
            }
        }
        #[cfg(windows)]
        AppEvent::DownloadLimit => {
            browser.notice_localized("Достигнут лимит одновременных загрузок.")
        }
    }
}
