//! Read-only WebView2 target observations on a disposable, hosted fixture.
//! A target level is not a measurement of resident pages or a memory saving.
use super::super::{
    create_browser, dispatch_browser_event, profile_root, AppEvent, Browser, LivePage, UiCommand,
    WindowMessage, WindowOptions,
};
use literust_browser::{
    local_profiles::Catalog,
    storage::{BrowserData, Tab},
    tab_groups::Color,
    tab_resources::{BackgroundPolicy, Mode},
};
use std::{
    env,
    error::Error,
    ffi::OsStr,
    fs,
    io::Write,
    path::PathBuf,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};
use tao::{
    event::Event,
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::run_return::EventLoopExtRunReturn,
};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL as Level,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW as LOW,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL as NORMAL,
};
use windows::core::{IUnknown, Interface};
use wry::WebViewExtWindows;

const READY:&str="document.readyState==='complete' && location.href==='about:blank' && !!document.getElementById('clock') && !!document.getElementById('q')";
const SEED:&str="(()=>{if(!document.getElementById('q')||Object.hasOwn(window,'__lrHintProof'))return false;const q=document.getElementById('q');q.value='owned hint fixture draft';Object.defineProperty(window,'__lrHintProof',{value:q});return window.__lrHintProof===q})()";
const VERIFY:&str="document.readyState==='complete' && location.href==='about:blank' && window.__lrHintProof===document.getElementById('q') && window.__lrHintProof?.value==='owned hint fixture draft'";
const ROWS: [&str; 6] = [
    "ok: explicit BrowserPages with Manual retention",
    "ok: ordinary Home starts visible and Normal with an owned DOM marker",
    "ok: same Home hidden and Low; pinned Home visible and Normal",
    "ok: same Home still Low; pinned Home hidden and Normal; loopback visible and Normal",
    "ok: same Home visible and Normal after owner selection; both controls still Normal",
    "PASS: target controller, generation, navigation and document marker retained",
];
fn isolated() -> Result<PathBuf, Box<dyn Error>> {
    for (key, expected) in [
        ("LITERUST_HINT_GATE", "1"),
        ("GITHUB_ACTIONS", "true"),
        ("RUNNER_ENVIRONMENT", "github-hosted"),
        ("RUNNER_OS", "Windows"),
        ("RUNNER_ARCH", "X64"),
        ("GITHUB_REPOSITORY", "m1rak03/LiteRust"),
        ("GITHUB_REF", "refs/heads/dot/0.23-performance-preview"),
    ] {
        if env::var(key).as_deref() != Ok(expected) {
            return Err("Hosted preview hint gate required".into());
        }
    }
    if env::vars_os().any(|(k, _)| {
        k.to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("WEBVIEW2_")
    }) {
        return Err("Overridden WebView2 environment not allowed".into());
    }
    let tmp = fs::canonicalize(env::var_os("RUNNER_TEMP").ok_or("Missing temp")?)?;
    let supplied =
        PathBuf::from(env::var_os("LITERUST_SESSION_TEST_ROOT").ok_or("Missing session root")?);
    let root = fs::canonicalize(&supplied)?;
    if !supplied.is_absolute()
        || root.parent() != Some(tmp.as_path())
        || !root
            .file_name()
            .and_then(OsStr::to_str)
            .is_some_and(|v| v.starts_with("literust-hint-"))
        || fs::canonicalize(env::var_os("LOCALAPPDATA").ok_or("Missing app data")?)? != root
        || !profile_root().starts_with(&supplied)
        || fs::read_dir(&root)?.next().is_some()
    {
        return Err("Fresh isolated hint root required".into());
    }
    Ok(root)
}
fn native(p: &LivePage) -> Result<(bool, Level), &'static str> {
    let mut v = Default::default();
    unsafe { p.view.controller().IsVisible(&mut v) }.map_err(|_| "Native visibility unreadable")?;
    let c = p
        .view
        .webview()
        .cast::<ICoreWebView2_19>()
        .map_err(|_| "Native target getter unsupported")?;
    let mut level = Level(-1);
    unsafe { c.MemoryUsageTargetLevel(&mut level) }.map_err(|_| "Native target getter failed")?;
    if p.foreground != v.as_bool() {
        return Err("Host/native visibility disagreed");
    }
    Ok((v.as_bool(), level))
}
fn check(b: &Browser, id: u64, visible: bool, level: Level) -> Result<(), &'static str> {
    let p = b.pages.get(&id).ok_or("Expected live page")?;
    if p.loading || native(p)? != (visible, level) {
        return Err("Unexpected native target or visibility");
    }
    Ok(())
}
struct Stamp(IUnknown, u64, u64);
impl Stamp {
    fn take(p: &LivePage) -> Result<Self, &'static str> {
        Ok(Self(
            p.view
                .controller()
                .cast::<IUnknown>()
                .map_err(|_| "Native controller identity unavailable")?,
            p.generation,
            p.navigation_serial.get(),
        ))
    }
    fn check(&self, p: &LivePage) -> Result<(), &'static str> {
        let other = Self::take(p).map_err(|_| "identity-read")?;
        // Exactly the former short-circuit guard, with the first failed
        // category reported. Never log the identity, numbers or page content.
        if other.0 != self.0 {
            Err("controller-identity")
        } else if other.1 != self.1 {
            Err("generation")
        } else if other.2 != self.2 {
            Err("navigation-serial")
        } else if p.loading {
            Err("loading")
        } else {
            Ok(())
        }
    }
}
fn select(b: &Browser, id: u64) -> Result<(), &'static str> {
    let index = b
        .data
        .tabs
        .iter()
        .position(|t| t.id == id)
        .ok_or("Selection owner missing")?;
    b.proxy
        .send_event(AppEvent::Ui(UiCommand::SelectTab {
            index,
            tab_id: Some(id),
        }))
        .then_some(())
        .ok_or("Owner queue unavailable")
}
fn probe(p: &LivePage, script: &str) -> Result<Arc<OnceLock<bool>>, &'static str> {
    let slot = Arc::new(OnceLock::new());
    let cb = slot.clone();
    p.view
        .evaluate_script_with_callback(script, move |value| {
            let _ = cb.set(value.trim() == "true");
        })
        .map_err(|_| "DOM callback dispatch failed")?;
    Ok(slot)
}
pub(crate) fn run() -> Result<(), Box<dyn Error>> {
    let root = isolated()?;
    let port = env::var("LITERUST_HINT_PORT")?.parse::<u16>()?;
    if port == 0 {
        return Err("Invalid loopback port".into());
    }
    let url = format!("http://127.0.0.1:{port}/owned-hint-control");
    let mut log = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(root.join("results.log"))?;
    let mut data = BrowserData {
        tabs: vec![Tab::new(), Tab::new(), Tab::web(&url)],
        active: 0,
        ..BrowserData::default()
    }
    .clean();
    data.account_prompt_seen = true;
    data.background_policy = BackgroundPolicy::BrowserPages;
    data.resource_mode = Some(Mode::Manual);
    data.auto_discard = false;
    let (target, pinned, site) = (data.tabs[0].id, data.tabs[1].id, data.tabs[2].id);
    if !data.tab_groups.create(
        &mut data.tabs,
        &mut data.active,
        &[pinned],
        "Hint control",
        Color::Teal,
    ) {
        return Err("Pin fixture group unavailable".into());
    }
    let group = data
        .tabs
        .iter()
        .find(|t| t.id == pinned)
        .and_then(|t| t.group)
        .ok_or("Missing fixture group")?;
    data.tab_groups
        .toggle_pin(&mut data.tabs, &mut data.active, group);
    if data.tabs[data.active].id != target {
        return Err("Unexpected start".into());
    }
    let options = WindowOptions {
        private_mode: false,
        downloads: Default::default(),
        local_profiles: Catalog::load(&super::super::app_root())?,
        vpn_vault: Default::default(),
        vpn_port: None,
        vpn_running: false,
        system_vpn_active: false,
    };
    let mut events = EventLoopBuilder::<WindowMessage>::with_user_event().build();
    let mut b = create_browser(&events, &events.create_proxy(), data, options, None)?;
    let start = Instant::now();
    let mut result = Err("Native target test timed out");
    let mut stage = 0usize;
    let mut selects = Vec::new();
    let mut identities: Vec<(u64, Stamp)> = Vec::new();
    let mut callback: Option<Arc<OnceLock<bool>>> = None;
    events.run_return(|ev, _, flow| {
        *flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(35));
        if start.elapsed() > Duration::from_secs(40) {
            *flow = ControlFlow::Exit;
            return;
        }
        match ev {
            Event::UserEvent(WindowMessage::Browser { window, event }) => {
                if window != b.window.id() {
                    result = Err("Unexpected window");
                    *flow = ControlFlow::Exit;
                    return;
                }
                if let AppEvent::Ui(UiCommand::SelectTab { tab_id, .. }) = &event {
                    if selects.len() >= 3 {
                        result = Err("Unexpected extra selection");
                        *flow = ControlFlow::Exit;
                        return;
                    }
                    selects.push(*tab_id);
                }
                dispatch_browser_event(&mut b, event);
                return;
            }
            Event::MainEventsCleared => {}
            _ => return,
        }
        b.poll_release(Instant::now());
        if !b.ready {
            return;
        }
        let step = (|| -> Result<bool, &'static str> {
            if b.private_mode
                || b.appearance_open
                || b.data.split.is_some()
                || b.resource_mode() != Mode::Manual
                || b.data.background_policy != BackgroundPolicy::BrowserPages
                || !b
                    .data
                    .tab_groups
                    .entries()
                    .iter()
                    .any(|g| g.id == group && g.pinned)
                || b.data
                    .tabs
                    .iter()
                    .find(|t| t.id == pinned)
                    .and_then(|t| t.group)
                    != Some(group)
            {
                return Err("Fixture scope changed");
            }
            for (id, s) in &identities {
                let role = if *id == target {
                    "target"
                } else if *id == pinned {
                    "pinned"
                } else {
                    "loopback"
                };
                let Some(p) = b.pages.get(id) else {
                    let _ = writeln!(
                        log,
                        "FAIL_HINT_STAMP stage={stage} role={role} cause=missing-controller"
                    );
                    return Err("Controller lost");
                };
                if let Err(cause) = s.check(p) {
                    let _ = writeln!(
                        log,
                        "FAIL_HINT_STAMP stage={stage} role={role} cause={cause}"
                    );
                    return Err("Controller or document changed");
                }
                if *id != target && native(p)?.1 != NORMAL {
                    return Err("Protected control not Normal");
                }
            }
            match stage {
                0 => {
                    let Some(p) = b.pages.get(&target) else {
                        return Ok(false);
                    };
                    if b.active_id() != target
                        || p.loading
                        || !p.allow_internal_navigation.get()
                        || p.pending_html_navigation.get()
                    {
                        return Ok(false);
                    }
                    if let Some(wait) = &callback {
                        match wait.get() {
                            None => return Ok(false),
                            Some(false) => {
                                callback = None;
                                return Ok(false);
                            }
                            Some(true) => {}
                        }
                    } else {
                        callback = Some(probe(p, READY)?);
                        return Ok(false);
                    }
                    check(&b, target, true, NORMAL)?;
                    identities.push((target, Stamp::take(p)?));
                    callback = Some(probe(p, SEED)?);
                }
                1 => {
                    match callback.as_ref().and_then(|v| v.get()) {
                        None => return Ok(false),
                        Some(false) => return Err("Cannot seed document"),
                        Some(true) => {}
                    }
                    check(&b, target, true, NORMAL)?;
                    select(&b, pinned)?;
                }
                2 => {
                    let Some(p) = b.pages.get(&pinned) else {
                        return Ok(false);
                    };
                    if b.active_id() != pinned
                        || p.loading
                        || !p.allow_internal_navigation.get()
                        || p.pending_html_navigation.get()
                    {
                        return Ok(false);
                    }
                    if selects != [Some(pinned)] {
                        return Err("First owner selection missing");
                    }
                    check(&b, target, false, LOW)?;
                    check(&b, pinned, true, NORMAL)?;
                    identities.push((pinned, Stamp::take(p)?));
                    select(&b, site)?;
                }
                3 => {
                    let Some(p) = b.pages.get(&site) else {
                        return Ok(false);
                    };
                    if b.active_id() != site || p.loading || !p.view.url().is_ok_and(|u| u == url) {
                        return Ok(false);
                    }
                    if selects != [Some(pinned), Some(site)] {
                        return Err("Second owner selection missing");
                    }
                    check(&b, target, false, LOW)?;
                    check(&b, pinned, false, NORMAL)?;
                    check(&b, site, true, NORMAL)?;
                    identities.push((site, Stamp::take(p)?));
                    select(&b, target)?;
                }
                4 => {
                    if b.active_id() != target {
                        return Ok(false);
                    }
                    if selects != [Some(pinned), Some(site), Some(target)] {
                        return Err("Foreground owner selection missing");
                    }
                    check(&b, target, true, NORMAL)?;
                    check(&b, pinned, false, NORMAL)?;
                    check(&b, site, false, NORMAL)?;
                    callback = Some(probe(&b.pages[&target], VERIFY)?);
                }
                5 => {
                    match callback.as_ref().and_then(|v| v.get()) {
                        None => return Ok(false),
                        Some(false) => return Err("Document state lost"),
                        Some(true) => {}
                    }
                    if b.active_id() != target || b.pages.len() != 3 {
                        return Err("Wrong final cohort");
                    }
                    check(&b, target, true, NORMAL)?;
                    check(&b, pinned, false, NORMAL)?;
                    check(&b, site, false, NORMAL)?;
                }
                _ => return Err("Invalid test stage"),
            }
            writeln!(log, "{}", ROWS[stage]).map_err(|_| "Write receipt")?;
            stage += 1;
            Ok(stage == ROWS.len())
        })();
        match step {
            Ok(false) => {}
            Ok(true) => {
                result = Ok(());
                *flow = ControlFlow::Exit
            }
            Err(e) => {
                result = Err(e);
                *flow = ControlFlow::Exit
            }
        }
    });
    result.map_err(Into::into)
}
