//! Explicit native Office fixture. No user documents, profile data, native
//! file picker or printer are touched. The real typed model, preview renderer
//! and shared Windows PDF backend run in two disposable WebViews.
use super::{windows_platform, AppEvent, BrowserProxy, Paper, PdfLayout, WindowMessage};
use literust_browser::{
    office_document::{BlockKind, OfficeBlock, OfficeDocument, OfficeSession, TextRun},
    office_print::preview_a4,
    storage::escape_html,
};
use serde::Deserialize;
use std::{
    cell::Cell,
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
    rc::Rc,
    sync::{
        atomic::{AtomicBool, AtomicI8, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tao::{
    event::Event,
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::run_return::EventLoopExtRunReturn,
    window::WindowBuilder,
};
use wry::{
    NewWindowResponse, PageLoadEvent, PermissionResponse, WebContext, WebViewBuilder,
    WebViewBuilderExtWindows, WebViewExtWindows,
};

#[derive(Deserialize)]
struct Fixture {
    title: String,
    paragraphs: Vec<String>,
    foreign: String,
    stale: String,
}

pub(super) fn root() -> Result<PathBuf, Box<dyn std::error::Error>> {
    let parent = PathBuf::from(
        std::env::var_os("LITERUST_OFFICE_TEST_PARENT").ok_or("Fixture parent missing")?,
    );
    let root =
        PathBuf::from(std::env::var_os("LITERUST_OFFICE_TEST_ROOT").ok_or("Fixture root missing")?);
    let token = std::env::var("LITERUST_OFFICE_TEST_TOKEN")?;
    if !parent.is_absolute()
        || !root.is_absolute()
        || token.len() != 32
        || !token
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        || !root
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.starts_with("literust-office-fixture-"))
        || root.canonicalize()? != parent.canonicalize()?.join(root.file_name().unwrap())
        || root.parent().and_then(|p| p.canonicalize().ok()) != Some(parent.canonicalize()?)
    {
        return Err("Office self-test requires a disposable fixture directory".into());
    }
    // Require an exact nonce and a fresh directory. Do not consume an existing
    // document or replace any artifact from a previous run.
    let mut entries = fs::read_dir(&root)?;
    let marker = entries
        .next()
        .transpose()?
        .ok_or("Fixture token file missing")?;
    if marker.file_name() != "fixture-token"
        || !marker.file_type()?.is_file()
        || marker.metadata()?.len() != 32
        || entries.next().is_some()
        || fs::read_to_string(marker.path())? != token
    {
        return Err("Office fixture directory is not fresh or token mismatched".into());
    }
    Ok(root)
}

fn new_document(fixture: &Fixture) -> OfficeDocument {
    OfficeDocument {
        title: fixture.title.clone(),
        blocks: fixture
            .paragraphs
            .iter()
            .map(|text| {
                OfficeBlock::text(
                    BlockKind::Paragraph,
                    vec![TextRun {
                        text: text.clone(),
                        bold: None,
                        italic: None,
                        underline: None,
                    }],
                )
            })
            .collect(),
    }
}

fn options() -> windows_platform::PdfOptions<'static> {
    windows_platform::PdfOptions {
        header: "",
        footer: "",
        captions: false,
        backgrounds: false,
        layout: PdfLayout {
            paper: Paper::A4,
            landscape: false,
            scale_percent: 100,
            margin_mm: 15,
        },
    }
}

enum Stage {
    Load,
    NavigateOrdinary,
    Probes,
    FailedPdf,
    RetryPdf,
    OrdinaryPdf,
    Complete,
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let root = root()?;
    let mut log = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join("results.log"))?;
    // The normal CLI sanitizes these only after native test dispatch; make
    // this standalone mode independent of any caller's WebView overrides.
    for key in [
        "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
        "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",
        "WEBVIEW2_USER_DATA_FOLDER",
        "WEBVIEW2_PIPE_FOR_SCRIPT_DEBUGGER",
    ] {
        std::env::remove_var(key);
    }
    let fixture: Fixture =
        serde_json::from_str(include_str!("../tools/office-acceptance.fixture.json"))?;
    let document = new_document(&fixture);
    let mut stale = document.clone();
    stale.title = fixture.stale.clone();
    let mut session = OfficeSession::new(stale)?;
    let old = session.revision();
    let revision = session.replace(&old, document.clone())?;
    if session.document_at(&old).is_ok() || !session.is_dirty() {
        return Err("Stale revision or dirty state was accepted".into());
    }
    let path = root.join("fixture.literust-office");
    session.save_as(&path, &revision)?;
    if session.is_dirty() {
        return Err("Saved Office document remains dirty".into());
    }
    drop(session);
    let session = OfficeSession::open(&path)?;
    let reopened = session.revision();
    let peer = OfficeSession::new(document.clone())?;
    if reopened.session == revision.session
        || session.document_at(&revision).is_ok()
        || session.document_at(&peer.revision()).is_ok()
        || session.is_dirty()
        || session.document_at(&reopened)? != &document
    {
        return Err("Typed document reopen or identity guard failed".into());
    }
    writeln!(
        log,
        "PASS: native-path typed document save/reopen and stale or foreign revision rejection"
    )?;

    let mut events = EventLoopBuilder::<WindowMessage>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title("LiteRust Office fixture")
        .with_visible(false)
        .build(&events)?;
    let proxy = BrowserProxy {
        window: window.id(),
        event_loop: events.create_proxy(),
    };
    let mut context = WebContext::new(Some(root.join("webview-context")));
    let ordinary_loaded = Arc::new(AtomicBool::new(false));
    let loaded = ordinary_loaded.clone();
    let ordinary = WebViewBuilder::new_with_web_context(&mut context)
        .with_visible(false)
        .with_focused(false)
        .with_permission_handler(|_| PermissionResponse::Deny)
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_bounds(super::rect(0., 0., 800., 1100.))
        .with_html("<!doctype html><meta charset=utf-8><title>ordinary before switch</title>")
        .with_on_page_load_handler(move |event, _| {
            if matches!(event, PageLoadEvent::Finished) {
                loaded.store(true, Ordering::Relaxed);
            }
        })
        .build_as_child(&window)?;
    let preview_loaded = Arc::new(AtomicBool::new(false));
    let loaded = preview_loaded.clone();
    let preview = WebViewBuilder::new()
        .with_environment(ordinary.environment())
        .with_visible(false)
        .with_focused(false)
        .with_incognito(true)
        .with_permission_handler(|_| PermissionResponse::Deny)
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_bounds(super::rect(0., 0., 800., 1100.))
        .with_html(preview_a4(session.document_at(&reopened)?)?)
        .with_on_page_load_handler(move |event, _| {
            if matches!(event, PageLoadEvent::Finished) {
                loaded.store(true, Ordering::Relaxed);
            }
        })
        .build_as_child(&window)?;
    windows_platform::verify_private(&preview)?;

    let mut stage = Stage::Load;
    let office_probe = Arc::new(AtomicI8::new(0));
    let ordinary_probe = Arc::new(AtomicI8::new(0));
    let office_busy = Rc::new(Cell::new(false));
    let ordinary_busy = Rc::new(Cell::new(false));
    let pdf_path = root.join("fixture-print.pdf");
    let ordinary_path = root.join("ordinary-print.pdf");
    let invalid_path = path.join("not-a-directory.pdf");
    let mut failure = None;
    let mut success = None;
    let mut ordinary_success = None;
    let started = Instant::now();
    let mut result: Result<(), Box<dyn std::error::Error>> =
        Err("Native Office fixture timed out".into());

    events.run_return(|event, _, flow| {
        *flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(50));
        if started.elapsed() >= Duration::from_secs(50) {
            let _ = writeln!(log, "FAIL: timed out waiting for native event");
            *flow = ControlFlow::Exit;
            return;
        }
        if let Event::UserEvent(WindowMessage::Browser {
            window: source,
            event,
        }) = event
        {
            if source == window.id() {
                match event {
                    AppEvent::OfficePdfFinished { request: 41, success } => failure = Some(success),
                    AppEvent::OfficePdfFinished { request: 42, success: done } => success = Some(done),
                    AppEvent::PdfFinished { path, success } if path == ordinary_path => {
                        ordinary_success = Some(success)
                    }
                    _ => {}
                }
            }
        }
        let next = (|| -> Result<(), Box<dyn std::error::Error>> {
            match stage {
                Stage::Load
                    if ordinary_loaded.load(Ordering::Relaxed)
                        && preview_loaded.load(Ordering::Relaxed) =>
                {
                    // Navigate the other native view, not the held Office
                    // preview. No network traffic: the local HTML fixture
                    // contains only an unrelated marker.
                    ordinary_loaded.store(false, Ordering::Relaxed);
                    ordinary.set_visible(true)?;
                    ordinary.load_html(&format!(
                        "<!doctype html><meta charset=utf-8><title>Ordinary fixture</title><main>{}</main>",
                        escape_html(&fixture.foreign)
                    ))?;
                    stage = Stage::NavigateOrdinary;
                }
                Stage::NavigateOrdinary if ordinary_loaded.load(Ordering::Relaxed) => {
                    let outcome = ordinary_probe.clone();
                    let expected = fixture.foreign.clone();
                    ordinary.evaluate_script_with_callback(
                        "document.querySelector('main')?.textContent ?? ''",
                        move |json| {
                            let correct = serde_json::from_str::<String>(&json)
                                .is_ok_and(|actual| actual == expected);
                            outcome.store(if correct { 1 } else { -1 }, Ordering::Relaxed);
                        },
                    )?;
                    ordinary.set_visible(false)?;
                    let outcome = office_probe.clone();
                    let mut expected = vec![fixture.title.clone()];
                    expected.extend(fixture.paragraphs.clone());
                    preview.evaluate_script_with_callback(
                        "Array.from(document.querySelectorAll('main h1,main p'),e=>e.textContent)",
                        move |json| {
                            let correct = serde_json::from_str::<Vec<String>>(&json)
                                .is_ok_and(|actual| actual == expected);
                            outcome.store(if correct { 1 } else { -1 }, Ordering::Relaxed);
                        },
                    )?;
                    stage = Stage::Probes;
                }
                Stage::Probes => {
                    let pair = (
                        office_probe.load(Ordering::Relaxed),
                        ordinary_probe.load(Ordering::Relaxed),
                    );
                    if pair.0 < 0 || pair.1 < 0 {
                        return Err("The held Office preview or navigated ordinary view had unexpected content".into());
                    }
                    if pair != (1, 1) {
                        return Ok(());
                    }
                    writeln!(log, "PASS: dedicated WebView2 preview retained exact Cyrillic content after distinct ordinary-view navigation")?;
                    let attempt = windows_platform::office_print_pdf(
                        &preview, invalid_path.clone(), options(), office_busy.clone(),
                        proxy.clone(), 41,
                    );
                    if attempt.is_err() {
                        failure = Some(false);
                    }
                    stage = Stage::FailedPdf;
                }
                Stage::FailedPdf if failure.is_some() => {
                    if failure != Some(false) || office_busy.get() || invalid_path.exists() {
                        return Err("Failed Office export left the preview busy or reported success".into());
                    }
                    windows_platform::office_print_pdf(
                        &preview, pdf_path.clone(), options(), office_busy.clone(), proxy.clone(), 42,
                    )?;
                    stage = Stage::RetryPdf;
                }
                Stage::RetryPdf if success.is_some() => {
                    if success != Some(true) || office_busy.get() || !pdf_path.is_file() {
                        return Err("Office retry did not produce a PDF or left the preview busy".into());
                    }
                    writeln!(log, "PASS: Office PrintToPdf rejected bad target and successfully retried with released busy state")?;
                    // Ordinary native PDF still targets the unrelated view.
                    // No physical printer is invoked by either operation.
                    windows_platform::print_pdf(
                        &ordinary, ordinary_path.clone(), options(), ordinary_busy.clone(), proxy.clone(),
                    )?;
                    stage = Stage::OrdinaryPdf;
                }
                Stage::OrdinaryPdf if ordinary_success.is_some() => {
                    if ordinary_success != Some(true) || ordinary_busy.get() || !ordinary_path.is_file() {
                        return Err("Ordinary native PDF export failed".into());
                    }
                    writeln!(log, "PASS: ordinary PrintToPdf completed separately")?;
                    stage = Stage::Complete;
                    result = Ok(());
                    *flow = ControlFlow::Exit;
                }
                _ => {}
            }
            Ok(())
        })();
        if let Err(error) = next {
            let _ = writeln!(log, "FAIL: {error}");
            result = Err(error);
            *flow = ControlFlow::Exit;
        }
    });
    result
}
