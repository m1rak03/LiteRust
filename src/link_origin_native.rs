//! Only WebView2's custom native command can open an attributed tab.
//! A popup, page IPC, or merely displaying a context menu never creates an edge.
use crate::link_menu_probe::{note, Stage};
use crate::{history_runtime, AppEvent, Browser, BrowserProxy};
use literust_browser::{
    link_lineage::{eligible_target, Lineage, MenuClock},
    navigation_context::{Document, Scope, TabKey},
    storage::Language,
    tab_groups::Color,
};
use serde::{Deserialize, Serialize};
use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::{Rc, Weak},
};
use webview2_com::{
    ContextMenuRequestedEventHandler, CustomItemSelectedEventHandler,
    Microsoft::Web::WebView2::Win32::*,
};
use windows::core::{Interface, Result, BOOL, PCWSTR};
use wry::{WebView, WebViewExtWindows};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Gate {
    doc: Document,
    activation: u64,
    language: Language,
}

#[derive(Default)]
pub(crate) struct State {
    epoch: u64,
    gate: Rc<Cell<Option<Gate>>>,
    activation: Cell<u64>,
    edges: RefCell<Lineage>,
}
impl State {
    pub fn boundary(&mut self) {
        self.gate.set(None);
        self.edges.get_mut().clear();
        self.epoch = self.epoch.saturating_add(1);
    }
    fn update(&self, doc: Option<Document>, language: Language) {
        if self.gate.get().map(|g| (g.doc, g.language)) == doc.map(|d| (d, language)) {
            return;
        }
        let seq = self.activation.get().saturating_add(1);
        self.activation.set(seq);
        self.gate
            .set(doc.filter(|_| seq != u64::MAX).map(|doc| Gate {
                doc,
                activation: seq,
                language,
            }));
    }
}

pub(crate) struct Selected {
    gate: Gate,
    serial: u64,
    target: String,
}
impl std::fmt::Debug for Selected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Selected(<redacted>)")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Preview {
    window: String,
    epoch: String,
    selected: String,
    members: Vec<String>,
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum ToolbarCommand {
    ConfirmLinkGroup {
        preview: Preview,
        title: String,
        color: Color,
    },
}

// The state owns the core; both native handlers have only Weak references to it.
// A menu holds one short-lived destination until selection or dismissal.
struct Callbacks {
    core: ICoreWebView2,
    env: ICoreWebView2Environment9,
    allowed: Rc<Cell<Option<Gate>>>,
    navigation: Rc<Cell<u64>>,
    history: Weak<RefCell<history_runtime::Runtime>>,
    clock: MenuClock,
    tab: u64,
    view: u64,
    proxy: BrowserProxy,
}
impl Callbacks {
    fn allowed(&self) -> Option<Gate> {
        self.allowed.get().filter(|g| {
            g.doc.tab.tab == self.tab
                && g.doc.view == self.view
                && g.doc.navigation == self.navigation.get()
        })
    }
    // WebView2 properties only. No script injection, text, DOM, referrer, or new request.
    unsafe fn source(&self) -> Option<String> {
        let url = history_runtime::read_native_string(8192, |p| self.core.Source(p))?;
        self.history
            .upgrade()?
            .try_borrow()
            .ok()?
            .verified_scroll_source(&url)
            .then_some(url)
    }
    unsafe fn request(
        this: &Rc<Self>,
        sender: Option<ICoreWebView2>,
        args: Option<ICoreWebView2ContextMenuRequestedEventArgs>,
    ) -> std::result::Result<(), Stage> {
        let serial = this.clock.begin().ok_or(Stage::ClockClosed)?; // even a non-link menu supersedes an older selection
        let gate = this.allowed().ok_or(Stage::GateClosed)?;
        if sender.as_ref() != Some(&this.core) {
            return Err(Stage::SenderMismatch);
        }
        let args = args.ok_or(Stage::MissingTarget)?;
        let target = args.ContextMenuTarget().map_err(|_| Stage::MissingTarget)?;
        let (mut main, mut editable, mut link) =
            (BOOL::default(), BOOL::default(), BOOL::default());
        target
            .IsRequestedForMainFrame(&mut main)
            .map_err(|_| Stage::UnreadableFlags)?;
        target
            .IsEditable(&mut editable)
            .map_err(|_| Stage::UnreadableFlags)?;
        target
            .HasLinkUri(&mut link)
            .map_err(|_| Stage::UnreadableFlags)?;
        if !main.as_bool() {
            // Observation only. In particular, equal page/frame URIs must
            // never override WebView2's negative main-frame classification.
            crate::link_menu_probe::observe_not_main(link.as_bool(), editable.as_bool(), || {
                [
                    history_runtime::read_native_string(256, |p| this.core.Source(p)),
                    history_runtime::read_native_string(256, |p| target.PageUri(p)),
                    history_runtime::read_native_string(256, |p| target.FrameUri(p)),
                    if link.as_bool() {
                        history_runtime::read_native_string(256, |p| target.LinkUri(p))
                    } else {
                        None
                    },
                ]
            });
            return Err(Stage::NotMain);
        }
        if editable.as_bool() {
            return Err(Stage::Editable);
        }
        if !link.as_bool() {
            return Err(Stage::NotLink);
        }
        let source = this.source().ok_or(Stage::UnverifiedSource)?;
        let page = history_runtime::read_native_string(8192, |p| target.PageUri(p))
            .ok_or(Stage::UnreadableTargetUri)?;
        let dest = history_runtime::read_native_string(8192, |p| target.LinkUri(p))
            .ok_or(Stage::UnreadableTargetUri)?;
        if !eligible_target(
            main.as_bool(),
            editable.as_bool(),
            link.as_bool(),
            &page,
            &source,
            &dest,
        ) {
            return Err(Stage::IneligibleTarget);
        }
        let label: Vec<u16> = gate
            .language
            .pick(
                "Открыть ссылку с привязкой к этой странице",
                "Open link as a related tab",
            )
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let item = this
            .env
            .CreateContextMenuItem(
                PCWSTR(label.as_ptr()),
                None,
                COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND,
            )
            .map_err(|_| Stage::ItemSetupFailed)?;
        let mut command_id = 0;
        item.CommandId(&mut command_id)
            .map_err(|_| Stage::ItemSetupFailed)?;
        let weak = Rc::downgrade(this);
        let selected = Cell::new(Some(Selected {
            gate,
            serial,
            target: dest,
        }));
        let mut token = 0;
        item.add_CustomItemSelected(
            &CustomItemSelectedEventHandler::create(Box::new(move |sender, _| {
                if let (Some(this), Some(selected), Some(item)) =
                    (weak.upgrade(), selected.take(), sender)
                {
                    let mut observed = 0;
                    if item.CommandId(&mut observed).is_ok()
                        && observed == command_id
                        && this.clock.current(selected.serial)
                        && this.allowed() == Some(selected.gate)
                        && this.source().is_some()
                    {
                        this.proxy
                            .send_event(AppEvent::NativeLinkSelected(selected));
                    }
                }
                Ok(())
            })),
            &mut token,
        )
        .map_err(|_| Stage::ItemSetupFailed)?;
        let menu = args.MenuItems().map_err(|_| Stage::ItemSetupFailed)?;
        let mut n = 0;
        menu.Count(&mut n).map_err(|_| Stage::ItemSetupFailed)?;
        // Do not set Handled or replace / invoke a built-in command.
        menu.InsertValueAtIndex(n, &item)
            .map_err(|_| Stage::AppendFailed)
    }
}
pub(crate) struct Guard {
    core: ICoreWebView2_11,
    cb: Rc<Callbacks>,
    token: i64,
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.cb.clock.detach();
        unsafe {
            let _ = self.core.remove_ContextMenuRequested(self.token);
        }
    }
}
impl Guard {
    pub fn install(
        view: &WebView,
        state: &State,
        history: &Rc<RefCell<history_runtime::Runtime>>,
        navigation: &Rc<Cell<u64>>,
        tab: u64,
        generation: u64,
        proxy: BrowserProxy,
    ) -> Result<Self> {
        note(Stage::InstallStarted);
        let base = view.webview();
        let core = base.cast::<ICoreWebView2_11>()?;
        let cb = Rc::new(Callbacks {
            core: base,
            env: view.environment().cast()?,
            allowed: state.gate.clone(),
            history: Rc::downgrade(history),
            navigation: navigation.clone(),
            clock: MenuClock::default(),
            tab,
            view: generation,
            proxy,
        });
        let weak = Rc::downgrade(&cb);
        let mut token = 0;
        unsafe {
            core.add_ContextMenuRequested(
                &ContextMenuRequestedEventHandler::create(Box::new(move |sender, args| {
                    if let Some(cb) = weak.upgrade() {
                        note(
                            Callbacks::request(&cb, sender, args)
                                .err()
                                .unwrap_or(Stage::Appended),
                        );
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }
        note(Stage::Installed);
        Ok(Self { core, cb, token })
    }
}
impl Browser {
    fn lineage_scope(&self) -> Option<Scope> {
        (self.link_origin.epoch != u64::MAX).then_some(())?;
        Scope::normal(
            self.print_window_instance,
            self.workspace_id(),
            self.link_origin.epoch,
            self.private_mode,
            self.data.browser_settings.history_enabled,
        )
    }
    fn lineage_document(&self, verify_visible: bool) -> Option<Document> {
        let scope = self.lineage_scope()?;
        if !self.ready
            || self.close_requested
            || self.restart_requested
            || self.appearance_open
            || self.panel.is_some()
            || self.window.is_minimized()
            || !crate::windows_platform::is_foreground_window(&self.window)
            || self.office.blocked()
        {
            return None;
        }
        let tab = self.active_id();
        let page = self.pages.get(&tab)?;
        if page.workspace != self.workspace_id()
            || page.loading
            || !page.foreground
            || page.allow_internal_navigation.get()
            || page._link_menu.is_none()
            || page.navigation_serial.get() == 0
            || !page
                .history
                .try_borrow()
                .ok()?
                .verified_scroll_source(self.current_url())
        {
            return None;
        }
        if verify_visible {
            let mut visible = BOOL::default();
            unsafe {
                page.view.controller().IsVisible(&mut visible).ok()?;
            }
            if !visible.as_bool() {
                return None;
            }
        }
        Some(Document {
            tab: TabKey { scope, tab },
            view: page.generation,
            navigation: page.navigation_serial.get(),
        })
    }
    pub(super) fn sync_lineage(&self) {
        self.link_origin
            .update(self.lineage_document(false), self.ui_language);
        if self.link_origin.edges.borrow().is_empty() {
            return;
        }
        self.link_origin
            .edges
            .borrow_mut()
            .retain(&self.data.tabs.iter().map(|t| t.id).collect::<Vec<_>>());
    }
    pub(super) fn open_link_selected(&mut self, selected: Selected) {
        let Some(doc) = self.lineage_document(true) else {
            return;
        };
        if doc != selected.gate.doc
            || self.link_origin.gate.get() != Some(selected.gate)
            || !crate::valid_web_url(&selected.target)
        {
            return;
        }
        let Some(guard) = self
            .pages
            .get(&doc.tab.tab)
            .and_then(|p| p._link_menu.as_ref())
        else {
            return;
        };
        if !guard.cb.clock.consume(selected.serial) || unsafe { guard.cb.source() }.is_none() {
            return;
        }
        // One receipt per native item. The active tab may legitimately change as the child opens.
        let child = self.create_tab(Some(&selected.target));
        self.link_origin.edges.borrow_mut().record(
            selected.gate.doc,
            Some(doc),
            child.map(|tab| TabKey {
                scope: doc.tab.scope,
                tab,
            }),
        );
        self.sync_toolbar();
    }
    pub(super) fn toolbar_link_previews(&self) -> impl Fn(u64) -> Option<Preview> + '_ {
        // One lazy strip for one synchronous toolbar tab iteration. No state
        // is read until a known edge actually needs it, and no cache survives
        // the caller's sync. The confirmation path below always reads anew.
        let strip = OnceCell::new();
        move |id| self.link_preview_with_strip(id, &strip)
    }
    pub(super) fn link_preview(&self, id: u64) -> Option<Preview> {
        self.link_preview_with_strip(id, &OnceCell::new())
    }
    fn link_preview_with_strip(
        &self,
        id: u64,
        cached_strip: &OnceCell<Option<Vec<u64>>>,
    ) -> Option<Preview> {
        let scope = self.lineage_scope()?;
        if !self
            .link_origin
            .edges
            .borrow()
            .knows(TabKey { scope, tab: id })
        {
            return None;
        }
        let strip = cached_strip
            .get_or_init(|| {
                let strip = self.data.tabs.iter().map(|t| t.id).collect::<Vec<_>>();
                // The existing strip uses JS Numbers for tab ids. Never preview ambiguous labels.
                (!strip.iter().any(|&id| id > (1u64 << 53) - 1)).then_some(strip)
            })
            .as_ref()?;
        let members = self
            .link_origin
            .edges
            .borrow()
            .members(TabKey { scope, tab: id }, strip);
        if members.is_empty() {
            return None;
        }
        // Already precisely grouped: no duplicate confirmation or replay.
        if let Some(group) = self.data.tabs.iter().find(|t| t.id == id)?.group {
            if self
                .data
                .tabs
                .iter()
                .filter(|t| t.group == Some(group))
                .map(|t| t.id.to_string())
                .eq(members.iter().cloned())
            {
                return None;
            }
        }
        Some(Preview {
            window: self.print_window_instance.to_string(),
            epoch: self.link_origin.epoch.to_string(),
            selected: id.to_string(),
            members,
        })
    }
    pub(super) fn confirm_link_group(&mut self, preview: Preview, title: String, color: Color) {
        let selected = preview.selected.parse::<u64>().ok();
        if !self.ready
            || self.restart_requested
            || self.close_requested
            || self.office.blocked()
            || !crate::windows_platform::is_foreground_window(&self.window)
            || self.appearance_open
            || self.panel.is_some()
            || selected.and_then(|id| self.link_preview(id)).as_ref() != Some(&preview)
        {
            self.notice(self.ui_language.pick(
                "Состав вкладок изменился. Откройте список заново.",
                "The tabs changed. Reopen the list.",
            ));
            return;
        }
        let Some(ids) = preview
            .members
            .iter()
            .map(|id| id.parse().ok())
            .collect::<Option<Vec<u64>>>()
        else {
            return;
        };
        self.handle(crate::UiCommand::TabGroup {
            operation: crate::tab_groups::Operation::Create { ids, title, color },
        });
    }
}
