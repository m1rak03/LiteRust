//! Owned Windows/WebView2 acceptance driver. The normal application event loop
//! executes every mutation, callback, save and separate-window restore.
//! No remote debugging listener, injected IPC, OS-wide input or existing profile.
mod cold_restore;
mod cold_restore_contract;
mod cold_restore_seed;
mod decision;
mod goal;
mod lab_many;
mod lab_many_contract;
mod lab_receipt;
#[path = "navigation_checkpoint_layout_fixture.rs"]
mod layout;
mod live;
mod pencil;
mod pencil_failure;
mod pencil_title;
mod queue;
mod snapshot;
use super::{AppEvent, Browser, UiCommand};
use literust_browser::{
    page_evidence::Kind,
    protected_data,
    smart_close::Form,
    storage::{BrowserData, Language, Tab, NEW_TAB},
    work_items::WorkData,
};
use serde_json::{json, Value};
use std::{
    cell::Cell,
    env, fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
use windows::core::HSTRING;
use wry::{WebView, WebViewExtWindows};

fn fixture_enabled(v: &WebView) -> Result<bool> {
    use windows::Win32::{Foundation::HWND, UI::Input::KeyboardAndMouse::IsWindowEnabled};
    let mut child = HWND::default();
    unsafe {
        v.controller().ParentWindow(&mut child)?;
        Ok(IsWindowEnabled(child).as_bool())
    }
}
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const WHY: &str = "Native checkpoint";
const NOTE: &str = "Only local notes";
const WORD: &str = "Bluejayquartz";
const DRAFT: &str = "Owned unsaved fixture";
const LIMIT: u64 = 1024 * 1024;
fn seed(phase: &str, url: &str) -> BrowserData {
    if phase == "queue" {
        return queue::seed(url);
    }
    if snapshot::phase(phase) {
        return snapshot::seed(url);
    }
    let mut data = BrowserData {
        profile: Rc::new(literust_browser::storage::ProfileData {
            account_prompt_seen: true,
            browser_settings: literust_browser::storage::BrowserSettings {
                language: Language::En,
                background_links: phase == "evidence",
                ..Default::default()
            },
            ..Default::default()
        }),
        ..Default::default()
    };
    if phase == "layout" {
        layout::seed(&mut data, url);
        return data.clean();
    }
    match phase {
        "cold-restore" => cold_restore_seed::seed(&mut data),
        "performance-lab-many" => lab_many_contract::seed(&mut data),
        "decision" => decision::seed_allocator(&mut data, url),
        "goal" => goal::seed_goal(&mut data, url),
        "smart" => {
            data.tabs.push(Tab::web(url));
            data.active = 1;
        }
        "checkpoint" | "evidence" => data.tabs = vec![Tab::web(url)],
        "context-copy" => {
            let id = data
                .create_workspace("Fixture named")
                .expect("fixture workspace");
            data.workspace.current = Some(id);
            data.workspace.ordinary = Some(literust_browser::workspaces::TabSession {
                tabs: vec![Tab::new()],
                ..Default::default()
            });
            data.tabs = vec![Tab::web(url)];
            let session = data.tab_session();
            data.task_checkpoints
                .save(
                    literust_browser::task_checkpoint::CheckpointSource::from(&session)
                        .in_workspace(id),
                    WHY,
                    NOTE,
                    10,
                )
                .expect("fixture checkpoint");
        }
        "pencil" => {
            data.tabs = vec![Tab::web(url)];
            // Deterministic separate dock plane; no hover overlay while
            // the external driver verifies the page-local native child.
            data.sidebar.mode = "pinned".into();
        }
        p if live::phase(p) => data.tabs = vec![Tab::web(url)],
        _ => (),
    }
    data.clean()
}
fn open_bounded(bytes: &[u8]) -> Result<Vec<u8>> {
    if bytes.is_empty() || bytes.len() >= LIMIT as usize || !bytes.starts_with(b"LiteRustDPAPI1\0")
    {
        return Err("Expected bounded Windows-protected primary".into());
    }
    Ok(protected_data::open(bytes)?)
}
fn opened(bytes: &[u8]) -> Result<BrowserData> {
    Ok(serde_json::from_slice(&open_bounded(bytes)?)?)
}
fn primary(path: &Path) -> Result<BrowserData> {
    if fs::symlink_metadata(path)?.len() >= LIMIT {
        return Err("Unexpected fixture size".into());
    }
    opened(&fs::read(path)?)
}
fn check_work(data: &BrowserData, title: &str) -> Result<()> {
    let [item] = data.work_items.entries() else {
        return Err("Expected exactly one work item".into());
    };
    if serde_json::to_value(&data.work_items)?["high_water"] != 1
        || item.id != 1
        || item.revision != 1
        || item.done
        || !matches!(&item.data,WorkData::Task{title:t,checklist} if t==title && checklist.is_empty())
    {
        return Err("Work item identity, revision, state or literal changed".into());
    }
    Ok(())
}
fn safe_reopen(bytes: &[u8], title: &str) -> Result<()> {
    let d = opened(bytes)?;
    check_work(&d, title)?;
    minimal_startup(d)
}
fn minimal_startup(d: BrowserData) -> Result<()> {
    // Reject other profile features, remote URLs, windows, groups and changes
    // to defaults before the ordinary startup loader sees the relayed bytes.
    let mut expected = seed("work", "");
    expected.work_items = d.work_items.clone();
    expected.placement = d.placement;
    let [t] = d.tabs.as_slice() else {
        return Err("Unexpected startup tabs".into());
    };
    if t.url != NEW_TAB || t.id == 0 || !matches!(t.title.as_str(), "Новая вкладка" | "New tab")
    {
        return Err("Unexpected startup tab".into());
    }
    expected.tabs[0].id = t.id;
    expected.tabs[0].title.clone_from(&t.title);
    if serde_json::to_value(d)? != serde_json::to_value(expected)? {
        return Err("Not the minimal synthetic work profile".into());
    }
    Ok(())
}

pub(super) fn live_fixture_browser_args() -> Option<&'static str> {
    live::browser_args()
}

pub(super) fn run() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args != ["--session-self-test", "navigation-workflows"]
        || env::vars_os().any(|(k, _)| {
            k.to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("WEBVIEW2_")
        })
    {
        return Err("Unexpected native fixture arguments or WebView overrides".into());
    }
    let nonce = env::var("LITERUST_WF_NONCE")?;
    let phase = env::var("LITERUST_WF_PHASE")?;
    let port: u16 = env::var("LITERUST_WF_PORT")?.parse()?;
    if nonce.len() != 32
        || !nonce
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || port == 0
        || !(queue::phase(&phase)
            || live::phase(&phase)
            || matches!(
                phase.as_str(),
                "work"
                    | "performance-lab"
                    | "performance-lab-many"
                    | "cold-restore"
                    | "reopen"
                    | "smart"
                    | "checkpoint"
                    | "context-copy"
                    | "evidence"
                    | "decision"
                    | "decision-reopen"
                    | "goal"
                    | "goal-reopen"
                    | "layout"
                    | "snapshot"
                    | "snapshot-reopen"
                    | "pencil"
            ))
    {
        return Err("Invalid workflow configuration".into());
    }
    if phase == "pencil" && !pencil::hosted() {
        return Err("pencil native fixture requires hosted Windows and explicit action".into());
    }
    if phase == "performance-lab-many" && !lab_many::hosted() {
        return Err("Many-Lab fixture requires the exact isolated hosted x64 preview".into());
    }
    if phase == "cold-restore" && !cold_restore::hosted() {
        return Err(
            "Cold restore fixture needs the exact isolated hosted preview and explicit opt-in"
                .into(),
        );
    }
    let root = PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("Missing isolated profile root")?);
    let parent = env::temp_dir().canonicalize()?;
    let name = root
        .file_name()
        .and_then(|v| v.to_str())
        .ok_or("Invalid phase root")?;
    if !root.is_absolute()
        || !name.starts_with(&format!("literust-wf-{nonce}-{phase}-"))
        || root.canonicalize()? != parent.join(name)
        || root.read_dir()?.next().is_some()
        || super::profile_root() != root.join("LiteRustBrowser")
    {
        return Err("Refusing to use anything except an empty owned temporary profile".into());
    }
    let url = if live::phase(&phase) {
        live::configure(&nonce, port)?
    } else {
        format!(
            "http://127.0.0.1:{port}/{nonce}/{}",
            match phase.as_str() {
                "decision" | "decision-reopen" => "decision-b",
                "goal" | "goal-reopen" => "goal",
                "layout" => "left",
                "queue" | "queue-reopen" => "reading-twelve",
                "snapshot" | "snapshot-reopen" => "snapshot",
                "smart" => "form",
                "checkpoint" | "context-copy" => "scroll",
                "evidence" => "evidence",
                "pencil" => "pencil",
                _ => "unused",
            }
        )
    };
    let title = if decision::phase(&phase) {
        format!("Native comparison {nonce}")
    } else {
        format!("Native task {nonce}")
    };
    let path = super::profile_root().join("browser-data.json");
    fs::create_dir(super::profile_root())?;
    if matches!(
        phase.as_str(),
        "reopen" | "decision-reopen" | "goal-reopen" | "snapshot-reopen" | "queue-reopen"
    ) {
        let mut bytes = Vec::new();
        std::io::stdin().take(LIMIT).read_to_end(&mut bytes)?;
        if phase == "decision-reopen" {
            decision::safe_reopen(&bytes, &title, &url)?;
        } else if phase == "goal-reopen" {
            goal::safe_reopen(&bytes, &title, &url)?;
        } else if phase == "queue-reopen" {
            queue::safe_reopen(&bytes, &url, queue::local_epoch()?)?;
        } else if phase == "snapshot-reopen" {
            snapshot::safe_reopen(&bytes, &url)?;
        } else {
            safe_reopen(&bytes, &title)?;
        }
        fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)?
            .write_all(&bytes)?;
    } else if phase == "cold-restore" {
        let data = seed(&phase, &url);
        if !cold_restore_seed::metadata_matches(&data) {
            return Err("Invalid cold restore synthetic metadata".into());
        }
        data.save(&path)?;
    } else {
        seed(&phase, &url).save(&path)?;
    }
    let log = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(root.join("workflow.log"))?;
    let plan = plan(&phase, &title, &url);
    if phase == "context-copy" {
        super::checkpoint_copy_host::enable_owned_fixture_diagnostics();
    }
    super::run_browser(Some(Driver {
        phase,
        url,
        title,
        path,
        log,
        plan,
        i: 0,
        layout: layout::State::default(),
        lab_many: lab_many::State::default(),
        cold_restore: cold_restore::State::default(),
        live: live::State::default(),
        snapshot: snapshot::State::default(),
        pencil: pencil::State::default(),
        io: Io::default(),
        seen: Vec::new(),
        original: None,
        sibling: None,
        decision_key: None,
        open_armed: false,
        focus_requested: false,
        start: Instant::now(),
    }))
}

#[derive(Clone, Copy, Debug)]
enum Surface {
    Dock,
    Toolbar,
    Page,
    Restored,
    RestoredToolbar,
}
#[derive(Clone, Copy, Debug)]
enum Check {
    Begin,
    Decision(decision::Stage),
    Goal(goal::Stage),
    Work,
    WindowGuard,
    WindowKept,
    SmartKept,
    SmartClosed,
    Checkpoint,
    ContextCancelled,
    ContextCopied,
    TwoWindows,
    QuoteControl,
    Preview,
    Saved,
    QuoteReturned,
    LabReceipt,
}
#[derive(Clone)]
enum Op {
    Layout(layout::Step),
    LabMany(lab_many::Stage),
    ColdRestore(cold_restore::Stage),
    Live(live::Step),
    Snapshot(snapshot::Step),
    Queue(queue::Action),
    Pencil(pencil::Step),
    Host(Check),
    Tools,
    Wait(Surface, String),
    Click(Surface, &'static str, u8),
    Type(Surface, &'static str, String),
}
type Step = (&'static str, Op);
fn plan(phase: &str, title: &str, url: &str) -> Vec<Step> {
    use Surface::{Page as P, Restored as R, RestoredToolbar as RT, Toolbar as T};
    let wait = |view, s: &str| Op::Wait(view, s.into());
    let click = |view, s| Op::Click(view, s, 1);
    let ty = |view, s, text: &str| Op::Type(view, s, text.into());
    if phase == "cold-restore" {
        return cold_restore::plan();
    }
    if phase == "performance-lab-many" {
        return lab_many::plan();
    }
    if phase == "pencil" {
        return pencil::plan();
    }
    if snapshot::phase(phase) {
        return snapshot::plan(phase, url);
    }
    if phase == "layout" {
        return layout::plan();
    }
    if live::phase(phase) {
        return live::plan(phase, url);
    }
    let mut p = vec![("owned foreground and initial model", Op::Host(Check::Begin))];
    if matches!(phase, "work" | "reopen" | "checkpoint")
        || queue::phase(phase)
        || decision::phase(phase)
        || goal::phase(phase)
    {
        if phase == "checkpoint" {
            p.push(("set source scroll before any capture",wait(P,"document.querySelector('#long') && (scrollTo(0,519), scrollX===0 && scrollY===519)")));
        }
        p.extend([
            ("click Tools in the owned dock", Op::Tools),
            ("click Work Center in Tools", click(T, "#tool-work-center")),
        ]);
    }
    match phase{
        "performance-lab"=>p.extend([
            ("open Settings in the owned toolbar",click(T,"#settings-button")),
            ("select Performance category",click(T,"[data-settings-category='performance']")),
            ("open the separate lab tab",click(T,"#open-performance-lab")),
            ("no unsolicited memory sampling",wait(T,"state.url==='literust://performance-lab' && document.getElementById('lab-history').children.length===0 && document.getElementById('lab-private').textContent==='—'")),
            ("explicitly measure real Win32 resource inventory",click(T,"#lab-refresh")),
            ("render complete observed private commit, working set and CPU",wait(T,r#"(() => {
                const text=id=>document.getElementById('lab-'+id).textContent;
                const processes=Number(text('process')), mem=text('mem-coverage'), cpu=text('cpu-coverage');
                return document.querySelectorAll('#lab-history li').length===1 && Number.isSafeInteger(processes) && processes>=2
                    && mem===processes+'/'+processes && cpu===mem && /^\d[\d,.]* MiB$/.test(text('private'))
                    && /^\d[\d,.]* MiB$/.test(text('working')) && /^\d[\d,.]*%$/.test(text('cpu'))
                    && /WebView2 \d+\.\d+/.test(text('environment')) && text('service')==='2'
                    && text('status')==='Measurement complete.'; })()"#)),
            ("sample frame intervals of this toolbar only",click(T,"#lab-frames")),
            ("finish exactly 24 frame intervals",wait(T,"document.getElementById('lab-frame-result').textContent.endsWith('n=24') && document.querySelectorAll('#lab-history li').length===1")),
            ("no unsolicited timer measurement",wait(T,r#"(() => {
                const el=id=>document.getElementById('lab-'+id);
                if(el('loop-result').textContent!=='—' || el('loop-status').textContent!=='' ||
                    !el('loop-stop').disabled || el('loop-start').disabled)return false;
                const unchanged=['frame-result','private','working','cpu','process','mem-coverage','cpu-coverage','loaded','unloaded','service','environment','history'];
                window.fixtureLabTimerBaseline=JSON.stringify(unchanged.map(id=>el(id).textContent));
                return true; })()"#)),
            ("start timer lateness through the owned toolbar",click(T,"#lab-loop-start")),
            ("finish exactly 24 bounded timer callbacks",wait(T,r#"(() => {
                const el=id=>document.getElementById('lab-'+id);
                const match=/^median ((?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d)?) ms · p95 ((?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d)?) ms · n=24$/.exec(el('loop-result').textContent);
                if(!match)return false;
                const [median,p95]=match.slice(1).map(n=>Number(n.replace(/,/g,'')));
                const unchanged=['frame-result','private','working','cpu','process','mem-coverage','cpu-coverage','loaded','unloaded','service','environment','history'];
                return Number.isFinite(median) && Number.isFinite(p95) && 0<=median && median<=p95 && p95<5000
                    && el('loop-status').textContent==='Timer measurement complete.' && !el('loop-start').disabled
                    && el('loop-stop').disabled && el('stop').disabled
                    && el('frame-result').textContent.endsWith('n=24')
                    && document.querySelectorAll('#lab-history li').length===1
                    && window.fixtureLabTimerBaseline===JSON.stringify(unchanged.map(id=>el(id).textContent)); })()"#)),
            ("record bounded observed Lab display values",Op::Host(Check::LabReceipt))
        ]),
        "queue"|"queue-reopen"=>p.extend(queue::plan(phase,url)),
        "decision"|"decision-reopen"=>p.extend(decision::plan(phase,title,url)),
        "goal"|"goal-reopen"=>p.extend(goal::plan(phase,title)),
        "work"|"reopen"=>{
            if phase=="work"{p.extend([
                ("create task",click(T,"#work-items-root .wi-new:first-child")),
                ("focus title",click(T,".wi-form input[type=text]")),
                ("enter title using trusted input",ty(T,".wi-form input[type=text]",title)),
                ("submit task",click(T,".wi-form button[type=submit]")),
                ("await actual save acknowledgement",wait(T,"document.querySelector('.wi-status')?.textContent==='Saved.'")),
            ]);}
            p.push(("check exact persisted task in toolbar",Op::Wait(T,format!("document.querySelectorAll('.wi-card').length===1 && document.querySelector('.wi-card[data-work-id=\"1\"] h3')?.textContent==={}",json!(title)))));
            p.push(("verify live model and sealed primary",Op::Host(Check::Work)));
        }
        "smart"=>{
            let modal="document.querySelector('#smart-close-dialog')?.open && document.querySelector('#smart-close-title')?.textContent==='Fixture form' && document.querySelector('#smart-close-text')?.textContent==='Data was entered on this page. Close only this tab?' && document.activeElement?.id==='smart-close-keep'";
            p.extend([
                ("focus synthetic form",click(P,"#draft")),
                ("type into real form",ty(P,"#draft",DRAFT)),
                ("open selected-tab observation on the edited page", Op::Tools),
                ("require successful load observation on the selected ordinary tab",wait(T,"Number.isSafeInteger(state.tab_observation?.age_secs) && state.tab_observation?.key && document.querySelector('#tab-observation output')?.textContent.includes('ago')")),
                ("explicit refresh of the edited tab must be refused",click(T,"#tab-observation button")),
                ("verify refusal from native preflight",wait(T,"document.querySelector('#notice')?.textContent.startsWith('Page not reloaded.')")),
                ("leave observation tools",click(T,"#tools .close-panel")),
                ("check entered draft after refused refresh",Op::Wait(P,format!("document.querySelector('#draft')?.value==={}",json!(DRAFT)))),
                ("request ordinary window close using its toolbar X",click(T,"#window-close")),
                ("verify current window inventory without title or field text",wait(T,"document.querySelector('#smart-close-dialog[data-window-review]')?.open && document.querySelector('#smart-close-text').textContent==='Tab 2: edits observed' && document.activeElement?.id==='smart-close-keep'")),
                ("verify owned page/dock input paused, toolbar usable",Op::Host(Check::WindowGuard)),
                ("keep current window",click(T,"#smart-close-keep")),
                ("keep same window, both original tabs and original controller",Op::Host(Check::WindowKept)),
                ("verify original draft after window Keep",Op::Wait(P,format!("document.querySelector('#draft')?.value==={}",json!(DRAFT)))),
                ("close edited tab",click(T,"#tabs .tab.active .tab-close")),
                ("require edited warning and default Keep",wait(T,modal)),
                ("click Keep",click(T,"#smart-close-keep")),
                ("verify untouched tab and edited document identity",Op::Host(Check::SmartKept)),
                ("verify draft retained",Op::Wait(P,format!("document.querySelector('#draft')?.value==={}",json!(DRAFT)))),
                ("close edited tab again",click(T,"#tabs .tab.active .tab-close")),
                ("require second edited warning",wait(T,modal)),
                ("confirm close",click(T,"#smart-close-confirm")),
                ("verify only target closed in live and saved session",Op::Host(Check::SmartClosed))
            ]);
        }
        "checkpoint"=>p.extend([
            ("switch to checkpoints",click(T,"#checkpoint-view")),
            ("focus checkpoint reason",click(T,".ck-form input")),
            ("type reason",ty(T,".ck-form input",WHY)),
            ("focus separate notes",click(T,".ck-form textarea")),
            ("type notes",ty(T,".ck-form textarea",NOTE)),
            ("explicitly save checkpoint",click(T,"[data-ck-focus=save]")),
            ("await actual checkpoint acknowledgement",wait(T,"document.querySelector('.ck-status')?.textContent==='Checkpoint saved.'")),
            ("verify exact native capture and durable snapshot",Op::Host(Check::Checkpoint)),
            ("close Work Center",click(T,"#work-center .close-panel")),
            ("change visible source position after save",wait(P,"document.visibilityState==='visible' && document.querySelector('#long') && (scrollTo(0,147),scrollY===147)")),
            ("reclick Tools in the owned dock",Op::Tools),
            ("reopen Work Center",click(T,"#tool-work-center")),
            ("show saved checkpoints again",click(T,"#checkpoint-view")),
            ("open saved detail",click(T,"[data-ck-focus=detail-1]")),
            ("verify rendered position and notes",wait(T,"document.querySelector('.ck-note p')?.textContent==='Only local notes' && document.querySelector('.ck-card .ck-tab .ck-muted')?.textContent?.includes('0, 519')")),
            ("request separate restore",click(T,"[data-ck-focus=restore-1]")),
            ("confirm separate restore",click(T,"[data-ck-focus=confirm-1]")),
            ("require new owner-created window, original preserved",Op::Host(Check::TwoWindows)),
            ("verify restored actual DOM scroll (read only)",wait(R,"document.querySelector('#long') && scrollX===0 && scrollY===519")),
            ("verify original actual DOM scroll stayed independent",wait(P,"document.querySelector('#long') && scrollX===0 && scrollY===147")),
            ("original tab has no restored context",wait(T,"document.querySelector('#checkpoint-return-chip')?.hidden===true && !document.querySelector('#checkpoint-return-card')?.textContent")),
            ("open return context in restored toolbar",click(RT,"#checkpoint-return-chip")),
            ("read reason, notes and unknown freshness",wait(RT,"document.querySelector('#checkpoint-return-card strong')?.textContent==='Native checkpoint' && document.querySelector('#checkpoint-return-card')?.textContent.includes('Only local notes') && document.querySelector('#checkpoint-return-card')?.textContent.includes('freshness is unknown')")),
            ("capture eligible restored controller identity",wait(RT,"state.checkpoint_return?.refreshable && (window.fixtureCheckpointKey=state.checkpoint_return.key)")),
            ("explicitly reload only the restored page",click(RT,"#checkpoint-return-card button")),
            ("await a new committed restored controller identity",wait(RT,"state.checkpoint_return?.refreshable && state.checkpoint_return.key!==window.fixtureCheckpointKey")),
            ("read completed reload on restored page",wait(R,"performance.getEntriesByType('navigation')[0]?.type==='reload' && document.querySelector('#long')")),
            ("original document and scroll unchanged after peer reload",wait(P,"performance.getEntriesByType('navigation')[0]?.type!=='reload' && scrollY===147")),

        ]),
        "context-copy"=>p.extend([
            ("open real source Tools",Op::Tools),
            ("open source Work Center",click(T,"#tool-work-center")),
            ("select checkpoint subpanel",click(T,"#checkpoint-view")),
            ("open named source checkpoint",click(T,"[data-ck-focus=detail-1]")),
            ("request separate window without implied copy",click(T,"[data-ck-focus=restore-1]")),
            ("verify default unchecked authoritative offer",wait(T,"document.querySelector('[data-ck-focus=copy-why-1]')?.checked===false && document.querySelector('[data-ck-focus=copy-notes-1]')?.checked===false")),
            ("select reason only",click(T,"[data-ck-focus=copy-why-1]")),
            ("explicitly request source preview",click(T,"[data-ck-focus=copy-review-1]")),
            ("verify complete reviewed reason only",wait(T,"document.querySelector('.ck-copy-preview')?.textContent.includes('Native checkpoint') && !document.querySelector('.ck-copy-preview')?.textContent.includes('Only local notes')")),
            ("cancel approved preview before restore",click(T,"[data-ck-focus=cancel-1]")),
            ("assert cancel created no window or copy",Op::Host(Check::ContextCancelled)),
            ("request separately again",click(T,"[data-ck-focus=restore-1]")),
            ("select notes only",click(T,"[data-ck-focus=copy-notes-1]")),
            ("review exact notes",click(T,"[data-ck-focus=copy-review-1]")),
            ("verify second exact selected preview",wait(T,"document.querySelector('.ck-copy-preview')?.textContent.includes('Only local notes') && !document.querySelector('.ck-copy-preview')?.textContent.includes('Native checkpoint')")),
            ("explicitly confirm reviewed copy and restore",click(T,"[data-ck-focus=copy-confirm-1]")),
            ("require distinct ordinary owner and exact native copy",Op::Host(Check::ContextCopied)),
            ("verify temporary destination card no refresh or source link",wait(RT,"state.checkpoint_copied_context?.notes==='Only local notes' && state.checkpoint_copied_context?.why===null && !state.checkpoint_return && !document.querySelector('#checkpoint-return-card')?.hidden && !document.querySelector('#checkpoint-return-card button,#checkpoint-return-card a')")),
            ("leave the exact destination document",click(RT,"#home")),
            ("require temporary copy to disappear without automatic return",wait(RT,"!state.checkpoint_copied_context && document.querySelector('#checkpoint-return-chip')?.hidden===true && !document.querySelector('#checkpoint-return-card')?.textContent")),
        ]),
        "evidence"=>p.extend([
            ("select one literal using native double click",Op::Click(P,"#quotation",2)),
            ("verify actual native selection",wait(P,"window.getSelection()?.toString()==='Bluejayquartz'")),
            ("verify owned quote control after native selection",Op::Host(Check::QuoteControl)),
            ("request selected quote through toolbar",click(T,"#page-evidence-quick[data-evidence-operation=quote]")),
            ("verify exact preview source and text",Op::Wait(T,format!("document.querySelector('[data-evidence=preview-source]')?.textContent==={} && document.querySelector('[data-evidence=preview-text]')?.textContent==={}",json!(url),json!(WORD)))),
            ("verify nothing saved before confirmation",Op::Host(Check::Preview)),
            ("confirm quote",click(T,"[data-evidence=save-preview]")),
            ("verify exact rendered saved quote",Op::Wait(T,format!("document.querySelector('[data-evidence=notice]')?.textContent==='Saved.' && document.querySelector('#page-evidence-root article pre')?.textContent==={} && document.querySelector('#page-evidence-root article pre+pre')?.textContent==={}",json!(url),json!(WORD)))),
            ("verify quote in live store and protected primary",Op::Host(Check::Saved)),
            ("open saved quote in a new active tab",click(T,"[data-evidence=reopen-quote]")),
            ("wait for confirmed exact quote, not a candidate",wait(T,"document.querySelector('[data-evidence=notice]')?.textContent==='Quote located.'")),
            ("verify the actual reloaded quote entered the viewport",wait(P,"scrollY>200 && document.querySelector('#quotation')?.getBoundingClientRect().top>=0 && document.querySelector('#quotation').getBoundingClientRect().bottom<=innerHeight")),
            ("verify new native owner and one explicit locate",Op::Host(Check::QuoteReturned)),
            ("open ordinary selected-tab observation tools",Op::Tools),
            ("capture observed controller for this quoted tab",wait(T,"state.tab_observation?.key && Number.isSafeInteger(state.tab_observation.age_secs) && (window.fixtureObservedKey=state.tab_observation.key)")),
            ("reload only this selected read-only tab",click(T,"#tab-observation button")),
            ("await another observed successful document",wait(T,"state.tab_observation?.key && state.tab_observation.key!==window.fixtureObservedKey && Number.isSafeInteger(state.tab_observation.age_secs)")),
            ("verify actual top-level reload",wait(P,"performance.getEntriesByType('navigation')[0]?.type==='reload' && document.querySelector('#quotation')"))
        ]),
        _=>unreachable!(),
    }
    p
}

type Stamp = (u64, u64, u64, u64);
fn stamp(b: &Browser) -> Option<Stamp> {
    let id = b.active_id();
    let p = b.pages.get(&id)?;
    Some((
        b.print_window_instance,
        id,
        p.generation,
        p.navigation_serial.get(),
    ))
}
fn surface<'a>(
    windows: &'a [Browser],
    which: Surface,
    url: &str,
) -> Option<(&'a Browser, &'a WebView, Stamp)> {
    let b = windows.get(
        if matches!(which, Surface::Restored | Surface::RestoredToolbar) {
            1
        } else {
            0
        },
    )?;
    if !b.ready || b.initial_page_pending {
        return None;
    }
    if matches!(which, Surface::Dock) {
        return Some((b, &b.dock, (b.print_window_instance, 0, 0, 1)));
    }
    if matches!(which, Surface::Toolbar | Surface::RestoredToolbar) {
        return Some((b, &b.toolbar, (b.print_window_instance, 0, 0, 0)));
    }
    let p = b.pages.get(&b.active_id())?;
    if p.loading
        || p.workspace != b.workspace_id()
        || b.current_url() != url
        || p.view.url().ok()? != url
    {
        return None;
    }
    Some((b, &p.view, stamp(b)?))
}

type Reply = Arc<Mutex<Option<String>>>;
#[derive(Default, PartialEq, Eq)]
enum DockApproach {
    #[default]
    Initial,
    Moving,
    Hovered,
}
#[derive(Default)]
struct Io {
    quote_gate: Option<(bool, bool, bool, &'static str)>,
    owner: Option<Stamp>,
    eval: Option<Reply>,
    sent: Option<Rc<Cell<Option<bool>>>>,
    pos: Option<[f64; 2]>,
    dock_approach: DockApproach,
    sample: Option<([f64; 4], f64)>,
    waiting: Option<&'static str>,
    n: u8,
}
impl Io {
    fn bind(&mut self, s: Stamp) -> Result<()> {
        if self.owner.replace(s).is_some_and(|old| old != s) {
            return Err("Controller or navigation changed during UI operation".into());
        }
        Ok(())
    }
    fn evaluate(&mut self, v: &WebView, script: &str) -> Result<Option<Value>> {
        if let Some(cell) = &self.eval {
            let value = cell.lock().map_err(|_| "Invalid callback")?.take();
            if let Some(raw) = value {
                self.eval = None;
                return Ok(Some(serde_json::from_str(&raw)?));
            }
            return Ok(None);
        }
        let cell = Arc::new(Mutex::new(None));
        let done = cell.clone();
        v.evaluate_script_with_callback(script, move |raw| {
            if let Ok(mut v) = done.lock() {
                *v = Some(raw)
            }
        })?;
        self.eval = Some(cell);
        Ok(None)
    }
    fn send(&mut self, v: &WebView, method: &str, args: Value) -> Result<()> {
        let cell = Rc::new(Cell::new(None));
        let output = cell.clone();
        let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |ok, _| {
            output.set(Some(ok.is_ok()));
            Ok(())
        }));
        unsafe {
            v.webview().CallDevToolsProtocolMethod(
                &HSTRING::from(method),
                &HSTRING::from(args.to_string()),
                &done,
            )?;
        }
        self.sent = Some(cell);
        Ok(())
    }
    fn completed(&mut self) -> Result<bool> {
        let Some(state) = self.sent.as_ref().and_then(|s| s.take()) else {
            return Ok(false);
        };
        self.sent = None;
        if !state {
            return Err("Owned controller rejected native input".into());
        }
        if self.dock_approach == DockApproach::Moving {
            self.dock_approach = DockApproach::Hovered;
        } else {
            self.n += 1;
        }
        Ok(true)
    }
    fn not_ready(&mut self, reason: &'static str) -> Result<bool> {
        self.waiting = Some(reason);
        self.sample = None;
        if self.n != 0 {
            return Err(format!("Hit target invalidated during pointer sequence: {reason}").into());
        }
        Ok(false)
    }
    fn input(
        &mut self,
        b: &Browser,
        v: &WebView,
        which: Surface,
        expected: &str,
        sel: &str,
        action: Input<'_>,
    ) -> Result<bool> {
        let clicks = match action {
            Input::Click(c) => c * 2,
            Input::Text(_) => 1,
        };
        if self.sent.is_some() {
            if !self.completed()? {
                return Ok(false);
            }
            if self.n == clicks {
                return Ok(true);
            }
        }
        if !b.smart_close_foreground() {
            return Err("Lost owned foreground before native input; stopped".into());
        }
        // Verify hit target on every dispatch, including release, and never send to
        // a newly positioned target at the previous pointer coordinates.
        let guard = if matches!(
            which,
            Surface::Dock | Surface::Toolbar | Surface::RestoredToolbar
        ) {
            "true".to_owned()
        } else {
            format!("location.href==={}", json!(expected))
        };
        if matches!(which, Surface::Dock)
            && (b.appearance_open || b.dock_animation.is_some() || b.suggestion_rows > 0)
        {
            return self.not_ready("dock covered or resizing");
        }
        let mut visible = Default::default();
        unsafe { v.controller().IsVisible(&mut visible)? };
        if !visible.as_bool() || !fixture_enabled(v)? {
            return self.not_ready("controller");
        }
        // The clean fixture's default left click-mode dock requests a native
        // hover peek after 180 ms. CDP mousePressed can itself enter the dock:
        // its initially stable center then moves horizontally mid-click.
        let peek_width = if self.dock_approach == DockApproach::Hovered {
            if !b.dock_peek || b.dock_expanded {
                return self.not_ready("owned default dock hover peek");
            }
            Some(
                b.layout_bounds()
                    .0
                    .size
                    .to_logical::<f64>(b.window.scale_factor())
                    .width,
            )
        } else {
            None
        };
        let js = format!(
            "{}({}, {}, {}, ({guard}), {})",
            include_str!("../tools/nav-workflow-hit.js"),
            json!(sel),
            self.n != 0,
            json!(self.pos),
            json!(peek_width)
        );
        let Some(raw) = self.evaluate(v, &js)? else {
            return Ok(false);
        };
        if let Some(reason) = raw.as_str() {
            let category = match reason {
                "document" => "document",
                "motion" => "target/ancestor motion",
                "candidate" => "new target",
                "peek" => "rendered owned dock hover peek",
                "unavailable" => "unavailable target",
                "occluded" => "center occluded",
                "origin-occluded" => "press point occluded",
                "replaced" if self.dock_approach == DockApproach::Hovered => {
                    return Err("Owned dock target replaced after pointer approach".into());
                }
                "replaced" => "target replaced",
                _ => return Err("Unexpected pointer diagnostic".into()),
            };
            return self.not_ready(category);
        }
        let (x, y, focused, frame, width, height, panel): (f64, f64, bool, f64, f64, f64, String) =
            serde_json::from_value(raw)?;
        if ![x, y, frame, width, height].iter().all(|v| v.is_finite()) {
            return Err("Invalid hit target coordinates".into());
        }
        // JS makes the panel visible before its owner has accepted AppearancePanel
        // and resized/raised the toolbar. Check the current owner AFTER the callback.
        if matches!(which, Surface::Toolbar | Surface::RestoredToolbar)
            && !panel.is_empty()
            && (!b.appearance_open || b.panel.as_deref() != Some(&panel))
        {
            return self.not_ready("panel owner not ready");
        }
        if self.n == 0 {
            let rect = [x, y, width, height];
            match self.sample {
                Some((prev, t)) if prev == rect && frame > t => (),
                Some((prev, _)) if prev == rect => return Ok(false),
                _ => {
                    self.sample = Some((rect, frame));
                    self.waiting = Some("stable geometry on a new frame");
                    return Ok(false);
                }
            }
        }
        match action {
            Input::Text(text) => {
                if !focused {
                    return Err("Text input field does not have focus".into());
                }
                self.send(v, "Input.insertText", json!({"text":text}))?;
            }
            Input::Click(_) => {
                if matches!(which, Surface::Dock) && self.dock_approach == DockApproach::Initial {
                    // One unpressed move to this exact, already hit-tested control.
                    // Wait for the real owner + rendered peek, then obtain two NEW
                    // stable frames. No retry, no activation or press point yet.
                    self.send(
                        v,
                        "Input.dispatchMouseEvent",
                        json!({"type":"mouseMoved","x":x,"y":y,"buttons":0}),
                    )?;
                    self.dock_approach = DockApproach::Moving;
                    self.sample = None;
                    return Ok(false);
                }
                let [px, py] = *self.pos.get_or_insert([x, y]);
                if (px - x).abs() > 0.5 || (py - y).abs() > 0.5 {
                    let axis = match ((px - x).abs() > 0.5, (py - y).abs() > 0.5) {
                        (true, true) => "both axes",
                        (true, _) => "horizontal",
                        _ => "vertical",
                    };
                    return Err(format!("Pointer target moved during click: {axis}").into());
                }
                let down = self.n.is_multiple_of(2);
                self.send(v,"Input.dispatchMouseEvent",json!({"type":if down{"mousePressed"}else{"mouseReleased"},"x":px,"y":py,"button":"left","buttons":if down{1}else{0},"clickCount":self.n/2+1}))?;
            }
        }
        Ok(false)
    }
}
enum Input<'a> {
    Click(u8),
    Text(&'a str),
}
pub(super) struct Driver {
    layout: layout::State,
    lab_many: lab_many::State,
    cold_restore: cold_restore::State,
    live: live::State,
    snapshot: snapshot::State,
    pencil: pencil::State,
    phase: String,
    url: String,
    title: String,
    path: PathBuf,
    log: fs::File,
    plan: Vec<Step>,
    i: usize,
    io: Io,
    seen: Vec<&'static str>,
    original: Option<Stamp>,
    sibling: Option<u64>,
    decision_key: Option<(u64, u64)>,
    open_armed: bool,
    focus_requested: bool,
    start: Instant,
}
impl Driver {
    pub(super) fn pencil_source(&self) -> Option<&str> {
        (self.phase == "pencil").then_some(self.url.as_str())
    }

    pub(super) fn observe(&mut self, e: &AppEvent) {
        if self.phase == "cold-restore" {
            self.cold_restore.observe(e);
            return;
        }
        if self.phase == "performance-lab-many" {
            self.lab_many.observe(e);
            return;
        }
        if self.phase == "pencil" {
            self.pencil.observe(e);
            return;
        }

        use super::page_evidence_host::{Command, Operation, Stage};
        use AppEvent::Ui;
        if live::phase(&self.phase) {
            self.observe_live(e);
            return;
        }
        if queue::phase(&self.phase) {
            self.observe_queue(e);
            return;
        }
        if goal::phase(&self.phase) && self.observe_goal(e) {
            return;
        }
        if decision::phase(&self.phase) && self.observe_decision(e) {
            return;
        }
        if self.phase == "layout" {
            self.layout.observe(e);
            return;
        }
        if snapshot::phase(&self.phase) {
            self.observe_snapshot(e);
            return;
        }
        let name = match e {
            Ui(UiCommand::WorkItemsMutate { .. }) => "work mutation",
            Ui(UiCommand::CheckpointMutate { .. }) => "checkpoint mutation",
            AppEvent::CheckpointScroll { ticket, position } => {
                if *position == Some([0, 519])
                    && self.original
                        == Some((
                            ticket.window,
                            ticket.tab,
                            ticket.generation,
                            ticket.navigation,
                        ))
                    && ticket.workspace == 0
                {
                    "owned position"
                } else {
                    "unexpected position"
                }
            }
            Ui(UiCommand::CheckpointRestore { .. }) => "restore",
            AppEvent::CheckpointCopy(c) => c.kind(),
            AppEvent::SmartCloseAssessed {
                form: Form::Edited, ..
            } => "edited",
            AppEvent::SmartCloseAssessed { .. } => "other assessment",
            Ui(UiCommand::WindowClose) => "window request",
            Ui(UiCommand::WindowCloseDecision { close: false, .. }) => "window kept",
            Ui(UiCommand::SmartCloseDecision { close: false, .. }) => "keep",
            Ui(UiCommand::SmartCloseDecision { close: true, .. }) => "close",
            Ui(UiCommand::PageEvidence {
                command:
                    Command::Start {
                        operation: Operation::Quote,
                        ..
                    },
            }) => "quote start",
            Ui(UiCommand::PageEvidence {
                command: Command::ReopenQuote { .. },
            }) => "explicit reopen quote",
            AppEvent::PageEvidenceCdp {
                stage: Stage::Locate,
                ..
            } => "exact locate",
            AppEvent::PageEvidenceCdp {
                stage: Stage::Tree, ..
            } => "frame",
            AppEvent::PageEvidenceCdp {
                stage: Stage::World,
                ..
            } => "isolated world",
            AppEvent::PageEvidenceCdp {
                stage: Stage::Read, ..
            } => "read evidence",
            AppEvent::PageEvidenceCdp {
                stage: Stage::Verify,
                ..
            } => "verify frame",
            Ui(UiCommand::PageEvidence {
                command: Command::Confirm { .. },
            }) => "confirm quote",
            _ => return,
        };
        self.seen.push(name);
    }
    fn require(&self, expected: &[&str]) -> Result<()> {
        if self.seen != expected {
            return Err(format!("Unexpected sequence of owner events: {:?}", self.seen).into());
        }
        Ok(())
    }
    fn host(&mut self, windows: &[Browser], check: Check) -> Result<bool> {
        let [b, ..] = windows else {
            return Err("No synthetic window".into());
        };
        match check {
            Check::LabReceipt => {
                // This stage follows the twelve existing successful receipts.
                // Never sample again or inspect the URL/title of other tabs.
                if self.phase != "performance-lab"
                    || windows.len() != 1
                    || !b.ready
                    || b.initial_page_pending
                    || b.private_mode
                    || b.workspace_id() != 0
                    || b.current_url() != literust_browser::storage::PERFORMANCE_LAB
                    || !b.appearance_open
                    || b.panel.as_deref() != Some("performance-lab")
                    || !b.smart_close_foreground()
                    || !fixture_enabled(&b.toolbar)?
                {
                    return Err("Lab receipt owner is not the completed isolated fixture".into());
                }
                self.io.bind((
                    b.print_window_instance,
                    b.active_id(),
                    u64::from(b.workspace_id()),
                    0,
                ))?;
                let Some(raw) = self
                    .io
                    .evaluate(&b.toolbar, include_str!("../tools/lab-native-read.js"))?
                else {
                    return Ok(false);
                };
                let report = lab_receipt::parse(&raw, env!("CARGO_PKG_VERSION"))
                    .ok_or("Invalid bounded Lab display receipt")?;
                let encoded = serde_json::to_string(&report)?;
                if encoded.len() > 2048 {
                    return Err("Oversized Lab display receipt".into());
                }
                writeln!(self.log, "LAB_SAMPLE {encoded}")?;
            }
            Check::Begin => {
                if windows.len() != 1 || b.private_mode {
                    return Err("Unexpected initial window session".into());
                }
                if !b.ready || b.initial_page_pending {
                    if self.phase == "pencil" {
                        return self.pencil.wait(&mut self.log, "startup-browser-not-ready");
                    }
                    return Ok(false);
                }
                if !self.focus_requested {
                    self.focus_requested = true;
                    b.window.set_focus();
                }
                if !b.smart_close_foreground() {
                    if self.phase == "pencil" {
                        return self.pencil.wait(&mut self.log, "startup-foreground-owner");
                    }
                    return Ok(false);
                }
                if queue::phase(&self.phase) {
                    self.queue_begin(b)?;
                } else if decision::phase(&self.phase) {
                    self.decision_start(b)?;
                } else if goal::phase(&self.phase) {
                    if !self.goal_start(b)? {
                        return Ok(false);
                    }
                } else if matches!(self.phase.as_str(), "work" | "reopen" | "performance-lab") {
                    if b.current_url() != NEW_TAB || b.data.tabs.len() != 1 {
                        return Err("Unexpected work startup tab".into());
                    }
                    if self.phase == "reopen" {
                        check_work(&b.data, &self.title)?
                    } else if !b.data.work_items.is_pristine() {
                        return Err("Unexpected initial work items".into());
                    }
                } else {
                    let expected_title = pencil_title::expected_title(&self.phase)
                        .ok_or("Invalid fixed fixture title contract")?;
                    if surface(windows, Surface::Page, &self.url).is_none() {
                        if self.phase == "pencil" {
                            return self
                                .pencil
                                .wait(&mut self.log, "startup-page-controller-or-source");
                        }
                        return Ok(false);
                    }
                    if b.data.tabs[b.data.active].title != expected_title {
                        if self.phase == "pencil" {
                            return self.pencil.wait(&mut self.log, "startup-exact-title");
                        }
                        return Ok(false);
                    }
                    if self.phase == "checkpoint"
                        && !b.pages.get(&b.active_id()).is_some_and(|p| {
                            p.history
                                .try_borrow()
                                .is_ok_and(|r| r.verified_scroll_source(&self.url))
                        })
                    {
                        return Ok(false);
                    }
                    if self.phase == "pencil" {
                        self.pencil
                            .wait(&mut self.log, "startup-owner-and-title-verified")?;
                    }
                    self.original = stamp(b);
                    if self.phase == "smart" {
                        if b.data.tabs.len() != 2
                            || b.data.tabs[0].url != NEW_TAB
                            || b.data.active != 1
                        {
                            return Err("Wrong smart-close starting tabs".into());
                        }
                        self.sibling = Some(b.data.tabs[0].id);
                    } else if self.phase == "context-copy" {
                        if b.workspace_id() == 0
                            || b.data.tabs.len() != 1
                            || b.data.task_checkpoints.entries().len() != 1
                        {
                            return Err("Wrong named source fixture".into());
                        }
                    } else if b.data.tabs.len() != 1
                        || !b.data.task_checkpoints.is_pristine()
                        || !b.data.page_evidence.is_pristine()
                    {
                        return Err("Unexpected initial capture data".into());
                    }
                }
            }
            Check::Decision(stage) => return self.decision_check(windows, stage),
            Check::Goal(stage) => return self.goal_check(windows, stage),
            Check::Work => {
                self.require(if self.phase == "reopen" {
                    &[]
                } else {
                    &["work mutation"]
                })?;
                for d in [
                    &b.data,
                    &primary(&self.path)?,
                    &BrowserData::load(&self.path)?,
                ] {
                    check_work(d, &self.title)?
                }
            }
            Check::WindowGuard => {
                self.require(&["window request"])?;
                let page = &b
                    .pages
                    .get(&b.active_id())
                    .ok_or("No active fixture page")?
                    .view;
                if fixture_enabled(page)?
                    || fixture_enabled(&b.dock)?
                    || !fixture_enabled(&b.toolbar)?
                {
                    return Err("Window review did not isolate owned input".into());
                }
            }
            Check::WindowKept => {
                if self.seen == ["window request"] {
                    return Ok(false);
                }
                self.require(&["window request", "window kept"])?;
                let page = &b
                    .pages
                    .get(&b.active_id())
                    .ok_or("No active fixture page")?
                    .view;
                if !fixture_enabled(page)? || !fixture_enabled(&b.dock)? {
                    return Err("Keep did not restore owned input".into());
                }
                if windows.len() != 1
                    || b.data.tabs.len() != 2
                    || stamp(b) != self.original
                    || Some(b.data.tabs[0].id) != self.sibling
                {
                    return Err("Window Keep changed a tab or its document".into());
                }
            }
            Check::SmartKept => {
                if self.seen == ["window request", "window kept", "edited"] {
                    return Ok(false);
                }
                self.require(&["window request", "window kept", "edited", "keep"])?;
                if windows.len() != 1
                    || b.data.tabs.len() != 2
                    || stamp(b) != self.original
                    || b.current_url() != self.url
                    || Some(b.data.tabs[0].id) != self.sibling
                {
                    return Err("Keep lost an owned tab or changed the document".into());
                }
            }
            Check::SmartClosed => {
                if self.seen == ["window request", "window kept", "edited", "keep", "edited"] {
                    return Ok(false);
                }
                self.require(&[
                    "window request",
                    "window kept",
                    "edited",
                    "keep",
                    "edited",
                    "close",
                ])?;
                if windows.len() != 1
                    || b.pages
                        .contains_key(&self.original.ok_or("Missing initial page")?.1)
                {
                    return Err("Edited target controller still exists or window changed".into());
                }
                for d in [&b.data, &primary(&self.path)?] {
                    let [only] = d.tabs.as_slice() else {
                        return Err("Close did not retain exactly the original sibling".into());
                    };
                    if d.active != 0
                        || Some(only.id) != self.sibling
                        || only.url != NEW_TAB
                        || !d.additional_windows.is_empty()
                    {
                        return Err("Wrong surviving tab or window".into());
                    }
                }
            }
            Check::ContextCancelled | Check::ContextCopied => {
                let expected = if matches!(check, Check::ContextCopied) {
                    &[
                        "copy preview",
                        "copy cancel",
                        "copy preview",
                        "copy confirm",
                    ][..]
                } else {
                    &["copy preview", "copy cancel"][..]
                };
                if self.seen.len() < expected.len() {
                    return Ok(false);
                }
                self.require(expected)?;
                let [row] = b.data.task_checkpoints.entries() else {
                    return Err("Unexpected checkpoint mutation".into());
                };
                if row.id != 1
                    || row.workspace != Some(b.workspace_id())
                    || row.why != WHY
                    || row.notes != NOTE
                    || b.copied_context_payload().is_some()
                {
                    return Err("Source context was modified or copied into source".into());
                }
                let disk = primary(&self.path)?;
                let [saved] = disk.task_checkpoints.entries() else {
                    return Err("Copy altered persisted checkpoint store".into());
                };
                if serde_json::to_value(saved)? != serde_json::to_value(row)? {
                    return Err("Original sealed checkpoint changed".into());
                }
                if matches!(check, Check::ContextCancelled) {
                    if windows.len() != 1 {
                        return Err("Cancel opened a window".into());
                    }
                } else {
                    if windows.len() == 1 {
                        return Ok(false);
                    }
                    if windows.len() != 2
                        || windows[1].workspace_id() != 0
                        || windows[1].private_mode
                        || windows[1].print_window_instance == b.print_window_instance
                    {
                        return Err("Wrong destination owner".into());
                    }
                    let d = &windows[1];
                    let Some(card) = d.copied_context_payload() else {
                        return Ok(false);
                    };
                    if card["notes"] != NOTE
                        || !card["why"].is_null()
                        || d.checkpoint_return_card().is_some()
                    {
                        return Err("Unexpected copied selection or original card".into());
                    }
                }
            }
            Check::Checkpoint | Check::TwoWindows => {
                if matches!(check, Check::TwoWindows) {
                    if windows.len() == 1 {
                        return Ok(false);
                    }
                    self.require(&["checkpoint mutation", "owned position", "restore"])?;
                    let disk = primary(&self.path)?;
                    let [extra] = disk.additional_windows.as_slice() else {
                        return Err("Separate restored window not in primary".into());
                    };
                    if disk.tabs.len() != 1
                        || disk.tabs[0].url != self.url
                        || extra.tabs.len() != 1
                        || extra.tabs[0].url != self.url
                    {
                        return Err("Primary changed original or restored window session".into());
                    }
                    let [a, c] = windows else {
                        return Err("Restore opened the wrong number of windows".into());
                    };
                    if stamp(a) != self.original
                        || a.current_url() != self.url
                        || a.window.id() == c.window.id()
                        || a.print_window_instance == c.print_window_instance
                        || c.data.tabs.len() != 1
                        || c.current_url() != self.url
                    {
                        return Err("Restore did not preserve separate owners".into());
                    }
                } else {
                    self.require(&["checkpoint mutation", "owned position"])?;
                }
                for d in [&b.data, &primary(&self.path)?] {
                    let [c] = d.task_checkpoints.entries() else {
                        return Err("Expected exactly one durable checkpoint".into());
                    };
                    let [tab] = c.tabs.as_slice() else {
                        return Err("Unexpected checkpoint tab count".into());
                    };
                    if c.id != 1
                        || c.why != WHY
                        || c.notes != NOTE
                        || c.active != 0
                        || c.saved_at == 0
                        || tab.url != self.url
                        || tab.scroll_position != Some([0, 519])
                        || tab.address_shortened
                    {
                        return Err(
                            "Checkpoint identity, literal or actual captured position changed"
                                .into(),
                        );
                    }
                }
            }
            Check::QuoteReturned => {
                self.require(&[
                    "quote start",
                    "frame",
                    "isolated world",
                    "read evidence",
                    "verify frame",
                    "confirm quote",
                    "explicit reopen quote",
                    "frame",
                    "isolated world",
                    "read evidence",
                    "verify frame",
                    "exact locate",
                ])?;
                let (window, old_tab, old_view, old_nav) =
                    self.original.ok_or("Missing original quote source")?;
                let (_, new_tab, new_view, _) = stamp(b).ok_or("Missing reopened quote source")?;
                if windows.len() != 1
                    || b.print_window_instance != window
                    || b.data.tabs.len() != 2
                    || new_tab == old_tab
                    || new_view == old_view
                    || !b.pages.get(&old_tab).is_some_and(|p| {
                        p.generation == old_view && p.navigation_serial.get() == old_nav
                    })
                    || !b.pages[&new_tab]
                        .history
                        .borrow()
                        .verified_first_quote_source(&self.url)
                    || b.data.page_evidence.entries(0).count() != 1
                {
                    return Err(
                        "Reopen reused a tab, changed the original, or lost native source identity"
                            .into(),
                    );
                }
            }
            Check::QuoteControl => {
                // Read only the privileged toolbar; never inspect or log page contents.
                // Let a real owner-state sync enable the button, never enable it here.
                if stamp(b) != self.original || !b.smart_close_foreground() {
                    return Err("Quote source or foreground owner changed".into());
                }
                self.io.bind((b.print_window_instance, 0, 0, 0))?;
                let Some(result) = self.io.evaluate(&b.toolbar, r#"(() => {
                  if(document.readyState!=='complete'||typeof pageEvidenceUpdate!=='function')return 0;
                  const q=document.getElementById('page-evidence-quick');
                  if(!q)return 1;if(q.dataset.evidenceOperation!=='quote')return 2;
                  if(q.disabled)return 3;
                  const r=q.getBoundingClientRect(),x=r.x+r.width/2,y=r.y+r.height/2;
                  if(!r.width||!r.height||x<0||y<0||x>=innerWidth||y>=innerHeight)return 4;
                  return q.contains(document.elementFromPoint(x,y))?6:5;
                })()"#)? else {return Ok(false)};
                let status = match result.as_u64() {
                    Some(0) => "unmounted",
                    Some(1) => "missing",
                    Some(2) => "not-quote",
                    Some(3) => "disabled",
                    Some(4) => "offscreen",
                    Some(5) => "covered",
                    Some(6) => "hittable",
                    _ => return Err("Invalid quote-toolbar diagnostic".into()),
                };
                let gate = (
                    b.window.is_focused(),
                    fixture_enabled(&b.toolbar)?,
                    b.appearance_open || b.panel.is_some(),
                    status,
                );
                if self.io.quote_gate != Some(gate) {
                    writeln!(self.log, "quote owner foreground: yes; frame focus: {}; toolbar input: {}; panel open: {}; control: {}", gate.0, gate.1, gate.2, status)?;
                    self.io.quote_gate = Some(gate);
                }
                return Ok(gate.1 && !gate.2 && status == "hittable");
            }
            Check::Preview | Check::Saved => {
                let mut expected = vec![
                    "quote start",
                    "frame",
                    "isolated world",
                    "read evidence",
                    "verify frame",
                ];
                if matches!(check, Check::Saved) {
                    expected.push("confirm quote")
                }
                self.require(&expected)?;
                if stamp(b) != self.original {
                    return Err("Evidence origin document changed".into());
                }
                for d in [&b.data, &primary(&self.path)?] {
                    if matches!(check, Check::Preview) {
                        if !d.page_evidence.is_pristine() {
                            return Err("Evidence persisted before explicit consent".into());
                        }
                    } else {
                        let rows: Vec<_> = d.page_evidence.entries(0).collect();
                        let [entry] = rows.as_slice() else {
                            return Err("Expected one quote".into());
                        };
                        if entry.id() != 1
                            || entry.source() != self.url
                            || entry.kind() != Kind::Quote
                            || entry.literal() != WORD
                            || entry.saved_at() == 0
                        {
                            return Err(
                                "Saved evidence source, selection or identity changed".into()
                            );
                        }
                    }
                }
            }
        }
        Ok(true)
    }
    fn advance(&mut self, w: &[Browser]) -> Result<bool> {
        let timeout = if self.phase == "performance-lab-many" {
            210
        } else {
            125
        };
        if self.start.elapsed() > Duration::from_secs(timeout) {
            return Err(format!(
                "Timed out waiting for exact native condition ({})",
                self.io.waiting.unwrap_or("no actionable hit sample")
            )
            .into());
        }
        let (label, op) = self.plan[self.i].clone();
        let done = match op {
            Op::ColdRestore(stage) => {
                self.cold_restore
                    .advance(stage, w, &mut self.io, &mut self.log)?
            }
            Op::LabMany(stage) => self
                .lab_many
                .advance(stage, w, &mut self.io, &mut self.log)?,
            Op::Layout(step) => {
                self.layout
                    .advance(step, w, &self.url, &self.path, &mut self.io)?
            }
            Op::Live(step) => self.live_check(w, step)?,
            Op::Queue(action) => self.queue_action(w, action)?,
            Op::Pencil(step) => {
                self.pencil
                    .advance(step, w, &self.url, &self.path, &mut self.log, &mut self.io)?
            }
            Op::Host(check) => self.host(w, check)?,
            Op::Snapshot(step) => self.snapshot_check(w, step)?,
            Op::Tools => {
                let Some((b, view, owner)) = surface(w, Surface::Dock, &self.url) else {
                    return Ok(false);
                };
                self.io.bind(owner)?;
                self.io.input(
                    b,
                    view,
                    Surface::Dock,
                    &self.url,
                    "[data-action=show_tools]",
                    Input::Click(1),
                )?
            }
            Op::Wait(v, code) => {
                let Some((_, view, owner)) = surface(w, v, &self.url) else {
                    return Ok(false);
                };
                self.io.bind(owner)?;
                let guard = if matches!(v, Surface::Toolbar | Surface::RestoredToolbar) {
                    "true".into()
                } else {
                    format!("location.href==={}", json!(self.url))
                };
                self.io.evaluate(
                    view,
                    &format!("document.readyState==='complete' && ({guard}) && !!({code})"),
                )? == Some(Value::Bool(true))
            }
            Op::Click(v, sel, n) => {
                let Some((b, view, owner)) = surface(w, v, &self.url) else {
                    return Ok(false);
                };
                self.io.bind(owner)?;
                let done = self.io.input(b, view, v, &self.url, sel, Input::Click(n))?;
                // The grant starts only once the release at the exact second-row
                // control has been sent; rendering/cancel/hover/down cannot grant it.
                if self.phase == "queue-reopen"
                    && sel == queue::OPEN
                    && self.io.n == 1
                    && self.io.sent.is_some()
                {
                    self.open_armed = true;
                }
                if self.phase == "decision-reopen"
                    && sel == decision::SOURCE_TWO
                    && self.io.n == 1
                    && self.io.sent.is_some()
                    && self.seen.is_empty()
                {
                    self.open_armed = true;
                }
                done
            }
            Op::Type(v, sel, text) => {
                let Some((b, view, owner)) = surface(w, v, &self.url) else {
                    return Ok(false);
                };
                self.io.bind(owner)?;
                self.io
                    .input(b, view, v, &self.url, sel, Input::Text(&text))?
            }
        };
        if done {
            writeln!(self.log, "ok: {label}")?;
            self.i += 1;
            self.io = Io::default();
            if self.i == self.plan.len() {
                writeln!(self.log, "PASS {}", self.phase)?;
                self.log.flush()?;
                return Ok(true);
            }
        }
        Ok(false)
    }
    pub(super) fn before_dispatch(&mut self, event: AppEvent) -> Option<AppEvent> {
        match self.snapshot_before_dispatch(event) {
            Ok(result) => result,
            Err(error) => {
                let _ = writeln!(self.log, "FAIL snapshot callback gate: {error}");
                let _ = self.log.flush();
                std::process::exit(1)
            }
        }
    }
    pub(super) fn tick(&mut self, w: &[Browser]) -> bool {
        if self.i == self.plan.len() {
            return true;
        }
        match self.advance(w) {
            Ok(finished) => finished,
            Err(e) => {
                if self.phase == "performance-lab-many" {
                    let _ = writeln!(
                        self.log,
                        "FAIL {}: {}",
                        self.plan[self.i].0,
                        self.lab_many.failure(w, e.as_ref())
                    );
                    let _ = self.log.flush();
                    std::process::exit(1)
                }
                if self.phase == "pencil" {
                    let phase = self
                        .plan
                        .get(self.i)
                        .map(|(_, op)| pencil::failure_phase(op))
                        .unwrap_or("unknown-phase");
                    let category = pencil_failure::cause(&e.to_string()).unwrap_or_else(|| {
                        if e.is::<std::io::Error>() {
                            "filesystem"
                        } else if e.is::<serde_json::Error>() {
                            "json"
                        } else if e.is::<windows::core::Error>() {
                            "native-call"
                        } else {
                            "unclassified"
                        }
                    });
                    let _ = writeln!(self.log, "pencil-fail: {phase} {category}");
                    let _ = self.log.flush();
                    std::process::exit(1)
                }
                if self.phase == "context-copy" {
                    let _ = writeln!(
                        self.log,
                        "copy proof: {}",
                        super::checkpoint_copy_host::fixture_report(w)
                    );
                }
                let _ = writeln!(
                    self.log,
                    "FAIL {}: {e}; owner events: {:?}",
                    self.plan[self.i].0, self.seen
                );
                let _ = self.log.flush();
                std::process::exit(1)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn example() -> BrowserData {
        let mut d = seed("work", "");
        d.work_items
            .create(WorkData::Task {
                title: "synthetic".into(),
                checklist: vec![],
            })
            .unwrap();
        d
    }
    fn seal(d: &BrowserData) -> Vec<u8> {
        protected_data::seal(&serde_json::to_vec(d).unwrap()).unwrap()
    }
    #[test]
    fn relaunch_accepts_only_the_same_minimal_protected_fixture() {
        let good = example();
        assert!(safe_reopen(&seal(&good), "synthetic").is_ok());
        assert!(safe_reopen(&serde_json::to_vec(&good).unwrap(), "synthetic").is_err());
        assert!(safe_reopen(&seal(&good), "different").is_err());
        let mut revised = good.clone();
        revised.work_items.set_done(1, 1, true).unwrap();
        assert!(safe_reopen(&seal(&revised), "synthetic").is_err());
        let mut other = good.clone();
        other.tabs[0] = Tab::web("http://127.0.0.1:65535/wrong");
        assert!(safe_reopen(&seal(&other), "synthetic").is_err());
        let mut extra = good.clone();
        extra.additional_windows.push(Default::default());
        assert!(safe_reopen(&seal(&extra), "synthetic").is_err());
        let mut note = good;
        note.notes = "unrelated synthetic value".into();
        assert!(safe_reopen(&seal(&note), "synthetic").is_err());
    }
}
