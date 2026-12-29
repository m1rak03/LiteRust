//! Read-only observer of ordinary cold startup on the normal owner queue.
//! No controller creation, command injection, input, focus request, navigation
//! or product instrumentation. Generation proves the actual call order of the
//! two successful controller factories; not their HTTP/paint completion order.
use super::{
    cold_restore_contract::{self as contract, Events, ObservedPage, OwnerEvent, PageStamp},
    cold_restore_seed, *,
};
use windows::core::Interface;

pub(super) fn hosted() -> bool {
    // Reuse the established exact hosted preview guard, not a user's PC.
    super::lab_many::hosted()
        && env::var("LITERUST_WF_COLD_RESTORE").as_deref() == Ok("1")
        && !env::vars_os().any(|(key, _)| {
            matches!(
                key.to_string_lossy().to_ascii_lowercase().as_str(),
                "http_proxy" | "https_proxy" | "all_proxy" | "no_proxy" | "ftp_proxy"
            )
        })
}

const HOME_READY: &str = r#"(() => {
    if (document.readyState !== 'complete' || location.href !== 'about:blank' ||
        !document.querySelector('#clock') || !Array.isArray(window.homeState?.tiles) ||
        window.homeState.tiles.length !== 0) return false;
    const remote = s => /^(?:https?:|\/\/)/i.test(s);
    return ![...document.querySelectorAll('img[src],script[src],link[href],iframe[src],source[src],video[src],audio[src]')].some(e => remote(e.getAttribute('src') || e.getAttribute('href'))) &&
           !performance.getEntriesByType('resource').some(e => remote(e.name));
})()"#;

#[derive(Clone, Copy)]
pub(super) enum Stage {
    Initial,
    ActiveHome,
    PeerHome,
    Quiet,
}

pub(super) fn plan() -> Vec<Step> {
    use Stage::*;
    [
        (
            "cold restore owner Ready and Initialize, active then peer actual controllers",
            Initial,
        ),
        (
            "exact active native Home document ready without external resources",
            ActiveHome,
        ),
        (
            "exact peer native Home document ready without external resources",
            PeerHome,
        ),
        (
            "same two live visible pages, 22 cold current tabs and one parked tab",
            Quiet,
        ),
    ]
    .into_iter()
    .map(|(label, stage)| (label, Op::ColdRestore(stage)))
    .collect()
}

#[derive(Default)]
pub(super) struct State {
    events: Events,
    pending: Option<PageStamp>,
    receipts: [Option<PageStamp>; 2],
    quiet_since: Option<Instant>,
}

impl State {
    pub(super) fn observe(&mut self, event: &AppEvent) {
        let e = match event {
            AppEvent::Ui(UiCommand::Ready) => OwnerEvent::Ready,
            AppEvent::InitializePages => OwnerEvent::Initialize,
            // The read-only test doesn't request any of these operations.
            AppEvent::Ui(
                UiCommand::Navigate { .. }
                | UiCommand::NewTab
                | UiCommand::NewWindow
                | UiCommand::NextWindow
                | UiCommand::SelectTab { .. }
                | UiCommand::CloseTab { .. }
                | UiCommand::MoveTab { .. }
                | UiCommand::Split { .. }
                | UiCommand::TabGroup { .. }
                | UiCommand::WorkspaceSwitch { .. }
                | UiCommand::Home
                | UiCommand::Back
                | UiCommand::Forward
                | UiCommand::Reload
                | UiCommand::WindowClose
                | UiCommand::Shortcut { .. }
                | UiCommand::DiscardBackground
                | UiCommand::SampleResources
                | UiCommand::PerformanceLabSample(_),
            )
            | AppEvent::Popup { .. }
            | AppEvent::ExternalUrl(_)
            | AppEvent::DownloadStarted { .. } => OwnerEvent::Unexpected,
            AppEvent::Page {
                tab_id,
                generation,
                url,
                ..
            } if !self.events.complete()
                || !matches!(
                    (*tab_id, *generation),
                    (contract::ACTIVE_ID, 1) | (contract::PEER_ID, 2)
                )
                || !(url.is_empty()
                    || url == "about:blank"
                    || url.starts_with("data:text/html")) =>
            {
                OwnerEvent::Unexpected
            }
            _ => return,
        };
        self.events.observe(e);
    }

    fn live_cohort(b: &Browser) -> Result<[PageStamp; 2]> {
        if b.private_mode
            || b.workspace_id() != 0
            || b.appearance_open
            || b.close_requested
            || !cold_restore_seed::metadata_matches(&b.data)
        {
            return Err("Cold restore changed its isolated logical metadata or owner".into());
        }
        let mut observed = Vec::with_capacity(2);
        let mut controllers = Vec::with_capacity(2);
        for (&tab, page) in &b.pages {
            let controller = page.view.controller();
            let pointer = controller.as_raw();
            if pointer.is_null() || controllers.contains(&pointer) {
                return Err("Missing or aliased real WebView2 controller".into());
            }
            controllers.push(pointer);
            let mut visible = windows::core::BOOL::default();
            unsafe {
                controller.IsVisible(&mut visible)?;
            }
            observed.push(ObservedPage {
                stamp: PageStamp {
                    window: b.print_window_instance,
                    tab,
                    generation: page.generation,
                    navigation: page.navigation_serial.get(),
                    workspace: page.workspace,
                },
                foreground: page.foreground,
                visible: visible.as_bool(),
                internal: page.allow_internal_navigation.get()
                    && b.data
                        .tab_in_workspace(page.workspace, tab)
                        .is_some_and(|t| t.url == NEW_TAB),
            });
        }
        contract::cohort(
            b.print_window_instance,
            b.active_id(),
            b.next_generation,
            &observed,
        )
        .ok_or_else(|| {
            "Cold restore did not create exactly the selected then peer controllers".into()
        })
    }

    fn home_receipt(&mut self, b: &Browser, stamp: PageStamp, io: &mut Io) -> Result<bool> {
        let p = b.pages.get(&stamp.tab).ok_or("Missing Home controller")?;
        if p.loading || p.pending_html_navigation.get() {
            if self.pending.is_some() {
                return Err("Home navigation restarted while reading its receipt".into());
            }
            return Ok(false);
        }
        if self
            .pending
            .replace(stamp)
            .is_some_and(|previous| previous != stamp)
        {
            return Err("Cold Home callback identity changed".into());
        }
        io.bind((stamp.window, stamp.tab, stamp.generation, stamp.navigation))?;
        let Some(value) = io.evaluate(&p.view, HOME_READY)? else {
            return Ok(false);
        };
        let actual = Self::live_cohort(b)?
            .into_iter()
            .find(|page| page.tab == stamp.tab)
            .ok_or("Cold Home receipt missing")?;
        if self.pending != Some(stamp) || !contract::receipt_matches(stamp, actual, true) {
            return Err("Cold Home callback no longer matches exact owner".into());
        }
        if value != Value::Bool(true) {
            return Ok(false);
        }
        self.pending = None;
        Ok(true)
    }

    pub(super) fn advance(
        &mut self,
        stage: Stage,
        windows: &[Browser],
        io: &mut Io,
        log: &mut fs::File,
    ) -> Result<bool> {
        if self.events.failed() {
            return Err("Unexpected owner event in passive cold restore fixture".into());
        }
        let [b] = windows else {
            return Err("Unexpected extra or missing cold restore window".into());
        };
        if !b.ready || b.initial_page_pending {
            return if matches!(stage, Stage::Initial) {
                Ok(false)
            } else {
                Err("Cold owner lost readiness".into())
            };
        }
        if !self.events.complete() {
            return Err("Missing or reordered cold Ready and Initialize owner events".into());
        }
        let stamps = Self::live_cohort(b)?;
        for (receipt, current) in self.receipts.iter().zip(stamps) {
            if receipt.is_some_and(|old| old != current) {
                return Err("Cold restore changed a previously verified document".into());
            }
        }
        match stage {
            Stage::Initial => Ok(true),
            Stage::ActiveHome | Stage::PeerHome => {
                let index = usize::from(matches!(stage, Stage::PeerHome));
                if self.home_receipt(b, stamps[index], io)? {
                    self.receipts[index] = Some(stamps[index]);
                    Ok(true)
                } else {
                    Ok(false)
                }
            }
            Stage::Quiet => {
                if self.receipts != stamps.map(Some)
                    || self.pending.is_some()
                    || b.pages
                        .values()
                        .any(|page| page.loading || page.pending_html_navigation.get())
                {
                    return Err("Cold restore missing a matched native Home receipt".into());
                }
                // Observe a bounded extra owner interval, never sleep/block the
                // queue or claim that any arbitrary future prewarm is impossible.
                if self.quiet_since.get_or_insert_with(Instant::now).elapsed()
                    < Duration::from_millis(500)
                {
                    return Ok(false);
                }
                writeln!(log, "COLD_RESTORE tabs=24 pinned=2 parked=1 active=24:1 peer=5:2 next=3 live=2 visible=2 home_receipts=2 owner_ready=1 owner_initialize=1")?;
                Ok(true)
            }
        }
    }
}
