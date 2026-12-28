//! Disposable, native Browser acceptance test. No renderer-supplied history
//! data, artificial load callbacks, OS-wide input or existing profile.
use super::{
    create_browser, dispatch_browser_event, AppEvent, Browser, UiCommand, WindowMessage,
    WindowOptions,
};
use literust_browser::{
    local_profiles::Catalog,
    split_view::{Operation, Pane},
    storage::{
        BrowserData, HistoryEntry, HistoryViewMode, PendingHistoryClear, Tab, HISTORY, NEW_TAB,
    },
};
use std::{
    cell::Cell,
    env, fs,
    io::Write,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tao::{
    event::Event,
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::run_return::EventLoopExtRunReturn,
};
use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
use windows::core::HSTRING;
use wry::{WebView, WebViewExtWindows};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub(super) type Probe = Arc<Mutex<Option<String>>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Home,
    A,
    BranchTitle,
    ModeButton(HistoryViewMode),
    ModePress(HistoryViewMode),
    ModeRelease(HistoryViewMode),
    ModeCommitted(HistoryViewMode),
    ModeReopened(HistoryViewMode),
    B,
    Back,
    Forward,
    BackAgain,
    C,
    OpenHistory,
    Tree,
    Press,
    Release,
    Selected,
    D,
    Held,
    Late,
    FreshD,
    OverlapC,
    OverlapSettled,
    ReloadSeed,
    Reloaded,
    ReloadChild,
    Failed,
    Spa,
    SplitHome,
    SplitB,
    SplitOpened,
    SplitC,
    SplitD,
    HashSeed,
    Hash,
    HashB,
    HashC,
}

struct Fixture {
    root: PathBuf,
    phase: String,
    nonce: String,
    base: String,
}
impl Fixture {
    fn read() -> Result<Self> {
        let phase = env::var("LITERUST_HISTORY_TREE_PHASE")?;
        let nonce = env::var("LITERUST_HISTORY_TREE_NONCE")?;
        let port: u16 = env::var("LITERUST_HISTORY_TREE_PORT")?.parse()?;
        if !matches!(
            phase.as_str(),
            "branch"
                | "view-mode"
                | "clear"
                | "off"
                | "overlap"
                | "hash"
                | "push"
                | "replace"
                | "reload"
                | "failed"
                | "split"
        ) || port == 0
            || nonce.len() != 32
            || !nonce
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        {
            return Err("Invalid native history fixture configuration".into());
        }
        let root = PathBuf::from(
            env::var_os("LITERUST_SESSION_TEST_ROOT").ok_or("Missing disposable root")?,
        );
        let parent = fs::canonicalize(
            env::var_os("LITERUST_HISTORY_TREE_PARENT").ok_or("Missing fixture parent")?,
        )?;
        let base = root.parent().ok_or("Invalid phase root")?;
        let name = base
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("Invalid base")?;
        if !root.is_absolute()
            || !name.starts_with("literust-history-tree-")
            || root.file_name().and_then(|s| s.to_str()) != Some(phase.as_str())
            || base.canonicalize()? != parent.join(name)
            || root.canonicalize()? != parent.join(name).join(&phase)
            || fs::canonicalize(
                env::var_os("LOCALAPPDATA").ok_or("Missing isolated LOCALAPPDATA")?,
            )? != root.canonicalize()?
            || super::profile_root() != root.join("LiteRustBrowser")
            || root.read_dir()?.next().is_some()
            || env::vars_os().any(|(key, _)| {
                key.to_string_lossy()
                    .to_ascii_uppercase()
                    .starts_with("WEBVIEW2_")
            })
        {
            return Err(
                "Expected a fresh isolated history fixture; refusing to open any existing profile"
                    .into(),
            );
        }
        Ok(Self {
            root,
            phase,
            base: format!("http://127.0.0.1:{port}/{nonce}/"),
            nonce,
        })
    }
    // Log only static labels. Never print an unrecognized address, HTML, title or nonce.
    fn source_class(&self, source: &str) -> &'static str {
        if source == NEW_TAB {
            "home"
        } else if source == HISTORY {
            "history"
        } else if source == "about:blank" {
            "blank"
        } else if source.starts_with("data:text/html") {
            "inline-html"
        } else if source.is_empty() {
            "empty"
        } else {
            [
                "a",
                "b",
                "c",
                "d",
                "slow",
                "redirect",
                "a#section",
                "spa-push",
                "spa-replace",
                "failed",
            ]
            .into_iter()
            .find(|p| source.strip_prefix(&self.base) == Some(*p))
            .unwrap_or("other")
        }
    }
    fn url(&self, page: &str) -> String {
        format!("{}{page}", self.base)
    }
    fn go(&self, browser: &mut Browser, page: &str) {
        browser.handle(UiCommand::Navigate {
            value: self.url(page),
        });
    }
    fn graph(&self, browser: &Browser, rows: &[(&str, u64, Option<u64>)]) -> Result<()> {
        let nodes = browser.data.history_tree.nodes();
        if nodes.len() != rows.len()
            || !nodes.iter().zip(rows).all(|(n, (label, id, parent))| {
                n.url == self.url(label) && n.id == *id && n.parent_id == *parent
            })
        {
            return Err("Authoritative tree has unexpected visits, order, IDs or edges".into());
        }
        Ok(())
    }
}
type Visits = Vec<(String, String, u64)>;
fn list(data: &BrowserData) -> Visits {
    data.history
        .iter()
        .map(|v| (v.url.clone(), v.title.clone(), v.visited_at))
        .collect()
}
fn same_history(a: &BrowserData, b: &BrowserData) -> Result<()> {
    if list(a) != list(b)
        || serde_json::to_value(&a.history_tree)? != serde_json::to_value(&b.history_tree)?
    {
        return Err("Persisted/recovered visit list or tree (including allocator) changed".into());
    }
    Ok(())
}
// Exercise the production one-window snapshot and PendingHistoryClear writer,
// not a raw JSON export. Read each file independently so a fallback cannot
// mask damage to the primary. Also run the real loader's missing-primary path.
fn persist_check(b: &Browser, cleared: bool, verify_backup: bool) -> Result<()> {
    let path = super::profile_root().join("browser-data.json");
    let data = super::window_snapshot(std::slice::from_ref(b), 0, &Default::default());
    let ack = PendingHistoryClear {
        visits: cleared,
        downloads: false,
    }
    .save(&data, &path)?;
    if ack.visits != cleared || ack.downloads {
        return Err("Unexpected clear acknowledgement".into());
    }
    let read = |path: &std::path::Path| -> Result<BrowserData> {
        let sealed = fs::read(path)?;
        let payload = literust_browser::protected_data::open(&sealed)?;
        if payload == sealed {
            return Err("Expected protected Windows profile snapshot".into());
        }
        Ok(serde_json::from_slice::<BrowserData>(&payload)?.clean())
    };
    same_history(&data, &read(&path)?)?;
    same_history(&data, &BrowserData::load(&path)?)?;
    if verify_backup {
        let backup = path.with_extension("json.bak");
        same_history(&data, &read(&backup)?)?;
        // No duplicate user files: the only input is this exact fixture's
        // synthetic recovery snapshot. Keep the real primary untouched.
        let recovery = super::profile_root().join("fixture-missing-primary.json");
        fs::copy(backup, recovery.with_extension("json.bak"))?;
        same_history(&data, &BrowserData::load(&recovery)?)?;
    }
    Ok(())
}
fn id_at(b: &Browser, url: &str) -> Option<u64> {
    let p = b.pages.get(&b.active_id())?;
    if p.loading || b.current_url() != url || !p.view.url().is_ok_and(|u| u == url) {
        return None;
    }
    p.history.borrow().current_id()
}
// Observe, never synthesize or consume, this exact controller's native Start and
// Completion. A successful 4xx or an unrelated cancellation cannot pass.
struct FailedRequest {
    _observer: super::history_observer::Observer,
    result: Rc<Cell<Option<bool>>>,
}
impl FailedRequest {
    fn arm(view: &WebView, url: String) -> Result<Self> {
        let current = Rc::new(Cell::new(None));
        let started = current.clone();
        let result = Rc::new(Cell::new(None));
        let done = result.clone();
        let observer = super::history_observer::install(
            view,
            move |event| {
                if let Some(s) = event.filter(|e| !e.redirected && e.requested == url) {
                    started.set(Some(s.id));
                }
            },
            move |event| {
                if let Some(c) = event.filter(|e| Some(e.id) == current.get()) {
                    done.set(Some(!c.success));
                }
            },
        )?;
        Ok(Self {
            _observer: observer,
            result,
        })
    }
}
// Controller creation must run in the same owner-window UserEvent handler as the UI,
// never inline while Tao is dispatching MainEventsCleared.
fn queue_ui(browser: &Browser, command: UiCommand) -> Result<()> {
    if !browser.proxy.send_event(AppEvent::Ui(command)) {
        return Err("Could not queue the owner-window UI command".into());
    }
    Ok(())
}
fn pane_visit(browser: &Browser, tab: u64, url: &str, generation: u64) -> Option<u64> {
    let p = browser.pages.get(&tab)?;
    if p.loading
        || !p.foreground
        || p.generation != generation
        || !browser
            .data
            .tabs
            .iter()
            .any(|t| t.id == tab && t.url == url)
        || !p.view.url().is_ok_and(|s| s == url)
    {
        return None;
    }
    p.history.borrow().current_id()
}
pub(super) fn poll_script(
    probe: &mut Option<Probe>,
    view: &WebView,
    script: &str,
) -> Result<Option<String>> {
    if let Some(slot) = probe.as_ref() {
        let value = slot.lock().map_err(|_| "DOM probe poisoned")?.take();
        if value.is_some() {
            *probe = None;
        }
        return Ok(value);
    }
    let slot = Arc::new(Mutex::new(None));
    let output = slot.clone();
    view.evaluate_script_with_callback(script, move |json| {
        if let Ok(mut slot) = output.lock() {
            *slot = Some(json);
        }
    })?;
    *probe = Some(slot);
    Ok(None)
}
// Controller-local CSS coordinates only. Each input waits for the previous
// WebView2 CDP completion; no foreground window, SendInput or global cursor.
pub(super) fn mouse(view: &WebView, down: bool, pos: [f64; 2]) -> Result<Rc<Cell<Option<bool>>>> {
    let result = Rc::new(Cell::new(None));
    let output = result.clone();
    let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |status, _| {
        output.set(Some(status.is_ok()));
        Ok(())
    }));
    let args = serde_json::json!({"type":if down {"mousePressed"} else {"mouseReleased"},
        "x":pos[0],"y":pos[1],"button":"left","buttons":if down {1} else {0},"clickCount":1});
    unsafe {
        view.webview().CallDevToolsProtocolMethod(
            &HSTRING::from("Input.dispatchMouseEvent"),
            &HSTRING::from(args.to_string()),
            &done,
        )?;
    }
    Ok(result)
}
fn settings(b: &mut Browser, enabled: bool) -> Result<()> {
    b.handle(serde_json::from_value(
        serde_json::json!({"action":"set_browser_settings",
        "value":{"history_enabled":enabled},"fields":["history_enabled"]}),
    )?);
    if b.data.browser_settings.history_enabled != enabled {
        return Err("History toggle was not applied".into());
    }
    Ok(())
}
const HOME_READY: &str = "document.readyState==='complete' && !!document.getElementById('greeting') && !!document.getElementById('q')";
const RENAME_A: &str = "(()=>{if(document.readyState!=='complete'||document.querySelector('main')?.textContent!=='a')return false;if(document.title==='A')document.title='A updated';return document.title==='A updated';})()";
const C_READY: &str =
    "document.readyState==='complete' && document.querySelector('main')?.textContent==='c'";
// Store a marker in the existing A DOM and demand its presence at the
// fragment destination. A coincidental fresh visit to A#section won't pass.
const HASH_SEED: &str = "document.readyState==='complete' && document.querySelector('main')?.textContent==='a' && !!(document.querySelector('main').dataset.sameDocument='fixture')";
const HASH_READY: &str = "document.readyState==='complete' && location.hash==='#section' && document.querySelector('main')?.dataset.sameDocument==='fixture'";
const SLOW_READY: &str =
    "document.readyState==='complete' && document.querySelector('main')?.textContent==='slow'";
fn tree_probe(a: u64, b: u64, c: u64) -> String {
    format!(
        r#"(()=>{{
if(document.readyState!=='complete'||!document.getElementById('history-tree-mode')) return null;
const list=document.querySelector('#list').textContent;
if(!list.includes('Legacy one')||!list.includes('Legacy two'))return null;
const mode=document.getElementById('history-tree-mode');
if(mode.getAttribute('aria-pressed')!=='true')mode.click();
const mount=document.querySelector('#history-tree-mount'), card=mount.querySelector('[data-node-id="{b}"]');
if(!mount.querySelector('[role=treeitem]'))return null;
if(mount.querySelectorAll('[role=treeitem]').length!==3 ||
 !mount.querySelector('path[data-child-id="{b}"][data-parent-id="{a}"]')||
 !mount.querySelector('path[data-child-id="{c}"][data-parent-id="{a}"]')||!card)return 'wrong rendered graph';
card.scrollIntoView({{block:'center',inline:'nearest'}});
const r=card.querySelector('.ht-copy').getBoundingClientRect(),x=r.left+r.width/2,y=r.top+r.height/2;
if(!card.contains(document.elementFromPoint(x,y)))return 'selected visit is not at the input coordinates';
return [x,y];}})()"#
    )
}

struct Harness<'a> {
    fixture: &'a Fixture,
    log: &'a mut fs::File,
    stage: Stage,
    a: u64,
    b: u64,
    c: u64,
    probe: Option<Probe>,
    input: Option<Rc<Cell<Option<bool>>>>,
    pos: [f64; 2],
    selected_tab: u64,
    before_slow: Visits,
    original_tab: u64,
    original_generation: u64,
    mode_token: Option<u64>,
    other_generation: u64,
    failed_request: Option<FailedRequest>,
}
impl Harness<'_> {
    // Categorical state of the exact owned page only, at a phase boundary/failure.
    fn snapshot(&mut self, browser: &Browser) -> Result<()> {
        let tab = browser.active_id();
        let Some(page) = browser.pages.get(&tab) else {
            writeln!(self.log, "state {:?}: active page absent", self.stage)?;
            return Ok(());
        };
        let runtime = page.history.borrow();
        let source = page.view.url().ok();
        writeln!(self.log,
            "state {:?}: tab={tab} generation={} shell={} native={} loading={} observer={} source_guard={} enabled={} list={} tree={} current_id={:?} idle={} rebind={} {}",
            self.stage, page.generation, self.fixture.source_class(browser.current_url()),
            source.as_deref().map(|s| self.fixture.source_class(s)).unwrap_or("unreadable"),
            page.loading, page._history_observer.is_some(), page._history_source.is_some(),
            browser.data.browser_settings.history_enabled, browser.data.history.len(),
            browser.data.history_tree.nodes().len(), runtime.current_id(),
            runtime.can_end_loading_hint(), runtime.needs_rebind(), runtime.fixture_state())?;
        Ok(())
    }
    fn observe_event(&mut self, event: &AppEvent) -> Result<()> {
        match event {
            AppEvent::NativeHistoryStarted { tab_id, generation, serial } =>
                writeln!(self.log, "native start stage={:?} tab={tab_id} gen={generation} serial={serial}", self.stage)?,
            AppEvent::NativeHistoryGap { tab_id, generation, serial } =>
                writeln!(self.log, "native gap stage={:?} tab={tab_id} gen={generation} serial={serial}", self.stage)?,
            AppEvent::NativeHistoryFinished { tab_id, generation, event } =>
                writeln!(self.log, "native finish stage={:?} tab={tab_id} gen={generation} seq={} success={} html={} html_ready={} host={} recordable={} barrier={} source={}",
                    self.stage, event.sequence, event.success, event.html, event.html_ready, event.host, event.recordable, event.barrier_invalidated, self.fixture.source_class(&event.url))?,
            AppEvent::Page { tab_id, generation, loading, url } =>
                writeln!(self.log, "wry page stage={:?} tab={tab_id} gen={generation} loading={loading} source={}",self.stage,self.fixture.source_class(url))?,
            _ => (),
        }
        Ok(())
    }
    fn original_c_is_preserved(&self, browser: &Browser) -> bool {
        browser.data.tabs.len() == 2
            && self.selected_tab != self.original_tab
            && browser
                .data
                .tabs
                .iter()
                .any(|tab| tab.id == self.original_tab && tab.url == self.fixture.url("c"))
            && browser
                .data
                .tabs
                .iter()
                .any(|tab| tab.id == self.selected_tab)
    }
    fn title_is(&self, browser: &Browser, id: u64, label: &str, title: &str) -> bool {
        let url = self.fixture.url(label);
        browser
            .data
            .tabs
            .get(browser.data.active)
            .is_some_and(|tab| tab.url == url && tab.title == title)
            && browser
                .data
                .history_tree
                .nodes()
                .iter()
                .any(|node| node.id == id && node.url == url && node.title == title)
    }
    fn flat_title_is(&self, browser: &Browser, label: &str, title: &str) -> bool {
        let url = self.fixture.url(label);
        browser
            .data
            .history
            .iter()
            .rev()
            .find(|row| row.url == url)
            .is_some_and(|row| row.title == title)
    }
    fn check_appended_list(&self, browser: &Browser, labels: &[&str]) -> Result<()> {
        let rows = list(&browser.data);
        let Some((prefix, added)) = rows.split_at_checked(self.before_slow.len()) else {
            return Err("History prefix was lost".into());
        };
        if prefix != self.before_slow
            || added.len() != labels.len()
            || !added
                .iter()
                .zip(labels)
                .all(|(row, label)| row.0 == self.fixture.url(label) && row.2 != 0)
        {
            return Err("Unexpected history list after same-document navigation".into());
        }
        Ok(())
    }
    fn check_late_list(&self, b: &Browser, fresh: bool) -> Result<()> {
        let rows = list(&b.data);
        let expected: &[_] = if self.fixture.phase == "clear" {
            &[]
        } else {
            &self.before_slow
        };
        let preceding = if fresh {
            let Some((added, rest)) = rows.split_last() else {
                return Err("Fresh visit missing".into());
            };
            if added.0 != self.fixture.url("d") || added.2 == 0 {
                return Err("Latest visit is not D".into());
            }
            rest
        } else {
            &rows
        };
        if preceding != expected {
            return Err("Visit list changed across clear/off boundary".into());
        }
        Ok(())
    }
    fn advance(&mut self, browser: &mut Browser) -> Result<bool> {
        let tab = browser.active_id();
        let Some(page) = browser.pages.get(&tab) else {
            return Ok(false);
        };
        if self.original_tab != 0
            && !matches!(
                self.fixture.phase.as_str(),
                "branch" | "split" | "view-mode"
            )
            && (tab != self.original_tab || browser.data.tabs.len() != 1)
        {
            return Err("Same-tab recovery opened or switched tabs instead".into());
        }
        match self.stage {
            Stage::Home if browser.current_url() == NEW_TAB && !page.loading => {
                if poll_script(&mut self.probe, &page.view, HOME_READY)?.as_deref() != Some("true")
                {
                    return Ok(false);
                }
                self.fixture.graph(browser, &[])?;
                self.snapshot(browser)?;
                self.original_tab = tab;
                self.fixture.go(browser, "a");
                self.stage = Stage::A;
            }
            Stage::A => {
                let Some(id) = id_at(browser, &self.fixture.url("a")) else {
                    return Ok(false);
                };
                self.a = id;
                self.original_generation = page.generation;
                self.fixture.graph(browser, &[("a", self.a, None)])?;
                if self.fixture.phase == "branch" {
                    self.stage = Stage::BranchTitle;
                } else {
                    self.before_slow = list(&browser.data);
                    let expected = ["old1", "old2", "a"].map(|name| self.fixture.url(name));
                    if !self.before_slow.iter().map(|v| &v.0).eq(expected.iter()) {
                        return Err(
                            "Flat list baseline did not contain both legacy rows and A".into()
                        );
                    }
                    // Ordinary first save creates the primary; the second
                    // refreshes the recovery copy from that known snapshot.
                    persist_check(browser, false, false)?;
                    persist_check(browser, false, true)?;
                    self.stage = match self.fixture.phase.as_str() {
                        "view-mode" => {
                            queue_ui(browser, UiCommand::ShowHistory)?;
                            Stage::ModeButton(HistoryViewMode::Tree)
                        }
                        "hash" => Stage::HashSeed,
                        "push" | "replace" => Stage::Spa,
                        "reload" => Stage::ReloadSeed,
                        "failed" => {
                            self.failed_request =
                                Some(FailedRequest::arm(&page.view, self.fixture.url("failed"))?);
                            self.fixture.go(browser, "failed");
                            Stage::Failed
                        }
                        "split" => {
                            // WebView2 creates the controller and pumps native messages.
                            // Leave Tao's MainEventsCleared before issuing the actual
                            // toolbar NewTab command (as for ShowHistory).
                            queue_ui(browser, UiCommand::NewTab)?;
                            Stage::SplitHome
                        }
                        _ => {
                            self.fixture.go(browser, "slow");
                            Stage::Held
                        }
                    };
                }
            }
            Stage::ModeButton(mode) if browser.current_url() == HISTORY && !page.loading => {
                let Some(token) = page.history_shell.get() else {
                    return Ok(false);
                };
                if page.history_shell_delivered.get() != Some(token) {
                    return Ok(false);
                }
                let target = if mode == HistoryViewMode::Tree {
                    "tree"
                } else {
                    "list"
                };
                let script = format!(
                    r#"(()=>{{
                    const t=document.getElementById('history-{target}-mode'),f=document.getElementById('filter');
                    if(!t||t.disabled)return null;
                    if(t.getAttribute('aria-pressed')!=='false'||!f||f.value!=='')return 'wrong initial mode or filter';
                    if('{target}'==='tree'){{ f.value='fixture filter'; f.dispatchEvent(new Event('input')); }}
                    t.scrollIntoView({{block:'center'}});const r=t.getBoundingClientRect(),x=r.left+r.width/2,y=r.top+r.height/2;
                    return document.elementFromPoint(x,y)===t?[x,y]:'button not at input position';
                }})()"#
                );
                let Some(json) = poll_script(&mut self.probe, &page.view, &script)? else {
                    return Ok(false);
                };
                if json == "null" {
                    return Ok(false);
                }
                self.pos = serde_json::from_str(&json)
                    .map_err(|_| format!("Mode button assertion: {json}"))?;
                self.mode_token = Some(token);
                self.input = Some(mouse(&page.view, true, self.pos)?);
                self.stage = Stage::ModePress(mode);
            }
            Stage::ModePress(mode) | Stage::ModeRelease(mode) => {
                let Some(done) = self.input.as_ref().and_then(|reply| reply.get()) else {
                    return Ok(false);
                };
                if !done {
                    return Err("WebView2 rejected view mode input".into());
                }
                if matches!(self.stage, Stage::ModePress(_)) {
                    self.input = Some(mouse(&page.view, false, self.pos)?);
                    self.stage = Stage::ModeRelease(mode);
                } else {
                    self.stage = Stage::ModeCommitted(mode);
                }
            }
            Stage::ModeCommitted(mode) if browser.data.history_view_mode == mode => {
                let path = super::profile_root().join("browser-data.json");
                // Read primary itself (no fallback to an earlier backup).
                let stored: BrowserData = serde_json::from_slice(
                    &literust_browser::protected_data::open(&fs::read(path)?)?,
                )?;
                if stored.history_view_mode != mode {
                    return Err("Mode not committed to the primary profile".into());
                }
                same_history(&stored, &browser.data)?;
                self.fixture.graph(browser, &[("a", self.a, None)])?;
                queue_ui(browser, UiCommand::ShowHistory)?;
                self.stage = Stage::ModeReopened(mode);
            }
            Stage::ModeReopened(mode)
                if browser.current_url() == HISTORY
                    && !page.loading
                    && page.history_shell.get().is_some()
                    && page.history_shell.get() != self.mode_token
                    && page.history_shell.get() == page.history_shell_delivered.get() =>
            {
                let target = if mode == HistoryViewMode::Tree {
                    "tree"
                } else {
                    "list"
                };
                let script=format!("document.getElementById('history-{target}-mode')?.getAttribute('aria-pressed')==='true' && document.getElementById('filter')?.value==='' && document.querySelectorAll('#list .entry').length===3");
                let Some(json) = poll_script(&mut self.probe, &page.view, &script)? else {
                    return Ok(false);
                };
                if json != "true" {
                    return Err(
                        "Reopened History did not restore the mode and reset the search".into(),
                    );
                }
                if mode == HistoryViewMode::Tree {
                    self.stage = Stage::ModeButton(HistoryViewMode::List);
                } else {
                    writeln!(self.log,"Trusted Tree and List clicks committed, then both restored in fresh History documents")?;
                    return Ok(true);
                }
            }
            Stage::BranchTitle if id_at(browser, &self.fixture.url("a")) == Some(self.a) => {
                // Only this exact owned A document can be renamed. The native
                // TitleChanged observer, not test-written model rows, must
                // update the current tab and the exact tree occurrence. A
                // chronological row lacks that identity and keeps its title.
                if poll_script(&mut self.probe, &page.view, RENAME_A)?.as_deref() != Some("true")
                    || !self.title_is(browser, self.a, "a", "A updated")
                {
                    return Ok(false);
                }
                self.fixture.graph(browser, &[("a", self.a, None)])?;
                if !self.flat_title_is(browser, "a", "A") {
                    return Err("Title event changed an unidentifiable chronological row".into());
                }
                self.fixture.go(browser, "b");
                self.stage = Stage::B;
            }
            Stage::B => {
                let Some(id) = id_at(browser, &self.fixture.url("b")) else {
                    return Ok(false);
                };
                self.b = id;
                self.fixture
                    .graph(browser, &[("a", self.a, None), ("b", self.b, Some(self.a))])?;
                if !self.title_is(browser, self.b, "b", "B")
                    || !self.flat_title_is(browser, "b", "B")
                {
                    return Ok(false);
                }
                if !browser
                    .data
                    .history_tree
                    .nodes()
                    .iter()
                    .any(|n| n.id == self.a && n.title == "A updated")
                {
                    return Err("B's title event changed the previous A node".into());
                }
                writeln!(
                    self.log,
                    "Native dynamic A title updated tab/exact graph node; legacy flat retained completion title; B retained its own title"
                )?;
                browser.handle(UiCommand::Back);
                self.stage = Stage::Back;
            }
            Stage::Back | Stage::BackAgain
                if id_at(browser, &self.fixture.url("a")) == Some(self.a) =>
            {
                self.fixture
                    .graph(browser, &[("a", self.a, None), ("b", self.b, Some(self.a))])?;
                if self.stage == Stage::Back {
                    browser.handle(UiCommand::Forward);
                    self.stage = Stage::Forward;
                } else {
                    self.fixture.go(browser, "redirect");
                    self.stage = Stage::C;
                }
            }
            Stage::Forward if id_at(browser, &self.fixture.url("b")) == Some(self.b) => {
                self.fixture
                    .graph(browser, &[("a", self.a, None), ("b", self.b, Some(self.a))])?;
                browser.handle(UiCommand::Back);
                self.stage = Stage::BackAgain;
            }
            Stage::C => {
                let Some(id) = id_at(browser, &self.fixture.url("c")) else {
                    return Ok(false);
                };
                self.c = id;
                self.fixture.graph(
                    browser,
                    &[
                        ("a", self.a, None),
                        ("b", self.b, Some(self.a)),
                        ("c", self.c, Some(self.a)),
                    ],
                )?;
                writeln!(self.log,"Back/Forward retained original IDs; final redirected C and B are siblings under A")?;
                if tab != self.original_tab || browser.data.tabs.len() != 1 {
                    return Err("C left the original tab before opening History".into());
                }
                // Controller creation waits in the native Win32 message pump.
                // Leave Tao's MainEventsCleared/redraw transition first, and
                // deliver the same normal owner-window UI event as the toolbar.
                if !browser
                    .proxy
                    .send_event(AppEvent::Ui(UiCommand::ShowHistory))
                {
                    return Err("Could not queue the real ShowHistory command".into());
                }
                writeln!(self.log, "History command queued for normal UI dispatch")?;
                self.stage = Stage::OpenHistory;
            }
            Stage::OpenHistory if browser.current_url() == HISTORY => {
                self.selected_tab = tab;
                if !self.original_c_is_preserved(browser) {
                    return Err("History did not open alongside the original C tab".into());
                }
                self.fixture.graph(
                    browser,
                    &[
                        ("a", self.a, None),
                        ("b", self.b, Some(self.a)),
                        ("c", self.c, Some(self.a)),
                    ],
                )?;
                writeln!(
                    self.log,
                    "History opened in a distinct tab; original C preserved"
                )?;
                self.stage = Stage::Tree;
            }
            Stage::Tree if browser.current_url() == HISTORY && !page.loading => {
                let Some(json) = poll_script(
                    &mut self.probe,
                    &page.view,
                    &tree_probe(self.a, self.b, self.c),
                )?
                else {
                    return Ok(false);
                };
                if json == "null" {
                    return Ok(false);
                }
                self.pos = serde_json::from_str(&json)
                    .map_err(|_| format!("History document assertion: {json}"))?;
                self.input = Some(mouse(&page.view, true, self.pos)?);
                self.stage = Stage::Press;
            }
            Stage::Press | Stage::Release => {
                let Some(done) = self.input.as_ref().and_then(|r| r.get()) else {
                    return Ok(false);
                };
                if !done {
                    return Err("WebView2 rejected the trusted pointer event".into());
                }
                if self.stage == Stage::Press {
                    self.input = Some(mouse(&page.view, false, self.pos)?);
                    self.stage = Stage::Release;
                } else {
                    self.stage = Stage::Selected;
                }
            }
            Stage::Selected if id_at(browser, &self.fixture.url("b")) == Some(self.b) => {
                if self.selected_tab != tab || !self.original_c_is_preserved(browser) {
                    return Err(
                        "Selected visit opened in an unrelated tab or changed original C".into(),
                    );
                }
                self.fixture.graph(
                    browser,
                    &[
                        ("a", self.a, None),
                        ("b", self.b, Some(self.a)),
                        ("c", self.c, Some(self.a)),
                    ],
                )?;
                self.fixture.go(browser, "d");
                self.stage = Stage::D;
            }
            Stage::D => {
                let Some(d) = id_at(browser, &self.fixture.url("d")) else {
                    return Ok(false);
                };
                if self.selected_tab != tab || !self.original_c_is_preserved(browser) {
                    return Err("Navigation from selected B changed the original C tab".into());
                }
                self.fixture.graph(
                    browser,
                    &[
                        ("a", self.a, None),
                        ("b", self.b, Some(self.a)),
                        ("c", self.c, Some(self.a)),
                        ("d", d, Some(self.b)),
                    ],
                )?;
                writeln!(self.log,"Legacy entries stayed list-only; trusted tree selection reused B; next D is B's child")?;
                persist_check(browser, false, false)?;
                return Ok(true);
            }
            Stage::Held
                if fs::read_to_string(self.fixture.root.join("received"))
                    .ok()
                    .as_ref()
                    == Some(&self.fixture.nonce) =>
            {
                if self.fixture.phase == "overlap" {
                    // Preserve the first slow controller during the overlapping
                    // command. Its real pending request has reached the server.
                    if page.generation != self.original_generation || !page.loading {
                        return Err("No owned in-flight navigation at overlap boundary".into());
                    }
                    self.fixture.go(browser, "c");
                    self.stage = Stage::OverlapC;
                    return Ok(false);
                }
                if self.fixture.phase == "clear" {
                    browser.handle(UiCommand::ClearHistory);
                    self.fixture.graph(browser, &[])?;
                } else {
                    settings(browser, false)?;
                    settings(browser, true)?;
                    self.fixture.graph(browser, &[("a", self.a, None)])?;
                }
                self.check_late_list(browser, false)?;
                persist_check(browser, self.fixture.phase == "clear", true)?;
                fs::write(self.fixture.root.join("release"), &self.fixture.nonce)?;
                self.stage = Stage::Late;
            }
            Stage::Late
                if !page.loading
                    && page.view.url().is_ok_and(|u| u == self.fixture.url("slow")) =>
            {
                if poll_script(&mut self.probe, &page.view, SLOW_READY)?.as_deref() != Some("true")
                {
                    return Ok(false);
                }

                self.check_late_list(browser, false)?;
                if self.fixture.phase == "clear" {
                    self.fixture.graph(browser, &[])?;
                } else {
                    self.fixture.graph(browser, &[("a", self.a, None)])?;
                }
                persist_check(browser, false, true)?;
                // Positive control must use the existing tab. Creating another
                // tab here would hide a permanently quarantined controller.
                self.fixture.go(browser, "d");
                self.stage = Stage::FreshD;
            }
            Stage::OverlapC
                if browser.current_url() == self.fixture.url("c")
                    && !page.loading
                    && page.view.url().is_ok_and(|u| u == self.fixture.url("c")) =>
            {
                if poll_script(&mut self.probe, &page.view, C_READY)?.as_deref() != Some("true") {
                    return Ok(false);
                }
                if page.generation != self.original_generation
                    || page.history.borrow().current_id().is_some()
                {
                    return Err(
                        "The overlapping destination was not the ambiguous original controller"
                            .into(),
                    );
                }
                self.fixture.graph(browser, &[("a", self.a, None)])?;
                self.check_late_list(browser, false)?;
                // The fixture can either observe the browser cancelling the
                // old HTTP response, or release it after C has truly loaded.
                fs::write(self.fixture.root.join("release"), &self.fixture.nonce)?;
                self.stage = Stage::OverlapSettled;
            }
            Stage::OverlapSettled
                if fs::read_to_string(self.fixture.root.join("slow-settled"))
                    .ok()
                    .is_some_and(|marker| {
                        marker == format!("{}:cancelled", self.fixture.nonce)
                            || marker == format!("{}:sent", self.fixture.nonce)
                    }) =>
            {
                if page.loading || !page.view.url().is_ok_and(|u| u == self.fixture.url("c")) {
                    return Err("Superseded request overtook the verified C document".into());
                }
                self.fixture.graph(browser, &[("a", self.a, None)])?;
                self.check_late_list(browser, false)?;
                self.fixture.go(browser, "d");
                self.stage = Stage::FreshD;
            }
            Stage::ReloadSeed => {
                if poll_script(&mut self.probe, &page.view, "document.readyState==='complete' && document.querySelector('main')?.dataset.response==='1' && !!(document.querySelector('main').dataset.seed='old')")?.as_deref() != Some("true") {
                    return Ok(false);
                }
                browser.handle(UiCommand::Reload);
                self.stage = Stage::Reloaded;
            }
            Stage::Reloaded if id_at(browser, &self.fixture.url("a")) == Some(self.a) => {
                if poll_script(&mut self.probe, &page.view, "document.readyState==='complete' && document.querySelector('main')?.dataset.response==='2' && !document.querySelector('main').dataset.seed")?.as_deref() != Some("true") {
                    return Ok(false);
                }
                if page.generation != self.original_generation {
                    return Err("Reload replaced the original controller".into());
                }
                self.fixture.graph(browser, &[("a", self.a, None)])?;
                self.fixture.go(browser, "b");
                self.stage = Stage::ReloadChild;
            }
            Stage::ReloadChild => {
                let Some(b) = id_at(browser, &self.fixture.url("b")) else {
                    return Ok(false);
                };
                self.fixture
                    .graph(browser, &[("a", self.a, None), ("b", b, Some(self.a))])?;
                persist_check(browser, false, false)?;
                writeln!(self.log,"Reload served a fresh A document on its original controller; retained A ID and B parent")?;
                return Ok(true);
            }
            Stage::Failed => {
                let Some(failed) = self.failed_request.as_ref().and_then(|f| f.result.get()) else {
                    return Ok(false);
                };
                if !failed {
                    return Err(
                        "Deliberate socket close did not yield an unsuccessful WebView2 navigation"
                            .into(),
                    );
                }
                if page.generation != self.original_generation {
                    return Err("Failed navigation replaced the original controller".into());
                }
                if page.loading || !page.history.borrow().can_end_loading_hint() {
                    return Ok(false);
                }
                if page.history.borrow().current_id().is_some() {
                    return Err("Failed native navigation retained a parent identity".into());
                }
                self.fixture.graph(browser, &[("a", self.a, None)])?;
                self.check_late_list(browser, false)?;
                self.failed_request.take();
                self.fixture.go(browser, "b");
                self.stage = Stage::HashB;
            }
            Stage::Spa => {
                // Each history API has its own fresh A, so the second operation
                // cannot pass merely because the first already broke lineage.
                let (method, dest) = if self.fixture.phase == "push" {
                    ("pushState", "spa-push")
                } else {
                    ("replaceState", "spa-replace")
                };
                let a = serde_json::to_string(&self.fixture.url("a"))?;
                let url = serde_json::to_string(&self.fixture.url(dest))?;
                let script = format!("(()=>{{const m=document.querySelector('main'); if(document.readyState!=='complete'||m?.textContent!=='a')return false; if(location.href==={a}){{m.dataset.sameDocument='fixture';history.{method}({{fixture:1}},'',{url})}}return location.href==={url}&&m.dataset.sameDocument==='fixture'&&history.state?.fixture===1}})()");
                if poll_script(&mut self.probe, &page.view, &script)?.as_deref() != Some("true")
                    || !page.view.url().is_ok_and(|s| s == self.fixture.url(dest))
                    || !page.history.borrow().can_end_loading_hint()
                    || page.history.borrow().current_id().is_some()
                {
                    return Ok(false);
                }
                if page.generation != self.original_generation {
                    return Err("SPA replaced A's original controller".into());
                }
                self.fixture.graph(browser, &[("a", self.a, None)])?;
                self.check_late_list(browser, false)?;
                self.fixture.go(browser, "b");
                self.stage = Stage::HashB;
            }
            Stage::SplitHome if tab != self.original_tab && browser.current_url() == NEW_TAB => {
                if page.loading
                    || poll_script(&mut self.probe, &page.view, HOME_READY)?.as_deref()
                        != Some("true")
                {
                    return Ok(false);
                }
                if browser.data.tabs.len() != 2
                    || !browser
                        .data
                        .tabs
                        .iter()
                        .any(|t| t.id == self.original_tab && t.url == self.fixture.url("a"))
                    || browser
                        .pages
                        .get(&self.original_tab)
                        .is_none_or(|p| p.generation != self.original_generation)
                    || page.generation == self.original_generation
                {
                    return Err("New tab did not preserve A alongside a distinct controller".into());
                }
                self.fixture.graph(browser, &[("a", self.a, None)])?;
                self.check_late_list(browser, false)?;
                self.selected_tab = tab;
                self.other_generation = page.generation;
                queue_ui(
                    browser,
                    UiCommand::Navigate {
                        value: self.fixture.url("b"),
                    },
                )?;
                self.stage = Stage::SplitB;
            }
            Stage::SplitB => {
                let Some(b) = id_at(browser, &self.fixture.url("b")) else {
                    return Ok(false);
                };
                if tab != self.selected_tab || page.generation != self.other_generation {
                    return Err("Split B lacks distinct tab/controller".into());
                }
                self.b = b;
                self.fixture
                    .graph(browser, &[("a", self.a, None), ("b", self.b, None)])?;
                queue_ui(
                    browser,
                    UiCommand::Split {
                        operation: Operation::Open {
                            tab: self.original_tab,
                        },
                    },
                )?;
                self.stage = Stage::SplitOpened;
            }
            Stage::SplitOpened if browser.data.split.is_some() => {
                let split = browser.data.split.ok_or("Real split did not open")?;
                if split.tab(Pane::First) != self.selected_tab
                    || split.tab(Pane::Second) != self.original_tab
                {
                    return Err("Split does not own expected tab pair".into());
                }
                queue_ui(
                    browser,
                    UiCommand::Split {
                        operation: Operation::Navigate {
                            pane: Pane::Second,
                            value: self.fixture.url("c"),
                        },
                    },
                )?;
                self.stage = Stage::SplitC;
            }
            Stage::SplitC => {
                let Some(c) = pane_visit(
                    browser,
                    self.original_tab,
                    &self.fixture.url("c"),
                    self.original_generation,
                ) else {
                    return Ok(false);
                };
                if pane_visit(
                    browser,
                    self.selected_tab,
                    &self.fixture.url("b"),
                    self.other_generation,
                ) != Some(self.b)
                {
                    return Err("B pane lost its independent identity".into());
                }
                self.c = c;
                self.fixture.graph(
                    browser,
                    &[
                        ("a", self.a, None),
                        ("b", self.b, None),
                        ("c", c, Some(self.a)),
                    ],
                )?;
                queue_ui(
                    browser,
                    UiCommand::Split {
                        operation: Operation::Navigate {
                            pane: Pane::First,
                            value: self.fixture.url("d"),
                        },
                    },
                )?;
                self.stage = Stage::SplitD;
            }
            Stage::SplitD => {
                let Some(d) = pane_visit(
                    browser,
                    self.selected_tab,
                    &self.fixture.url("d"),
                    self.other_generation,
                ) else {
                    return Ok(false);
                };
                if pane_visit(
                    browser,
                    self.original_tab,
                    &self.fixture.url("c"),
                    self.original_generation,
                ) != Some(self.c)
                {
                    return Err("C pane lost its independent identity".into());
                }
                self.fixture.graph(
                    browser,
                    &[
                        ("a", self.a, None),
                        ("b", self.b, None),
                        ("c", self.c, Some(self.a)),
                        ("d", d, Some(self.b)),
                    ],
                )?;
                self.check_appended_list(browser, &["b", "c", "d"])?;
                persist_check(browser, false, false)?;
                writeln!(self.log,"Two visible split controllers: C descended from A, D independently descended from B")?;
                return Ok(true);
            }
            Stage::HashSeed => {
                if poll_script(&mut self.probe, &page.view, HASH_SEED)?.as_deref() != Some("true") {
                    return Ok(false);
                }
                self.fixture.go(browser, "a#section");
                self.stage = Stage::Hash;
            }
            Stage::Hash
                if page
                    .view
                    .url()
                    .is_ok_and(|u| u == self.fixture.url("a#section")) =>
            {
                if poll_script(&mut self.probe, &page.view, HASH_READY)?.as_deref() != Some("true")
                {
                    return Ok(false);
                }
                // Do not demand the Wry full-document loading event here.
                // SourceChanged, not NavigationCompleted, establishes hash.
                if page.history.borrow().current_id().is_some()
                    || !page.history.borrow().can_end_loading_hint()
                {
                    return Ok(false);
                }
                if page.generation != self.original_generation {
                    return Err("Hash replaced A's controller".into());
                }
                self.fixture.graph(browser, &[("a", self.a, None)])?;
                self.check_late_list(browser, false)?;
                self.fixture.go(browser, "b");
                self.stage = Stage::HashB;
            }
            Stage::HashB => {
                let Some(b) = id_at(browser, &self.fixture.url("b")) else {
                    return Ok(false);
                };
                self.b = b;
                self.fixture
                    .graph(browser, &[("a", self.a, None), ("b", b, None)])?;
                self.check_appended_list(browser, &["b"])?;
                self.fixture.go(browser, "c");
                self.stage = Stage::HashC;
            }
            Stage::HashC => {
                let Some(c) = id_at(browser, &self.fixture.url("c")) else {
                    return Ok(false);
                };
                self.fixture.graph(
                    browser,
                    &[
                        ("a", self.a, None),
                        ("b", self.b, None),
                        ("c", c, Some(self.b)),
                    ],
                )?;
                self.check_appended_list(browser, &["b", "c"])?;
                persist_check(browser, false, false)?;
                writeln!(self.log,"{} boundary left history unchanged; B restarted as root, C attached to B in the original tab", self.fixture.phase)?;
                return Ok(true);
            }
            Stage::FreshD => {
                let Some(d) = id_at(browser, &self.fixture.url("d")) else {
                    return Ok(false);
                };
                if d <= self.a {
                    return Err("Stale ID was recycled after recording boundary".into());
                }
                self.check_late_list(browser, true)?;
                persist_check(browser, false, false)?;
                if self.fixture.phase == "clear" {
                    self.fixture.graph(browser, &[("d", d, None)])?;
                } else {
                    self.fixture
                        .graph(browser, &[("a", self.a, None), ("d", d, None)])?;
                }
                if self.fixture.phase == "overlap" {
                    writeln!(self.log,"Slow request superseded by C; D recovered as root in original tab (controller rebound: {})",page.generation!=self.original_generation)?;
                } else {
                    writeln!(self.log,"Held HTTP document finished after recording boundary; same tab recorded new root D")?;
                }
                return Ok(true);
            }
            _ => {}
        }
        Ok(false)
    }
}
pub(super) fn run() -> Result<()> {
    let fixture = Fixture::read()?;
    let mut log = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(fixture.root.join("results.log"))?;
    let mut events = EventLoopBuilder::<WindowMessage>::with_user_event().build();
    // Seed the existing flat format only; the test must never seed the graph.
    let mut data = BrowserData {
        tabs: vec![Tab::new()],
        ..Default::default()
    }
    .clean();
    data.account_prompt_seen = true;
    for (label, title) in [("old1", "Legacy one"), ("old2", "Legacy two")] {
        data.history.push(HistoryEntry {
            url: fixture.url(label),
            title: title.into(),
            visited_at: 1,
        });
    }
    let options = WindowOptions {
        private_mode: false,
        downloads: Default::default(),
        local_profiles: Catalog::load(&super::app_root())?,
        vpn_vault: Default::default(),
        vpn_port: None,
        vpn_running: false,
        system_vpn_active: false,
    };
    let mut browser = create_browser(&events, &events.create_proxy(), data, options, None)?;
    let start = Instant::now();
    let mut runner = Harness {
        fixture: &fixture,
        log: &mut log,
        stage: Stage::Home,
        a: 0,
        b: 0,
        c: 0,
        probe: None,
        input: None,
        pos: [0.; 2],
        selected_tab: 0,
        before_slow: Vec::new(),
        original_tab: 0,
        original_generation: 0,
        mode_token: None,
        other_generation: 0,
        failed_request: None,
    };
    let mut result: Result<()> = Err("Native fixture ended before all assertions".into());
    let mut ended = false;
    events.run_return(|event, _, flow| {
        if ended {
            *flow = ControlFlow::Exit;
            return;
        }
        *flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(30));
        let step = if start.elapsed() > Duration::from_secs(85) {
            Err(format!("Timeout at {:?}", runner.stage).into())
        } else {
            match event {
                Event::UserEvent(WindowMessage::Browser { window, event })
                    if window == browser.window.id() =>
                {
                    (|| -> Result<bool> {
                        runner.observe_event(&event)?;
                        if matches!(&event, AppEvent::Ui(UiCommand::NewTab))
                            && runner.fixture.phase == "split"
                        {
                            if runner.stage != Stage::SplitHome
                                || browser.active_id() != runner.original_tab
                                || browser.data.tabs.len() != 1
                            {
                                return Err(
                                    "Queued NewTab dispatched outside the expected A window state"
                                        .into(),
                                );
                            }
                            writeln!(
                                runner.log,
                                "Dispatching queued NewTab via owner-window UserEvent"
                            )?;
                        }
                        let opening_history =
                            matches!(&event, AppEvent::Ui(UiCommand::ShowHistory));
                        if opening_history {
                            writeln!(
                                runner.log,
                                "Dispatching queued ShowHistory via owner-window UserEvent"
                            )?;
                        }
                        let mode_event = matches!(&event, AppEvent::HistoryMode(_));
                        dispatch_browser_event(&mut browser, event);
                        if mode_event {
                            let window = browser.window.id();
                            super::history_mode_host::process(
                                std::slice::from_mut(&mut browser),
                                0,
                                window,
                                &Default::default(),
                                &PendingHistoryClear::default(),
                                Some(&super::profile_root().join("browser-data.json")),
                            );
                        }
                        if opening_history {
                            writeln!(runner.log, "ShowHistory dispatch returned")?;
                        }
                        Ok(false)
                    })()
                }
                Event::UserEvent(_) => Err("Foreign window event in fixture".into()),
                // Let the native UI thread drain its event batch before each action.
                Event::MainEventsCleared if browser.ready => runner.advance(&mut browser),
                _ => Ok(false),
            }
        };
        match step {
            Ok(false) => {}
            Ok(true) => {
                ended = true;
                result = Ok(());
                *flow = ControlFlow::Exit;
            }
            Err(e) => {
                let _ = runner.snapshot(&browser);
                let _ = writeln!(runner.log, "FAIL {:?}: {e}", runner.stage);
                ended = true;
                result = Err(e);
                *flow = ControlFlow::Exit;
            }
        }
    });
    result?;
    writeln!(log, "PASS: {} verified", fixture.phase)?;
    Ok(())
}
