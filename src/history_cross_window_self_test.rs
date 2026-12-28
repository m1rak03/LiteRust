//! Opt-in Windows acceptance harness, running against the normal event loop.
//! Never mutates browser state or builds fake HistoryVisit messages. Only one
//! genuine B click is parked across a confirmed A clear to reproduce ordering.
mod dialog;
use super::{
    history_tree_self_test::{mouse, poll_script, Probe},
    AppEvent, Browser, BrowserData, UiCommand, WindowId, HISTORY, NEW_TAB,
};
use dialog::{Evidence, Uri};
use std::{
    cell::Cell,
    env, fs,
    io::Write,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};
use tao::window::Window;
use webview2_com::{
    CoTaskMemPWSTR, Microsoft::Web::WebView2::Win32::COREWEBVIEW2_SCRIPT_DIALOG_KIND_CONFIRM,
    ScriptDialogOpeningEventHandler,
};
use windows::core::{IUnknown, Interface, PWSTR};
use wry::{WebView, WebViewBuilder, WebViewExtWindows};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
// Native WebView2 properties are CoTaskMem-owned, NUL-terminated UTF-16.
// The consumer can compare a bounded prefix without copying the value.
struct Text(CoTaskMemPWSTR<'static>);
impl Text {
    unsafe fn read(get: impl FnOnce(*mut PWSTR) -> windows::core::Result<()>) -> Option<Self> {
        let mut raw = PWSTR::null();
        let result = get(&mut raw);
        let owned = Self(raw.into());
        result.ok().map(|()| owned)
    }

    fn units(&self) -> Option<impl Iterator<Item = u16> + Clone + '_> {
        let bound = self.0.as_ref();
        let mut p = bound.as_pcwstr().0;
        if p.is_null() {
            return None;
        }
        // The returned iterator borrows self; it never steps past NUL.
        Some(std::iter::from_fn(move || unsafe {
            let unit = *p;
            if unit == 0 {
                None
            } else {
                p = p.add(1);
                Some(unit)
            }
        }))
    }
    fn uri(value: Option<Self>) -> Uri {
        match value {
            None => Uri::GetterFailed,
            Some(text) => text
                .units()
                .map(dialog::classify)
                .unwrap_or(Uri::MissingPointer),
        }
    }
}
const HOME: &str = "document.readyState==='complete' && !!document.getElementById('greeting') && !!document.getElementById('q')";
// A non-writable document-local button reference ties the subsequent click
// to this exact verified DOM, even if a controller's document is replaced.
const PROBE_A: &str = "(()=>{if(location.href!=='about:blank'||self!==top||frames.length!==0||document.readyState!=='complete')return false;const b=document.getElementById('clear-history');if(!b||b.disabled||typeof b.onclick!=='function')return false;Object.defineProperty(document,'__liteRustFixtureClearButton',{value:b});return true})()";
const CLEAR_MESSAGE: &str = "Удалить всю историю посещений LiteRust?";
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Stage {
    HomeA,
    At(usize),
    HomeB,
    Graph(usize),
    Pressed,
    AwaitClick,
    VerifyToolbar,
    AwaitClear,
    Empty(usize),
    Replay,
    Replayed,
    EmptyPress,
    EmptyRelease,
    Fresh,
}
pub(super) struct Fixture {
    start: Instant,
    log: fs::File,
    base: String,
    stage: Stage,
    ids: [u64; 4],
    owners: [Option<WindowId>; 2],
    original: [u64; 2],
    viewer: [u64; 2],
    tokens: [u64; 2],
    probe: Option<Probe>,
    pos: [f64; 2],
    mouse_done: Option<Rc<Cell<Option<bool>>>>,
    held: Option<AppEvent>,
    dialog: Rc<Cell<&'static str>>,
    click_result: Probe,
    evidence: Rc<Cell<Option<Evidence>>>,
    confirmation_token: Option<(i64, IUnknown)>,
    new_window_seen: bool,
    shown: [bool; 2],
}
impl Fixture {
    pub(super) fn from_args() -> Result<Option<Self>> {
        let args = env::args().skip(1).collect::<Vec<_>>();
        if !args
            .windows(2)
            .any(|a| a == ["--session-self-test", "history-cross-window"])
        {
            return Ok(None);
        }
        if args != ["--session-self-test", "history-cross-window"] {
            return Err("Extra fixture arguments refused".into());
        }
        let root = PathBuf::from(
            env::var_os("LITERUST_SESSION_TEST_ROOT").ok_or("Missing disposable root")?,
        );
        let tmp = fs::canonicalize(
            env::var_os("RUNNER_TEMP")
                .map(PathBuf::from)
                .unwrap_or_else(env::temp_dir),
        )?;
        let name = root
            .file_name()
            .and_then(|x| x.to_str())
            .ok_or("Invalid root")?;
        let suffix = name
            .strip_prefix("literust-history-cross-")
            .ok_or("Invalid fixture name")?;
        let nonce = env::var("LITERUST_HISTORY_TREE_NONCE")?;
        let port: u16 = env::var("LITERUST_HISTORY_TREE_PORT")?.parse()?;
        if !root.is_absolute()
            || port == 0
            || suffix.len() != 6
            || !suffix.bytes().all(|c| c.is_ascii_alphanumeric())
            || nonce.len() != 32
            || !nonce
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
            || root.canonicalize()? != tmp.join(name)
            || super::profile_root() != root.join("LiteRustBrowser")
            || root.read_dir()?.next().is_some()
            || env::vars_os().any(|(k, _)| {
                k.to_string_lossy()
                    .to_ascii_uppercase()
                    .starts_with("WEBVIEW2_")
            })
        {
            return Err("Expected a fresh isolated loopback-only native fixture".into());
        }
        let log = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(root.join("results.log"))?;
        // Suppress the first-run Accounts overlay only. The browser starts with no visits, roots, edges or peers.
        let mut data = BrowserData::default().clean();
        data.account_prompt_seen = true;
        data.save(&super::profile_root().join("browser-data.json"))?;
        Ok(Some(Self {
            start: Instant::now(),
            log,
            base: format!("http://127.0.0.1:{port}/{nonce}/"),
            stage: Stage::HomeA,
            ids: [0; 4],
            owners: [None; 2],
            original: [0; 2],
            viewer: [0; 2],
            tokens: [0; 2],
            probe: None,
            pos: [0.; 2],
            mouse_done: None,
            held: None,
            dialog: Rc::new(Cell::new("not-seen")),
            click_result: Default::default(),
            evidence: Default::default(),
            confirmation_token: None,
            new_window_seen: false,
            shown: [false; 2],
        }))
    }
    // WebView2 snapshots this setting at top-level navigation. Wry with_html
    // navigates during build; configure only the validated fixture's A toolbar
    // before its sole NavigateToString, with the original HTML and handlers.
    pub(super) fn build_a_toolbar<'a>(
        &mut self,
        builder: WebViewBuilder<'a>,
        window: &'a Window,
        html: &str,
    ) -> Result<WebView> {
        if self.stage != Stage::HomeA || self.owners[0].is_some() {
            return Err("Attempted to configure a second dialog fixture toolbar".into());
        }
        let toolbar = builder.build_as_child(window)?;
        unsafe {
            toolbar
                .webview()
                .Settings()?
                .SetAreDefaultScriptDialogsEnabled(false)?;
        }
        self.owners[0] = Some(window.id());
        toolbar.load_html(html)?;
        writeln!(
            self.log,
            "A toolbar: custom dialog mode set before first document navigation"
        )?;
        Ok(toolbar)
    }
    pub(super) fn fail(&mut self, error: Box<dyn std::error::Error>) -> ! {
        if self.stage == Stage::AwaitClear {
            // Never print renderer-controlled text, an address, or the nonce.
            let click = self
                .click_result
                .lock()
                .ok()
                .map(|v| match v.as_deref() {
                    None => "callback-pending",
                    Some("1") => "wrong-document",
                    Some("2") => "button-or-handler-unavailable",
                    Some("3") => "handler-returned",
                    _ => "unexpected-result",
                })
                .unwrap_or("unavailable");
            let _ = writeln!(
                self.log,
                "A clear: click={click}; dialog={}; evidence={:?}",
                self.dialog.get(),
                self.evidence.get()
            );
        }
        let _ = writeln!(self.log, "FAIL {:?}: {error}", self.stage);
        std::process::exit(1)
    }
    fn queue(b: &Browser, event: AppEvent) -> Result<()> {
        if !b.proxy.send_event(event) {
            return Err("Owner queue closed".into());
        }
        Ok(())
    }
    fn go(&self, b: &Browser, route: &str) -> Result<()> {
        Self::queue(
            b,
            AppEvent::Ui(UiCommand::Navigate {
                value: format!("{}{route}", self.base),
            }),
        )
    }
    fn confirmed_clear(&mut self, a: &Browser) -> Result<()> {
        // Exercise the real toolbar handler, including its native JS-confirm.
        // No JS replacement of confirm(), no global input or other controller.
        if self.owners[0] != Some(a.window.id()) || self.confirmation_token.is_some() {
            return Err("Clear requested on an unprimed or duplicate toolbar".into());
        }
        let view = a.toolbar.webview();
        let identity = view.cast::<IUnknown>()?;
        // Retain the identity with the registration, not inside its callback.
        let owner_id = identity.as_raw();
        let dialog = self.dialog.clone();
        let evidence = self.evidence.clone();
        let handler = ScriptDialogOpeningEventHandler::create(Box::new(move |sender, args| {
            if dialog.replace("inspecting") != "not-seen" {
                dialog.set("duplicate");
                return Ok(());
            }
            let Some(args) = args else {
                dialog.set("missing-event");
                return Ok(());
            };
            unsafe {
                let owner = sender
                    .as_ref()
                    .and_then(|s| s.cast::<IUnknown>().ok())
                    .is_some_and(|id| id.as_raw() == owner_id);
                let source = Text::uri(sender.and_then(|s| Text::read(|p| s.Source(p))));
                let event = Text::uri(Text::read(|p| args.Uri(p)));
                let mut kind = Default::default();
                let confirm = args
                    .Kind(&mut kind)
                    .ok()
                    .map(|()| kind == COREWEBVIEW2_SCRIPT_DIALOG_KIND_CONFIRM);
                let message = Text::read(|p| args.Message(p))
                    .and_then(|s| s.units().map(|u| u.eq(CLEAR_MESSAGE.encode_utf16())));
                let observed = Evidence {
                    owner,
                    source,
                    event,
                    confirm,
                    message,
                };
                evidence.set(Some(observed));
                if !observed.permits() {
                    dialog.set("rejected");
                    return Ok(());
                }
                if args.Accept().is_ok() {
                    dialog.set("accepted");
                } else {
                    dialog.set("accept-failed");
                }
            }
            Ok(())
        }));
        let mut token = 0;
        unsafe {
            view.add_ScriptDialogOpening(&handler, &mut token)?;
        }
        self.confirmation_token = Some((token, identity));
        writeln!(
            self.log,
            "A toolbar: owner-matched dialog handler installed; owner focused={}",
            a.window.is_focused()
        )?;
        let result = self.click_result.clone();
        a.toolbar.evaluate_script_with_callback(
            "(()=>{if(location.href!=='about:blank'||self!==top||frames.length!==0||document.readyState!=='complete')return 1;const b=document.getElementById('clear-history');if(!b||b.disabled||document.__liteRustFixtureClearButton!==b||typeof b.onclick!=='function')return 2;b.click();return 3})()",
            move |value| {
                if let Ok(mut slot) = result.lock() { *slot = Some(value); }
            },
        )?;
        Ok(())
    }
    pub(super) fn before_dispatch(
        &mut self,
        windows: &[Browser],
        window: WindowId,
        event: AppEvent,
    ) -> Result<Option<AppEvent>> {
        match &event {
            AppEvent::Ui(UiCommand::NewWindow) => {
                if self.stage != Stage::HomeB
                    || self.owners[0] != Some(window)
                    || self.new_window_seen
                {
                    return Err("Wrong new-window command owner/order".into());
                }
                self.new_window_seen = true;
            }
            AppEvent::Ui(UiCommand::ShowHistory) => {
                let Stage::Graph(i) = self.stage else {
                    return Err("Unexpected ShowHistory".into());
                };
                if self.owners[i] != Some(window) || self.shown[i] {
                    return Err("Wrong history command owner/order".into());
                }
                self.shown[i] = true;
            }
            AppEvent::HistoryVisit {
                tab_id,
                generation,
                workspace,
                navigation_serial,
                token,
                id,
            } => {
                let b = windows.get(1).ok_or("Missing second window")?;
                let page = b.pages.get(tab_id).ok_or("Missing source controller")?;
                if self.owners[1] != Some(window)
                    || *tab_id != self.viewer[1]
                    || *generation != page.generation
                    || *workspace != page.workspace
                    || *id != self.ids[0]
                    || *token != self.tokens[1]
                {
                    return Err("Selection did not come from the expected B graph".into());
                }
                if self.stage == Stage::AwaitClick && self.held.is_none() {
                    if page.navigation_serial.get() != *navigation_serial
                        || page.history_shell_delivered.get() != Some(*token)
                    {
                        return Err("Initial selection did not match its displayed document".into());
                    }
                    self.held = Some(event);
                    self.stage = Stage::VerifyToolbar;
                    writeln!(self.log, "Held genuine controller-local B graph click")?;
                    return Ok(None);
                } else if self.stage == Stage::Replay
                    && self.held.is_none()
                    && page
                        .history_shell_delivered
                        .get()
                        .is_some_and(|current| current != *token)
                {
                    self.stage = Stage::Replayed;
                } else {
                    return Err(
                        "Unexpected duplicate, wrong order or stale document not replaced".into(),
                    );
                }
            }
            AppEvent::Ui(UiCommand::ClearHistory) => {
                if self.stage != Stage::AwaitClear
                    || self.owners[0] != Some(window)
                    || self.dialog.get() != "accepted"
                    || self.held.is_none()
                {
                    return Err(
                        "Wrong clear command owner/order or missing explicit confirmation".into(),
                    );
                }
                writeln!(
                    self.log,
                    "A clear: dialog=accepted; evidence={:?}",
                    self.evidence.get()
                )?;
                self.stage = Stage::Empty(0);
                writeln!(self.log,"Observed confirmed ClearHistory UserEvent from A; normal peer propagation and persistence follow")?;
            }
            _ => (),
        }
        Ok(Some(event))
    }
    fn graph(&self, data: &BrowserData, count: usize) -> Result<()> {
        let nodes = data.history_tree.nodes();
        if nodes.len() != count
            || data.history.len() != count
            || !nodes
                .iter()
                .zip(&data.history)
                .enumerate()
                .all(|(i, (n, h))| {
                    let expected = format!("{}{}", self.base, ["a", "b", "c", "d"][i]);
                    n.id == self.ids[i]
                        && n.parent_id == (i % 2 == 1).then(|| self.ids[i - 1])
                        && n.url == expected
                        && h.url == expected
                        && h.visited_at > 0
                        && n.visited_at > 0
                })
        {
            return Err("Flat visits or native forest did not match A->B and C->D".into());
        }
        Ok(())
    }
    fn snapshot(&self, backup: bool, fresh: Option<u64>) -> Result<()> {
        let path = super::profile_root().join(if backup {
            "browser-data.json.bak"
        } else {
            "browser-data.json"
        });
        let sealed = fs::read(path)?;
        let bytes = literust_browser::protected_data::open(&sealed)?;
        if bytes == sealed {
            return Err("Expected protected Windows snapshot".into());
        }
        let raw: serde_json::Value = serde_json::from_slice(&bytes)?;
        let d: BrowserData = serde_json::from_value(raw.clone())?;
        let fresh_url = format!("{}fresh", self.base);
        if raw
            .pointer("/history_tree/nodes")
            .and_then(|v| v.as_array())
            .map(Vec::len)
            != Some(usize::from(fresh.is_some()))
            || raw.get("history").and_then(|v| v.as_array()).map(Vec::len)
                != Some(usize::from(fresh.is_some()))
            || d.additional_windows.len() != 1
            || raw
                .get("history_tree")
                .and_then(|v| v.get("high_water"))
                .and_then(|v| v.as_u64())
                != Some(fresh.unwrap_or(self.ids[3]))
            || d.history_tree.nodes().len() != usize::from(fresh.is_some())
            || d.history.len() != usize::from(fresh.is_some())
            || fresh.is_some_and(|id| {
                let n = &d.history_tree.nodes()[0];
                n.id != id
                    || n.parent_id.is_some()
                    || n.url != fresh_url
                    || d.history[0].url != fresh_url
            })
        {
            return Err("Stored two-window forest/list/allocator differs".into());
        }
        let raw_text = std::str::from_utf8(&bytes)?;
        if ["a", "c"]
            .iter()
            .any(|x| raw_text.contains(&format!("{}{x}", self.base)))
        {
            return Err("Cleared non-current address survived in persisted metadata".into());
        }
        let mut content = Vec::new();
        for tabs in [&d.tabs, &d.additional_windows[0].tabs] {
            if tabs.len() != 2
                || tabs
                    .iter()
                    .any(|t| (!t.back.is_empty() || !t.forward.is_empty()) && fresh.is_none())
            {
                return Err("Stored tab stacks were not cleared or tabs were lost".into());
            }
            content.extend(tabs.iter().map(|t| t.url.as_str()));
        }
        let mut urls = [
            format!("{}b", self.base),
            format!("{}d", self.base),
            HISTORY.to_string(),
            fresh.map_or_else(|| HISTORY.to_string(), |_| fresh_url),
        ];
        urls.sort();
        content.sort();
        if !content.iter().copied().eq(urls.iter().map(String::as_str)) {
            return Err("Stored window sessions lost/replaced an open page".into());
        }
        Ok(())
    }
    fn clean_live(&self, windows: &[Browser]) -> Result<()> {
        for (i, b) in windows.iter().enumerate() {
            let original = b.pages.get(&self.original[i]).ok_or("Original page lost")?;
            let viewer = b.pages.get(&self.viewer[i]).ok_or("History viewer lost")?;
            if b.data.tabs.len() != 2
                || b.active_id() != self.viewer[i]
                || b.current_url() != HISTORY
                || b.data
                    .tabs
                    .iter()
                    .any(|t| !t.back.is_empty() || !t.forward.is_empty())
                || original.history.borrow().current_id().is_some()
                || !b.closed_tabs.is_empty()
                || !b.data.history.is_empty()
                || !b.data.history_tree.nodes().is_empty()
                || viewer
                    .history_shell
                    .get()
                    .is_none_or(|t| t == self.tokens[i])
            {
                return Err(
                    "A clear left live peer metadata, lost tabs or failed to replace History"
                        .into(),
                );
            }
        }
        Ok(())
    }
    fn graph_probe(&self) -> String {
        // Only known synthetic IDs/addresses (not page-supplied payloads).
        format!(
            r#"(()=>{{
const s=document.querySelector('#history-tree-mode'); if(document.readyState!=='complete'||!s||s.disabled)return null;
if(s.getAttribute('aria-pressed')!=='true')s.click();
const m=document.querySelector('#history-tree-mount'),cards=m.querySelectorAll('[role=treeitem]');
if(!cards.length)return null;
const ids={ids},urls={urls},entries=Array.from(document.querySelectorAll('#list .entry')).map(e=>e.href).reverse();
if(cards.length!==4||entries.length!==4||!urls.every((url,i)=>entries[i]===url && m.querySelector('[data-node-id="'+ids[i]+'"] .ht-url')?.textContent===url))return false;
if(![1,3].every(i=>m.querySelector('path[data-parent-id="'+ids[i-1]+'"][data-child-id="'+ids[i]+'"]')))return false;
const card=m.querySelector('[data-node-id="'+ids[0]+'"]');card.scrollIntoView({{block:'center',inline:'nearest'}});
const r=card.querySelector('.ht-copy').getBoundingClientRect(),x=r.left+r.width/2,y=r.top+r.height/2;
return card.contains(document.elementFromPoint(x,y))?[x,y]:false;}})()"#,
            ids = serde_json::json!(self.ids),
            urls = serde_json::json!(["a", "b", "c", "d"].map(|s| format!("{}{s}", self.base)))
        )
    }
    pub(super) fn advance(&mut self, windows: &[Browser]) -> Result<bool> {
        if matches!(
            self.dialog.get(),
            "duplicate" | "missing-event" | "rejected" | "accept-failed"
        ) {
            return Err("Native confirmation refused; no further clear or replay".into());
        }
        if self.stage == Stage::AwaitClear
            && self.click_result.lock().is_ok_and(|slot| {
                slot.as_deref()
                    .is_some_and(|v| v != "3" || self.dialog.get() != "accepted")
            })
        {
            return Err("Toolbar click returned without the expected accepted dialog".into());
        }
        if self.start.elapsed() > Duration::from_secs(95) {
            return Err("Timed out waiting for native evidence".into());
        }
        if windows.is_empty()
            || windows.len() > 2
            || windows
                .iter()
                .enumerate()
                .any(|(i, b)| b.private_mode || self.owners[i].is_some_and(|w| w != b.window.id()))
        {
            return Err("Unexpected window ownership or privacy mode".into());
        }
        match self.stage {
            Stage::HomeA | Stage::HomeB => {
                let i = usize::from(self.stage == Stage::HomeB);
                let Some(b) = windows.get(i) else {
                    return Ok(false);
                };
                let Some(page) = b.pages.get(&b.active_id()) else {
                    return Ok(false);
                };
                if !b.ready
                    || b.initial_page_pending
                    || b.current_url() != NEW_TAB
                    || page.loading
                    || poll_script(&mut self.probe, &page.view, HOME)?.as_deref() != Some("true")
                {
                    return Ok(false);
                }
                self.graph(&b.data, 2 * i)?;
                if i == 1 && (!self.new_window_seen || windows[0].window.id() == b.window.id()) {
                    return Err("Second home is not an independent window".into());
                }
                self.owners[i] = Some(b.window.id());
                self.original[i] = b.active_id();
                self.go(b, ["a", "c"][i])?;
                self.stage = Stage::At(2 * i);
            }
            Stage::At(n) => {
                let b = &windows[n / 2];
                let url = format!("{}{}", self.base, ["a", "b", "c", "d"][n]);
                let Some(page) = b.pages.get(&self.original[n / 2]) else {
                    return Ok(false);
                };
                if page.loading
                    || b.current_url() != url
                    || !page.view.url().is_ok_and(|x| x == url)
                {
                    return Ok(false);
                }
                let Some(id) = page.history.borrow().current_id() else {
                    return Ok(false);
                };
                self.ids[n] = id;
                for w in windows {
                    self.graph(&w.data, n + 1)?;
                }
                match n {
                    0 | 2 => {
                        self.go(b, if n == 0 { "b" } else { "d" })?;
                        self.stage = Stage::At(n + 1);
                    }
                    1 => {
                        Self::queue(b, AppEvent::Ui(UiCommand::NewWindow))?;
                        self.stage = Stage::HomeB;
                    }
                    3 => {
                        Self::queue(&windows[0], AppEvent::Ui(UiCommand::ShowHistory))?;
                        self.stage = Stage::Graph(0);
                    }
                    _ => unreachable!(),
                }
            }
            Stage::Graph(i) => {
                let b = &windows[i];
                let Some(p) = b.pages.get(&b.active_id()) else {
                    return Ok(false);
                };
                let Some(token) = p.history_shell_delivered.get() else {
                    return Ok(false);
                };
                if b.current_url() != HISTORY || p.loading || p.history_shell.get() != Some(token) {
                    return Ok(false);
                }
                self.graph(&b.data, 4)?;
                let script = self.graph_probe();
                let Some(json) = poll_script(&mut self.probe, &p.view, &script)? else {
                    return Ok(false);
                };
                if json == "null" {
                    return Ok(false);
                }
                let pos: [f64; 2] = serde_json::from_str(&json)
                    .map_err(|_| "Rendered history graph/list/edges or click target differ")?;
                self.viewer[i] = b.active_id();
                self.tokens[i] = token;
                let original = b
                    .pages
                    .get(&self.original[i])
                    .ok_or("Original WebView missing")?;
                if !self.shown[i]
                    || b.data.tabs.len() != 2
                    || self.viewer[i] == self.original[i]
                    || original.history.borrow().current_id() != Some(self.ids[i * 2 + 1])
                    || !b.data.tabs.iter().any(|t| {
                        t.id == self.original[i]
                            && t.back.contains(&format!("{}{}", self.base, ["a", "c"][i]))
                    })
                {
                    return Err("Expected a real original tab with non-empty local history".into());
                }
                if i == 0 {
                    Self::queue(&windows[1], AppEvent::Ui(UiCommand::ShowHistory))?;
                    self.stage = Stage::Graph(1);
                } else {
                    writeln!(self.log,"Two independent owner windows each rendered four confirmed visits and both edges; original stacks non-empty")?;
                    self.pos = pos;
                    self.mouse_done = Some(mouse(&p.view, true, pos)?);
                    self.stage = Stage::Pressed;
                }
            }
            Stage::Pressed => {
                let Some(ok) = self.mouse_done.as_ref().and_then(|c| c.get()) else {
                    return Ok(false);
                };
                if !ok {
                    return Err("Graph pointer press failed".into());
                }
                self.mouse_done = Some(mouse(
                    &windows[1].pages[&self.viewer[1]].view,
                    false,
                    self.pos,
                )?);
                self.stage = Stage::AwaitClick;
            }
            Stage::VerifyToolbar => {
                let a = &windows[0];
                match poll_script(&mut self.probe, &a.toolbar, PROBE_A)?.as_deref() {
                    None => return Ok(false),
                    Some("true") => (),
                    _ => {
                        return Err(
                            "Expected the owned A toolbar document and original clear control"
                                .into(),
                        )
                    }
                }
                self.stage = Stage::AwaitClear;
                self.confirmed_clear(a)?;
                writeln!(
                    self.log,
                    "Verified A top-level toolbar document; invoked its original clear control"
                )?;
            }
            Stage::Empty(i) => {
                // IPC can arrive before ExecuteScript's completion. Require both
                // before inspecting the peer or replaying its held selection.
                match self
                    .click_result
                    .lock()
                    .map_err(|_| "A click result unavailable")?
                    .as_deref()
                {
                    None => return Ok(false),
                    Some("3") => (),
                    _ => return Err("Confirmed IPC without the captured A control click".into()),
                }
                self.clean_live(windows)?;
                let a = &windows[0];
                if let Some((token, _identity)) = self.confirmation_token.take() {
                    unsafe {
                        a.toolbar.webview().remove_ScriptDialogOpening(token)?;
                    }
                }
                let Some(ok) = self.mouse_done.as_ref().and_then(|c| c.get()) else {
                    return Ok(false);
                };
                if !ok {
                    return Err("Graph pointer release failed".into());
                }
                let p = &windows[i].pages[&self.viewer[i]];
                if p.history_shell_delivered.get() != p.history_shell.get() {
                    return Ok(false);
                }
                let empty = r#"(()=>{const b=document.querySelector('#history-tree-mode');if(document.readyState!=='complete'||!b||b.disabled)return null;if(b.getAttribute('aria-pressed')!=='true')b.click();return !!document.querySelector('#history-tree-mount [role=tree]')&&!document.querySelector('#list .entry,#history-tree-mount [role=treeitem],path[data-child-id]');})()"#;
                match poll_script(&mut self.probe, &p.view, empty)?.as_deref() {
                    None | Some("null") => return Ok(false),
                    Some("true") => (),
                    _ => return Err("Cleared graph/list still visible in a window".into()),
                }
                if i == 0 {
                    self.stage = Stage::Empty(1);
                } else {
                    self.snapshot(false, None)?;
                    self.snapshot(true, None)?;
                    writeln!(self.log,"Both original stacks/cursors cleared, both History documents replaced and empty; primary and recovery clean")?;
                    self.stage = Stage::Replay;
                    Self::queue(
                        &windows[1],
                        self.held.take().ok_or("Genuine selection was lost")?,
                    )?;
                }
            }
            Stage::Replayed => {
                self.clean_live(windows)?;
                // Also click the same place *after* both documents have refreshed.
                // The passive capture listener proves trusted delivery in B, even
                // though there must no longer be a card (or a link) there.
                let p = &windows[1].pages[&self.viewer[1]];
                let script = format!(
                    r#"(()=>{{const [x,y]={};const t=document.elementFromPoint(x,y);
if(!t||t.closest('a,[role=treeitem]'))return false;
document.addEventListener('click',e=>{{if(e.isTrusted&&Math.abs(e.clientX-x)<=1&&Math.abs(e.clientY-y)<=1)
 document.documentElement.dataset.fixtureTrustedEmptyClick='yes';}},{{once:true,capture:true,passive:true}});return true;}})()"#,
                    serde_json::json!(self.pos)
                );
                match poll_script(&mut self.probe, &p.view, &script)?.as_deref() {
                    None => return Ok(false),
                    Some("true") => (),
                    _ => {
                        return Err(
                            "Old coordinates still target a visit or are outside the owned view"
                                .into(),
                        )
                    }
                }
                self.snapshot(false, None)?;
                self.snapshot(true, None)?;
                writeln!(self.log,"Original B event dispatched to the same tab/controller after clear; no navigation or history resurrection")?;
                self.mouse_done = Some(mouse(&p.view, true, self.pos)?);
                self.stage = Stage::EmptyPress;
            }
            Stage::EmptyPress | Stage::EmptyRelease => {
                let Some(ok) = self.mouse_done.as_ref().and_then(|c| c.get()) else {
                    return Ok(false);
                };
                if !ok {
                    return Err("Post-clear pointer event rejected".into());
                }
                let b = &windows[1];
                let p = &b.pages[&self.viewer[1]];
                if self.stage == Stage::EmptyPress {
                    self.mouse_done = Some(mouse(&p.view, false, self.pos)?);
                    self.stage = Stage::EmptyRelease;
                } else {
                    if poll_script(
                        &mut self.probe,
                        &p.view,
                        "document.documentElement.dataset.fixtureTrustedEmptyClick==='yes'",
                    )?
                    .as_deref()
                        != Some("true")
                    {
                        return Ok(false);
                    }
                    self.clean_live(windows)?;
                    self.snapshot(false, None)?;
                    self.snapshot(true, None)?;
                    writeln!(self.log,"Second trusted B click landed at the old coordinates on the cleared document; no replay")?;
                    self.go(b, "fresh")?;
                    self.stage = Stage::Fresh;
                }
            }
            Stage::Fresh => {
                let b = &windows[1];
                let url = format!("{}fresh", self.base);
                let Some(p) = b.pages.get(&self.viewer[1]) else {
                    return Ok(false);
                };
                if b.active_id() != self.viewer[1]
                    || p.loading
                    || b.current_url() != url
                    || !p.view.url().is_ok_and(|v| v == url)
                {
                    return Ok(false);
                }
                let Some(id) = p.history.borrow().current_id() else {
                    return Ok(false);
                };
                if id <= self.ids[3]
                    || windows.iter().any(|w| {
                        let ns = w.data.history_tree.nodes();
                        ns.len() != 1
                            || ns[0].id != id
                            || ns[0].parent_id.is_some()
                            || ns[0].url != url
                            || w.data.history.len() != 1
                            || w.data.history[0].url != url
                    })
                {
                    return Err("Fresh B visit did not restart as a new shared root".into());
                }
                self.snapshot(false, Some(id))?;
                self.snapshot(true, None)?;
                writeln!(
                    self.log,
                    "PASS: two-window clear, stale B click rejected, fresh visit kept a new root"
                )?;
                return Ok(true);
            }
            _ => (),
        }
        Ok(false)
    }
}
