//! Explicit CI-only WebView2 storage test with synthetic data and loopback origin.
mod save_as;

use std::{
    io::Write,
    time::{Duration, Instant},
};
use tao::{
    event::Event,
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::run_return::EventLoopExtRunReturn,
    window::WindowBuilder,
};
use wry::{PageLoadEvent, WebContext, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};
#[derive(Debug)]
enum TestEvent {
    Loaded,
    Result(String),
}
// The old manual self-test can retain its fixed origin when neither dynamic
// fixture variable is present. CI always supplies both values and a disposable root.
fn storage_origin(
    port: Option<&str>,
    nonce: Option<&str>,
) -> Result<(String, String), &'static str> {
    match (port, nonce) {
        (None, None) => Ok(("http://127.0.0.1:37643/".into(), String::new())),
        (Some(port), Some(nonce))
            if !port.is_empty()
                && port.bytes().all(|c| c.is_ascii_digit())
                && nonce.len() == 32
                && nonce
                    .bytes()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)) =>
        {
            let port = port
                .parse::<u16>()
                .map_err(|_| "Invalid storage fixture port")?;
            if port == 0 {
                return Err("Invalid storage fixture port");
            }
            Ok((format!("http://127.0.0.1:{port}/"), nonce.to_owned()))
        }
        _ => Err("Invalid storage fixture port or nonce"),
    }
}
pub fn run(phase: &str) -> Result<(), Box<dyn std::error::Error>> {
    let (id, private, write, expected) = match phase {
        "write-a" => ("a", false, true, "alpha"),
        "read-a" => ("a", false, false, "alpha"),
        "empty-b" => ("b", false, false, ""),
        "write-b" => ("b", false, true, "beta"),
        "read-b" => ("b", false, false, "beta"),
        "empty-private" => ("a", true, false, ""),
        "write-private" => ("a", true, true, "gamma"),
        _ => return Err("Unknown session test phase".into()),
    };
    let root = if let Some(path) = std::env::var_os("LITERUST_SESSION_TEST_ROOT") {
        std::path::PathBuf::from(path)
    } else {
        std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA missing")?)
            .join("LiteRustSessionTest")
    };
    let port = std::env::var_os("LITERUST_SESSION_TEST_PORT")
        .map(|s| s.into_string())
        .transpose()
        .map_err(|_| "Invalid storage fixture port")?;
    let nonce = std::env::var_os("LITERUST_SESSION_TEST_NONCE")
        .map(|s| s.into_string())
        .transpose()
        .map_err(|_| "Invalid storage fixture nonce")?;
    let (url, nonce) = storage_origin(port.as_deref(), nonce.as_deref())?;
    if !nonce.is_empty() {
        // Only use the disposable directory created by the CI harness. Reject a
        // redirect through symlinks/junctions before writing any browser data.
        let runner = std::path::PathBuf::from(
            std::env::var_os("RUNNER_TEMP").ok_or("Fixture parent missing")?,
        )
        .canonicalize()?;
        let parent = root.parent().ok_or("Fixture parent missing")?;
        if root.file_name().and_then(|n| n.to_str()) != Some("storage")
            || !parent
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("literust-session-fixture-"))
            || parent.canonicalize()?.parent() != Some(runner.as_path())
        {
            return Err("Expected a disposable storage fixture root".into());
        }
        if root.exists() && root.canonicalize()? != parent.canonicalize()?.join("storage") {
            return Err("Storage fixture path resolves outside its root".into());
        }
    }
    std::fs::create_dir_all(&root)?;
    let mut log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join("results.log"))?;
    writeln!(log, "{phase}: starting")?;
    let mut events = EventLoopBuilder::<TestEvent>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title("LiteRust storage self-test")
        .with_visible(false)
        .build(&events)?;
    let mut context = WebContext::new(Some(root.join(id)));
    let proxy = events.create_proxy();
    let titles = proxy.clone();
    // Exercise InPrivate against the same environment that contains profile A.
    let anchor = if private {
        Some(
            WebViewBuilder::new_with_web_context(&mut context)
                .with_visible(false)
                .build_as_child(&window)?,
        )
    } else {
        None
    };
    let builder = match &anchor {
        Some(anchor) => WebViewBuilder::new()
            .with_incognito(true)
            .with_environment(anchor.environment()),
        None => WebViewBuilder::new_with_web_context(&mut context),
    };
    let origin = url.clone();
    let view = builder
        .with_url(url)
        .with_on_page_load_handler(move |event, url| {
            if matches!(event, PageLoadEvent::Finished) && url == origin {
                let _ = proxy.send_event(TestEvent::Loaded);
            }
        })
        .with_document_title_changed_handler(move |title| {
            if let Some(value) = title.strip_prefix("TEST:") {
                let _ = titles.send_event(TestEvent::Result(value.to_string()));
            }
        })
        .build_as_child(&window)?;
    if private {
        super::windows_platform::verify_private(&view)?;
    }
    let expected = serde_json::to_string(expected)?;
    let guard = if nonce.is_empty() {
        String::new()
    } else {
        format!(
            r#"if(document.querySelector('meta[name="literust-session-fixture"]')?.content!=='{nonce}'){{document.title='TEST:FAIL-fixture';return;}}"#
        )
    };
    let script = format!(
        r#"(()=>{{try{{{guard}const writing={write},expected={expected};if(writing){{localStorage.setItem('fixture',expected);document.cookie='fixture='+expected+'; Max-Age=86400; Path=/; SameSite=Lax';}}const req=indexedDB.open('fixture',1);req.onupgradeneeded=()=>req.result.createObjectStore('values');req.onerror=()=>document.title='TEST:FAIL';req.onsuccess=()=>{{const db=req.result,tx=db.transaction('values',writing?'readwrite':'readonly'),store=tx.objectStore('values');if(writing)store.put(expected,'fixture');const read=store.get('fixture');let value='';read.onsuccess=()=>value=read.result||'';tx.oncomplete=()=>{{const cookie=document.cookie.split('; ').find(c=>c.startsWith('fixture='))?.slice(8)||'';const ok=(localStorage.getItem('fixture')||'')===expected&&cookie===expected&&value===expected;db.close();document.title='TEST:'+(ok?'PASS':'FAIL');}};tx.onerror=()=>document.title='TEST:FAIL';}};}}catch{{document.title='TEST:FAIL-script';}}}})();"#
    );
    let started = Instant::now();
    let mut sent = false;
    let mut result = None;
    let mut failure = "Timed out before the fixture document finished loading";
    let mut settled = None;
    events.run_return(|event, _, flow| {
        *flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(100));
        match event {
            Event::UserEvent(TestEvent::Loaded) if !sent => {
                sent = true;
                failure = "Timed out waiting for the storage assertions";
                if view.evaluate_script(&script).is_err() {
                    failure = "Could not run the storage assertions";
                    result = Some(false);
                    *flow = ControlFlow::Exit;
                }
            }
            Event::UserEvent(TestEvent::Result(value)) => {
                result = Some(value == "PASS");
                failure = match value.as_str() {
                    "FAIL-fixture" => "Unexpected fixture document",
                    "FAIL-script" => "Storage fixture script failed",
                    _ => "Cookie/localStorage/IndexedDB assertion failed",
                };
                settled = Some(Instant::now());
            }
            _ => {}
        }
        if started.elapsed() > Duration::from_secs(30)
            || settled.is_some_and(|time: Instant| time.elapsed() > Duration::from_secs(2))
        {
            *flow = ControlFlow::Exit;
        }
    });
    drop(view);
    drop(anchor);
    drop(context);
    let pass = result == Some(true);
    if !pass {
        writeln!(log, "{phase}: {failure}")?;
    }
    writeln!(log, "{phase}: {}", if pass { "PASS" } else { "FAIL" })?;
    if pass {
        Ok(())
    } else {
        Err(failure.into())
    }
}

#[cfg(test)]
#[test]
fn storage_fixture_origin_is_numeric_and_loopback_only() {
    let nonce = "0123456789abcdef0123456789abcdef";
    assert_eq!(
        storage_origin(Some("49221"), Some(nonce)).unwrap().0,
        "http://127.0.0.1:49221/"
    );
    assert!(storage_origin(None, None).is_ok());
    for port in [
        "",
        "0",
        "65536",
        "127.0.0.1:42",
        "+42",
        "42/path",
        "https://example.test",
    ] {
        assert!(storage_origin(Some(port), Some(nonce)).is_err(), "{port}");
    }
    assert!(storage_origin(Some("42"), None).is_err());
    assert!(storage_origin(None, Some(nonce)).is_err());
    assert!(storage_origin(Some("42"), Some("wrong nonce")).is_err());
}

pub fn downloads() -> Result<(), Box<dyn std::error::Error>> {
    use super::{windows_platform, AppEvent, BrowserProxy, WindowMessage};
    use literust_browser::storage::{DownloadAction, DownloadStatus};
    use std::{cell::RefCell, rc::Rc};

    let root = std::path::PathBuf::from(
        std::env::var_os("LITERUST_SESSION_TEST_ROOT").ok_or("Download test root missing")?,
    );
    if !root.is_absolute() || !root.is_dir() {
        return Err("Download test root must be an existing absolute directory".into());
    }
    let port = std::env::var("LITERUST_DOWNLOAD_TEST_PORT")?.parse::<u16>()?;
    let mut log = std::fs::File::create(root.join("results.log"))?;
    let mut events = EventLoopBuilder::<WindowMessage>::with_user_event().build();
    let window = WindowBuilder::new().with_visible(false).build(&events)?;
    let proxy = BrowserProxy {
        window: window.id(),
        event_loop: events.create_proxy(),
    };
    let mut context = WebContext::new(Some(root.join("WebView2")));
    let view = WebViewBuilder::new_with_web_context(&mut context)
        .with_visible(false)
        .build_as_child(&window)?;
    // The download fixture may only write inside its own directory.
    let download_dir = root.join("files");
    std::fs::create_dir(&download_dir)?;
    let downloads = windows_platform::Downloads::default();
    let active = windows_platform::configure(
        &view,
        proxy,
        Rc::new(RefCell::new(Default::default())),
        &downloads,
        false,
    )?;
    unsafe {
        use webview2_com::{
            take_pwstr, DownloadStartingEventHandler,
            Microsoft::Web::WebView2::Win32::ICoreWebView2_4,
        };
        use windows::core::{Interface, HSTRING, PWSTR};
        let directory = download_dir.clone();
        let core: ICoreWebView2_4 = view.webview().cast()?;
        core.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut uri = PWSTR::null();
                args.DownloadOperation()?.Uri(&mut uri)?;
                let uri = take_pwstr(uri);
                let file = if uri.ends_with("/complete") {
                    "complete.bin"
                } else {
                    "cancel.bin"
                };
                args.SetCancel(true)?;
                args.SetResultFilePath(&HSTRING::from(directory.join(file).as_os_str()))?;
                args.SetHandled(true)?;
                args.SetCancel(false)
            })),
            &mut 0,
        )?;
    }
    view.load_url(&format!("http://127.0.0.1:{port}/complete"))?;

    let started = Instant::now();
    let mut result = Err("Native download fixture timed out");
    let mut phase = 0;
    let mut progress_event_seen = false;
    events.run_return(|event, _, flow| {
        *flow = ControlFlow::WaitUntil(started + Duration::from_secs(30));
        if started.elapsed() >= Duration::from_secs(30) {
            *flow = ControlFlow::Exit;
            return;
        }
        let Event::UserEvent(WindowMessage::Browser { event, .. }) = event else {
            return;
        };
        if let AppEvent::DownloadState {
            id,
            status,
            progress,
            ..
        } = &event
        {
            let _ = writeln!(
                log,
                "transition: {id} {status:?} {progress:?}, reason={:?}",
                downloads.interrupt_reason(*id)
            );
        }
        if matches!(event, AppEvent::DownloadBytesChanged) {
            progress_event_seen = true;
            return;
        }
        let next = match event {
            AppEvent::DownloadStarted { id, .. } if phase == 0 => {
                downloads.control(id, DownloadAction::Pause)
            }
            AppEvent::DownloadState {
                id,
                status: DownloadStatus::Paused,
                progress,
                ..
            } if phase == 1 => progress.can_resume && downloads.control(id, DownloadAction::Resume),
            AppEvent::DownloadState {
                status: DownloadStatus::Running,
                ..
            } if phase == 2 => true,
            AppEvent::DownloadState {
                id,
                file,
                status: DownloadStatus::Completed,
                progress,
                ..
            } if phase == 3 => {
                let _ = writeln!(
                    log,
                    "completed: active={}, retained={}, received={}, total={:?}, file={}",
                    active.get(),
                    downloads.contains(id),
                    progress.received,
                    progress.total,
                    file.is_file()
                );
                !downloads.contains(id)
                    && active.get() == 0
                    && progress.total == Some(progress.received)
                    && progress.received > 0
                    && file.starts_with(&download_dir)
                    && file.is_file()
                    && view
                        .load_url(&format!("http://127.0.0.1:{port}/cancel"))
                        .is_ok()
            }
            AppEvent::DownloadStarted { id, .. } if phase == 4 => {
                downloads.control(id, DownloadAction::Cancel)
            }
            AppEvent::DownloadState {
                id,
                status: DownloadStatus::Cancelled,
                ..
            } if phase == 5 => {
                if active.get() == 0 && !downloads.contains(id) {
                    result = Ok(());
                }
                *flow = ControlFlow::Exit;
                true
            }
            _ => false,
        };
        let _ = writeln!(log, "phase {phase}: {next}");
        if !next {
            result = Err("Unexpected native download transition");
            *flow = ControlFlow::Exit;
        }
        phase += 1;
    });
    result?;
    if !progress_event_seen {
        return Err("No native download progress event reached the manager".into());
    }
    writeln!(
        log,
        "PASS: native byte progress events reach the manager without polling"
    )?;
    writeln!(
        log,
        "PASS: native pause, resume, completion, cancellation and callback cleanup"
    )?;
    Ok(())
}

pub fn split(private_mode: bool) -> Result<(), Box<dyn std::error::Error>> {
    use super::{
        create_browser, dispatch_browser_event, AppEvent, UiCommand, WindowMessage, WindowOptions,
    };
    use literust_browser::{
        local_profiles::Catalog,
        split_view::{Axis, Operation, Pane},
        storage::{BrowserData, Tab},
        tab_groups::Color,
    };
    use std::sync::{
        atomic::{AtomicI32, Ordering},
        Arc,
    };

    let root = std::path::PathBuf::from(
        std::env::var_os("LITERUST_SESSION_TEST_ROOT").ok_or("Split test root missing")?,
    );
    if !root.is_absolute() || !root.is_dir() || !super::profile_root().starts_with(&root) {
        return Err("Split test requires isolated fixture profile storage".into());
    }
    let diagnostic_log = root.join("fixture-events.jsonl");
    let _ = super::DIAGNOSTICS.set(literust_browser::diagnostics::Journal::open(
        (!private_mode).then(|| diagnostic_log.clone()),
    ));
    let port = std::env::var("LITERUST_SPLIT_TEST_PORT")?.parse::<u16>()?;
    let urls = ["one", "two", "three"].map(|name| format!("http://127.0.0.1:{port}/{name}"));
    let mut log = std::fs::File::create(root.join("results.log"))?;
    let mut events = EventLoopBuilder::<WindowMessage>::with_user_event().build();
    let mut data = BrowserData {
        tabs: vec![Tab::web(&urls[0]), Tab::web(&urls[1])],
        ..BrowserData::default()
    }
    .clean();
    data.account_prompt_seen = true;
    data.auto_discard = true;
    data.live_tab_budget = 1;
    let ids = [data.tabs[0].id, data.tabs[1].id];
    assert!(data.tab_groups.create(
        &mut data.tabs,
        &mut data.active,
        &ids,
        "Fixture",
        Color::Teal
    ));
    let options = WindowOptions {
        private_mode,
        downloads: Default::default(),
        local_profiles: Catalog::load(&super::app_root())?,
        vpn_vault: Default::default(),
        vpn_port: None,
        vpn_running: false,
        system_vpn_active: false,
    };
    let mut browser = create_browser(&events, &events.create_proxy(), data, options, None)?;
    let started = Instant::now();
    let mut stage = 0;
    let mut original_generations = [0; 2];
    let saved_page = root.join("saved-page.html");
    let mut save_callback = None;
    let mut save_waiting = None;
    let mut resources_measured = false;
    let mut dirty_tab = 0;
    let mut pinned_tab = 0;
    let mut idle_tab = 0;
    let mut settings_id = 0;
    let mut vpn_tabs = Vec::new();
    let mut vpn_active = 0;
    let mut refresh_home = 0;
    let mut refresh_site = 0;
    // 0 = not ready, -1 = callback outstanding, 1 = draft seeded,
    // 2 = draft still visible, -2 = regression.
    let refresh_probe = Arc::new(AtomicI32::new(0));
    let link_panel = Arc::new(AtomicI32::new(0));
    let mut pdf_result = None;
    let pdf_path = root.join("fixture-print.pdf");
    // An existing PDF is not a directory. This target must fail without
    // touching any user file or selecting a physical print device.
    let failed_pdf_path = pdf_path.join("must-not-exist.pdf");
    let mut pdf_failure_result = None;
    let renderer_continued = Arc::new(AtomicI32::new(0));
    let page_position = Arc::new(AtomicI32::new(-1));
    let selection_result = Arc::new(std::sync::Mutex::new(None::<String>));
    let mut previous_translation_document = None;
    let mut since = started;
    let mut result = Err("Split test timed out");
    let scroll = [Arc::new(AtomicI32::new(-1)), Arc::new(AtomicI32::new(-1))];
    let loaded = |browser: &super::Browser, id: u64, url: &str| {
        browser.pages.get(&id).is_some_and(|page| {
            !page.loading && page.view.url().is_ok_and(|current| current == url)
        })
    };

    events.run_return(|event, target, flow| {
        *flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(50));
        if started.elapsed() >= Duration::from_secs(45) {
            if stage == 9 {
                result = Err(save_waiting.unwrap_or("Save As phase did not finish before the fixture deadline"));
            }
            *flow = ControlFlow::Exit;
            return;
        }
        if let Event::UserEvent(WindowMessage::Browser { event, .. }) = event {
            if let AppEvent::ResourcesMeasured(sample) = &event {
                resources_measured = sample.process_count.is_some_and(|count| count > 0)
                    && sample.memory_coverage > 0 && sample.private_bytes.is_some_and(|bytes| bytes > 0)
                    && sample.cpu_coverage > 0 && sample.cpu_percent.is_some_and(|cpu| (0.0..=100.0).contains(&cpu));
                let _ = writeln!(log, "resource sample: {sample:?}");
            }
            if let AppEvent::PdfFinished { path, success } = &event {
                if path == &pdf_path { pdf_result = Some(*success); }
                if path == &failed_pdf_path { pdf_failure_result = Some(*success); }
            }
            if let AppEvent::SavePageFinished { saved, cancelled } = &event {
                save_callback = Some((*saved, *cancelled));
            }
            if let AppEvent::TranslationSelected { document, text, .. } = &event {
                let _ = writeln!(
                    log,
                    "selection: tab={}, active={}, tools={}, expected={}",
                    document.tab, browser.active_id(),
                    browser.panel.as_deref() == Some("tools"),
                    text.as_deref() == Some("First"),
                );
            }
            dispatch_browser_event(&mut browser, event);
        }
        if !browser.ready || since.elapsed() < Duration::from_millis(500) {
            return;
        }
        let mut test_stage = || -> Result<bool, &'static str> {
            match stage {
                0 if loaded(&browser, ids[0], &urls[0]) => {
                    log_runtime_memory(&browser.pages[&ids[0]].view, "single", &mut log);
                    browser.run_split(Operation::Open { tab: ids[1] });
                }
                1 if loaded(&browser, ids[1], &urls[1]) => {
                    log_runtime_memory(&browser.pages[&ids[0]].view, "split", &mut log);
                    if browser.pages.len() != 2 || browser.data.split.is_none() {
                        return Err(
                            "The split did not retain both WebViews under the 1-page budget",
                        );
                    }
                    for id in ids {
                        let mut visible = windows::core::BOOL::default();
                        let view = &browser.pages[&id].view;
                        if unsafe { view.controller().IsVisible(&mut visible) }.is_err()
                            || !visible.as_bool()
                        {
                            return Err("A split WebView is not visible");
                        }
                        if private_mode && super::windows_platform::verify_private(view).is_err() {
                            return Err("A pane left the InPrivate profile");
                        }
                    }
                    // The profile zoom is global: shortcuts must affect both live
                    // split controllers without scaling the LiteRust toolbar.
                    for (shortcut, expected) in [("zoom_in", 1.1), ("zoom_in", 1.2), ("zoom_reset", 1.0)] {
                        browser.run_shortcut(shortcut);
                        for (view, factor) in [
                            (&browser.pages[&ids[0]].view, expected),
                            (&browser.pages[&ids[1]].view, expected),
                            (&browser.toolbar, 1.0),
                        ] {
                            let mut actual = 0.0;
                            unsafe { view.controller().ZoomFactor(&mut actual) }
                                .map_err(|_| "Read controller zoom")?;
                            if (actual - factor).abs() > 0.0001 {
                                return Err("Zoom shortcut did not update both panes or changed the toolbar");
                            }
                        }
                    }
                    browser.run_split(Operation::Axis {
                        axis: Axis::Vertical,
                    });
                    browser.run_split(Operation::Resize { percent: 33 });
                    let first = browser.pages[&ids[0]]
                        .view
                        .bounds()
                        .map_err(|_| "Read first bounds")?;
                    let second = browser.pages[&ids[1]]
                        .view
                        .bounds()
                        .map_err(|_| "Read second bounds")?;
                    if first.position.to_physical::<i32>(1.0).y
                        >= second.position.to_physical::<i32>(1.0).y
                        || first.size.to_physical::<u32>(1.0).height
                            >= second.size.to_physical::<u32>(1.0).height
                    {
                        return Err(
                            "Vertical split or resize did not change the controller bounds",
                        );
                    }
                    browser.pages[&ids[1]]
                        .view
                        .focus()
                        .map_err(|_| "Focus second pane")?;
                    browser.pages[&ids[1]]
                        .view
                        .evaluate_script(
                            "const extent=document.createElement('div');                             extent.style.height=(window.innerHeight+1800)+'px';                             document.body.append(extent);window.scrollTo(0,900);",
                        )
                        .map_err(|_| "Scroll the second WebView")?;
                }
                2 if browser.active_id() == ids[1] => {
                    for (id, value) in ids.into_iter().zip(&scroll) {
                        let value = value.clone();
                        browser.pages[&id]
                            .view
                            .evaluate_script_with_callback("window.scrollY", move |json| {
                                value.store(
                                    json.trim().parse::<i32>().unwrap_or(-2),
                                    Ordering::Relaxed,
                                );
                            })
                            .map_err(|_| "Read independent scroll state")?;
                    }
                    return Ok(true);
                }
                3 if scroll
                    .iter()
                    .all(|value| value.load(Ordering::Relaxed) != -1) =>
                {
                    let first = scroll[0].load(Ordering::Relaxed);
                    let second = scroll[1].load(Ordering::Relaxed);
                    let _ = writeln!(log, "scroll positions: first={first} second={second}");
                    if first != 0 || second < 600 {
                        return Err(
                            "Scrolling the second pane affected the first or did not occur",
                        );
                    }
                    browser.pick_omnibox(
                        literust_browser::omnibox::Action::Visit { url: urls[2].clone() },
                        Some(Pane::Second),
                    );
                }
                4 if loaded(&browser, ids[1], &urls[2]) => {
                    if !loaded(&browser, ids[0], &urls[0]) {
                        return Err("Navigating the second pane affected the first");
                    }
                    browser.run_split(Operation::Swap);
                    let snapshot = browser.session();
                    if !snapshot.split.is_some_and(|split| {
                        split.panes == [ids[1], ids[0]] && split.focus == Pane::First
                    }) || snapshot.tab_groups.entries().len() != 1
                    {
                        return Err("Swap or session snapshot lost the selected tab or group");
                    }
                    browser.data.auto_discard = false;
                    original_generations = ids.map(|id| browser.pages[&id].generation);
                    let id = browser
                        .data
                        .create_workspace("Workspace fixture")
                        .map_err(|_| "Could not create workspace")?;
                    browser.select_workspace(id);
                    if browser.data.workspace.current != Some(id)
                        || browser.data.tabs.len() != 1
                        || browser.data.split.is_some()
                        || !browser.data.tab_groups.entries().is_empty()
                        || browser
                            .pages
                            .values()
                            .any(|page| page.workspace == 0 && page.foreground)
                    {
                        return Err("Switching spaces exposed ordinary tabs or their WebViews");
                    }
                }
                5 => {
                    let active = browser
                        .data
                        .workspace
                        .current
                        .ok_or("Active workspace missing")?;
                    // Closing this workspace's only tab requests a window close.
                    // A parked operation must veto *before* dropping the current
                    // Home controller or adding a phantom recovery entry.
                    let sole = browser.active_id();
                    let generation = browser.pages.get(&sole).ok_or("Sole workspace page missing")?.generation;
                    let closed = browser.closed_tabs.get(&active).cloned();
                    for print in [true, false] {
                        let parked = browser.pages.get(&ids[0]).ok_or("Parked page missing")?;
                        parked.printing.set(print);
                        parked.downloads.set(usize::from(!print));
                        browser.handle(UiCommand::CloseTab { index: 0, tab_id: Some(sole) });
                        let parked = browser.pages.get(&ids[0]).ok_or("Parked operation was discarded")?;
                        parked.printing.set(false);
                        parked.downloads.set(0);
                        if browser.close_requested || browser.active_id() != sole
                            || browser.pages.get(&sole).is_none_or(|page| page.generation != generation)
                            || browser.closed_tabs.get(&active) != closed.as_ref()
                        {
                            return Err("Blocked last-tab close changed the tab, controller, or recovery stack");
                        }
                    }
                    if !browser.data.workspaces.update(
                        active,
                        "Named fixture",
                        literust_browser::workspaces::Display {
                            accent: Some(0x336699),
                            compact_tabs: Some(true),
                        },
                    ) || browser.data.display_customization().accent != Some(0x336699)
                    {
                        return Err("Workspace customization was not applied");
                    }
                    let snapshot = super::window_snapshot(
                        std::slice::from_ref(&browser),
                        0,
                        &Default::default(),
                    );
                    let serialized = serde_json::to_vec(&snapshot)
                        .map_err(|_| "Workspace could not be serialized")?;
                    let restored = serde_json::from_slice::<BrowserData>(&serialized)
                        .map_err(|_| "Workspace could not be deserialized")?
                        .clean();
                    let parked = restored
                        .workspace
                        .ordinary
                        .as_ref()
                        .ok_or("Original tabs missing after serialization")?;
                    if parked
                        .split
                        .is_none_or(|split| split.panes != [ids[1], ids[0]])
                        || parked.tab_groups.entries().len() != 1
                        || restored.active_workspace().map(|space| space.name.as_str())
                            != Some("Named fixture")
                    {
                        return Err("Workspace restore lost the group, Split View or preferences");
                    }
                    browser.select_workspace(0);
                    if browser.data.workspace.current.is_some()
                        || browser.data.display_customization().accent == Some(0x336699)
                        || browser.data.tab_groups.entries().len() != 1
                        || browser.active_id() != ids[1]
                        || ids.map(|id| browser.pages[&id].generation) != original_generations
                    {
                        return Err(
                            "Returning to ordinary tabs reloaded a page or lost the selection",
                        );
                    }
                    browser.run_split(Operation::Close { pane: Pane::First });
                    if browser.data.split.is_some()
                        || browser.active_id() != ids[0]
                        || browser.pages.contains_key(&ids[1])
                        || browser.data.tabs.len() != 2
                    {
                        return Err(
                            "Closing a pane did not release the WebView and preserve its tab",
                        );
                    }
                }
                6 => {
                    browser.panel = Some("tools".into());
                    browser.handle(UiCommand::NoteCreate);
                    let note = browser.data.notebook.entries().first().ok_or("Note was not created")?.id;
                    browser.handle(UiCommand::NoteEdit {
                        id: note,
                        edit: literust_browser::notes::Edit::Body { value: "Fixture note".into() },
                    });
                    browser.handle(UiCommand::NoteLink { id: note, attach: true });
                    let entry = browser.data.notebook.get(note).ok_or("Note was not retained")?;
                    if entry.body != "Fixture note" || entry.url.as_deref() != Some(urls[0].as_str())
                        || browser.note_save_at.is_none() != private_mode
                    {
                        return Err("Note edit, page link or private persistence policy failed");
                    }
                    if !private_mode {
                        let path = root.join("notes-fixture.json");
                        browser.data.save(&path).map_err(|_| "Could not save the fixture notebook")?;
                        let restored = BrowserData::load(&path).map_err(|_| "Could not load fixture notes")?;
                        if restored.notebook.get(note) != Some(entry) {
                            return Err("Note did not survive a profile round trip");
                        }
                    }
                    let selected = selection_result.clone();
                    browser.pages[&ids[0]].view.evaluate_script_with_callback(
                        r"(() => {
                            const text = document.querySelector('main')?.firstChild;
                            const selection = window.getSelection();
                            if (text && selection) {
                                const range = document.createRange();
                                range.selectNodeContents(text);
                                selection.removeAllRanges();
                                selection.addRange(range);
                            }
                            return { text:selection?.toString().trim(), path:location.pathname,
                                found:!!text, height:innerHeight };
                        })()",
                        move |json| {
                            *selected.lock().unwrap() = Some(json);
                        },
                    ).map_err(|_| "Set test page selection")?;
                }
                7 => {
                    let Some(selected) = selection_result.lock().unwrap().take() else {
                        return Ok(false);
                    };
                    if !serde_json::from_str::<serde_json::Value>(&selected).ok()
                        .is_some_and(|json| json["text"] == "First")
                    {
                        let _ = writeln!(log, "selection fixture result: {selected}");
                        return Err("WebView did not select the fixture text");
                    }
                    browser.handle(UiCommand::AppearancePanel { open: true, name: Some("tools".into()) });
                    browser.request_translation();
                }
                8 if browser.translation_selection.as_ref().is_some_and(|(_,text)| text == "First") => {
                    set_fixture_save_destination(&browser.pages[&ids[0]].view, &saved_page)
                        .map_err(|_| "Prepare native Save As destination")?;
                    browser.save_page();
                }
                9 => {
                    match save_as::probe(save_callback, browser.pages[&ids[0]].printing(), || {
                        std::fs::read_to_string(&saved_page)
                    }) {
                        save_as::Probe::Ready => {}
                        save_as::Probe::Failed(reason) => return Err(reason),
                        save_as::Probe::Waiting(reason) => {
                            if save_waiting != Some(reason) {
                                let _ = writeln!(log, "phase 9 waiting: {reason}");
                                save_waiting = Some(reason);
                            }
                            // Reobserve only; never issue another Save As or extend the deadline.
                            since = Instant::now();
                            return Ok(false);
                        }
                    }
                    // A reload reuses the controller and URL, but not the source document.
                    // Exercise the confirmation gate without opening any translation service.
                    previous_translation_document = browser.translation_selection.as_ref().map(|(document, _)| *document);
                    browser.load_page_url(ids[0], &urls[0]);
                }
                10 if loaded(&browser, ids[0], &urls[0]) => {
                    let document = previous_translation_document.ok_or("Missing fixture translation preview")?;
                    let current = browser.translation_document().ok_or("Missing reloaded fixture document")?;
                    if document.tab != current.tab || document.view != current.view || document.navigation == current.navigation {
                        return Err("Fixture did not reload the same tab and controller into a new document");
                    }
                    let request = browser.translation_request;
                    if browser.take_current_translation().is_some() {
                        return Err("Reload retained a translation confirmation from the old document");
                    }
                    dispatch_browser_event(&mut browser, AppEvent::TranslationSelected {
                        document, request, text: Some("late fixture".into()),
                    });
                    if browser.translation_selection.is_some() {
                        return Err("Reload accepted a delayed selection from the old document");
                    }
                    browser.handle(UiCommand::AppearancePanel { open: false, name: None });
                    browser.pages[&ids[0]].view.evaluate_script("window.scrollTo(0,245);")
                        .map_err(|_| "Set scroll restoration fixture")?;
                    browser.new_tab(Some(&urls[1]));
                    dirty_tab = browser.active_id();
                }
                11 if loaded(&browser, dirty_tab, &urls[1]) => {
                    browser.pages[&dirty_tab].view.evaluate_script(
                        "const field=document.createElement('input');field.value='changed';document.body.append(field);",
                    ).map_err(|_| "Add fixture form data")?;
                    browser.new_tab(Some(&urls[2]));
                    pinned_tab = browser.active_id();
                }
                12 if loaded(&browser, pinned_tab, &urls[2]) => {
                    let id = {
                        let data = &mut browser.data;
                        let (tabs, active, groups) = (&mut data.tabs, &mut data.active, &mut data.tab_groups);
                        if !groups.create(tabs, active, &[pinned_tab], "Pinned fixture", Color::Blue) {
                            return Err("Create pinned group for resource test");
                        }
                        let Some(id) = tabs.iter().find(|tab| tab.id == pinned_tab).and_then(|tab| tab.group) else {
                            return Err("Pinned fixture tab has no group");
                        };
                        id
                    };
                    browser.handle(UiCommand::TabGroup {
                        operation: literust_browser::tab_groups::Operation::Pin { id },
                    });
                    browser.new_tab(None);
                    browser.handle(UiCommand::AppearancePanel { open: true, name: Some("settings".into()) });
                    browser.handle(UiCommand::SampleResources);
                    browser.handle(UiCommand::DiscardBackground);
                }
                13 if resources_measured && !browser.pages.contains_key(&ids[0])
                    && browser.release_deadline().is_none() =>
                {
                    let counts = browser.tab_counts();
                    if counts.pinned != 1 || !browser.pages.contains_key(&dirty_tab)
                        || !browser.pages.contains_key(&pinned_tab)
                        || !browser.pages.contains_key(&browser.active_id())
                    {
                        return Err("Resource release lost a visible, pinned or edited tab");
                    }
                    if browser.data.tabs.iter().find(|tab| tab.id == ids[0]).and_then(|tab| tab.scroll_position) != Some([0,245]) {
                        return Err("Released tab did not retain its scroll position");
                    }
                    browser.handle(UiCommand::AppearancePanel { open: false, name: None });
                    let index = browser.data.tabs.iter().position(|tab| tab.id == ids[0]).ok_or("Released tab missing")?;
                    browser.handle(UiCommand::SelectTab { index, tab_id: Some(ids[0]) });
                }
                14 if loaded(&browser, ids[0], &urls[0]) => {
                    let position = page_position.clone();
                    browser.pages[&ids[0]].view.evaluate_script_with_callback("Math.round(window.scrollY)", move |json| {
                        position.store(json.trim().parse::<f64>().map(|value| value as i32).unwrap_or(-2), Ordering::Relaxed);
                    }).map_err(|_| "Read restored scroll")?;
                }
                15 if page_position.load(Ordering::Relaxed) != -1 => {
                    let position = page_position.load(Ordering::Relaxed);
                    let _ = writeln!(log, "restored scroll position: {position}");
                    if position.abs_diff(245) > 1 {
                        return Err("Released tab did not restore its scroll position");
                    }
                }
                16 => {
                    let internal = browser.data.tabs.iter().find(|tab| tab.url == super::NEW_TAB
                        && browser.pages.contains_key(&tab.id)).ok_or("Missing internal resource fixture")?.id;
                    if !test_low_hint(&browser.pages[&internal].view)
                        || test_low_hint(&browser.pages[&dirty_tab].view)
                        || test_low_hint(&browser.pages[&pinned_tab].view)
                    {
                        return Err("Default background hints reached a site or missed the browser page");
                    }
                    browser.handle(UiCommand::SetBackgroundPolicy { policy: literust_browser::tab_resources::BackgroundPolicy::Off });
                    if test_low_hint(&browser.pages[&internal].view) {
                        return Err("Disabling automatic background hints did not restore the standard target");
                    }
                    let _ = browser.proxy.send_event(AppEvent::Ui(UiCommand::NewTab));
                }
                17 if browser.active_id() != ids[0] => {
                    idle_tab = browser.active_id();
                    browser.handle(UiCommand::Navigate { value: urls[2].clone() });
                }
                18 if loaded(&browser, idle_tab, &urls[2]) => {
                    let index = browser.data.tabs.iter().position(|tab| tab.id == ids[0]).ok_or("Visible fixture went missing")?;
                    browser.handle(UiCommand::SelectTab { index, tab_id: Some(ids[0]) });
                    for id in [dirty_tab, pinned_tab, idle_tab] {
                        browser.pages.get_mut(&id).ok_or("Missing background fixture tab")?.last_visible =
                            Instant::now() - Duration::from_secs(61);
                    }
                    browser.pages[&idle_tab].view.evaluate_script(
                        "window.fixtureTicks=0;setInterval(()=>window.fixtureTicks++,100);",
                    ).map_err(|_| "Could not prepare background script")?;
                    browser.handle(UiCommand::SetBackgroundPolicy { policy: literust_browser::tab_resources::BackgroundPolicy::IdleSites });
                }
                19 if test_low_hint(&browser.pages[&idle_tab].view) && browser.release_deadline().is_none() => {
                    if test_low_hint(&browser.pages[&dirty_tab].view)
                        || test_low_hint(&browser.pages[&pinned_tab].view)
                        || test_low_hint(&browser.pages[&ids[0]].view)
                    {
                        return Err("The optional idle hint changed an edited, pinned or visible page");
                    }
                    browser.pages[&idle_tab].view.evaluate_script("window.startIdleTicks=window.fixtureTicks;")
                        .map_err(|_| "Could not mark background script progress")?;
                }
                20 if since.elapsed() >= Duration::from_millis(1800) => {
                    let result = renderer_continued.clone();
                    browser.pages[&idle_tab].view.evaluate_script_with_callback(
                        "window.fixtureTicks > window.startIdleTicks",
                        move |json| result.store(if json == "true" { 1 } else { -1 }, Ordering::Relaxed),
                    ).map_err(|_| "Could not assess background script progress")?;
                }
                21 if renderer_continued.load(Ordering::Relaxed) != 0 => {
                    if renderer_continued.load(Ordering::Relaxed) != 1 {
                        return Err("The background page script stopped under the memory hint");
                    }
                }
                22 => {
                    browser.handle(UiCommand::AppearancePanel { open: true, name: Some("settings".into()) });
                    browser.handle(UiCommand::ReadDiagnostics { preview: true });
                    let text = browser.diagnostic_preview.as_ref().ok_or("Diagnostic preview missing")?;
                    let report: serde_json::Value = serde_json::from_str(text).map_err(|_| "Invalid report JSON")?;
                    if report["private_window"] != private_mode
                        || !report["rust_build"].as_str().is_some_and(|version| version.starts_with("rustc "))
                        || report["runtime"].is_null()
                        || report["events"].as_array().is_none_or(Vec::is_empty)
                        || text.contains("127.0.0.1")
                        || text.contains("Fixture note")
                        || diagnostic_log.is_file() == private_mode
                    {
                        return Err("Diagnostics omitted status or included a URL, note or private history");
                    }
                    let output = root.join("fixture-diagnostic-report.json");
                    browser.write_diagnostics(&output).map_err(|_| "Write fixture diagnostics export")?;
                    if !std::fs::read_to_string(&output).is_ok_and(|report| report == *text) {
                        return Err("The exported report changed after its preview");
                    }
                    browser.handle(UiCommand::AppearancePanel { open: false, name: None });
                    if browser.diagnostic_preview.is_some() {
                        return Err("Closing Settings kept the export preview active");
                    }
                }
                23 => {
                    browser.handle(UiCommand::ShowSettings);
                    settings_id = browser.active_id();
                }
                24 if browser.panel.as_deref() == Some("settings") => {
                    if browser.print_source().is_some() { return Err("Toolbar-only Settings exposed a print source"); }
                    browser.handle(UiCommand::ShowSettings);
                    if browser.active_id() != settings_id || browser.pages.contains_key(&settings_id) {
                        return Err("Reopening Settings changed its identity or created a site WebView");
                    }
                    browser.handle(UiCommand::NewTab);
                }
                25 if !browser.appearance_open && browser.pages.contains_key(&browser.active_id()) => {
                    let home = browser.active_id();
                    let generation = browser.pages[&home].generation;
                    let mut colors = browser.data.customization;
                    colors.background_color = Some(0x182838);
                    browser.handle(UiCommand::SetCustomization { value: colors });
                    if browser.pages.get(&home).is_none_or(|page| page.generation != generation) {
                        return Err("A color change recreated the home WebView");
                    }
                    browser.handle(UiCommand::ShowSettings);
                }
                26 if browser.panel.as_deref() == Some("settings") => {
                    if browser.active_id() != settings_id || browser.data.tabs.iter().filter(|tab| tab.url == literust_browser::storage::SETTINGS).count() != 1 {
                        return Err("Settings did not reuse its original tab");
                    }
                    browser.handle(UiCommand::CloseTab { index: browser.data.active, tab_id: Some(settings_id) });
                }
                27 if !browser.appearance_open => {
                    if browser.data.tabs.iter().any(|tab| tab.id == settings_id) {
                        return Err("Closing Settings kept its tab");
                    }
                    browser.navigate_internal(&urls[0]);
                }
                28 if loaded(&browser, browser.active_id(), &urls[0]) => {
                    let source = browser.print_source().ok_or("Loaded fixture has no print source")?;
                    let (_, scoped_document) = source.split_once(':').ok_or("Missing print window identity")?;
                    let foreign = format!("{}:{scoped_document}", super::next_print_window_instance());
                    if !browser.confirm_print_source(&source) || browser.confirm_print_source(&foreign) {
                        return Err("Print source validation accepted a stale source or rejected the active fixture");
                    }
                    let page = &browser.pages[&browser.active_id()];
                    super::windows_platform::print_pdf(
                        &page.view, pdf_path.clone(),
                        super::windows_platform::PdfOptions {
                            header: "LiteRust header", footer: "LiteRust footer", captions: true, backgrounds: true,
                            layout: super::PdfLayout { paper: super::Paper::A4, landscape: true, scale_percent: 90, margin_mm: 15 },
                        },
                        page.printing.clone(), browser.proxy.clone(),
                    ).map_err(|_| "WebView2 rejected PDF export")?;
                }
                29 if pdf_result.is_some() => {
                    use std::io::Read;
                    let mut magic = [0; 5];
                    std::fs::File::open(&pdf_path).and_then(|mut f| f.read_exact(&mut magic))
                        .map_err(|_| "Fixture PDF did not reach disk")?;
                    if &magic != b"%PDF-" || browser.print_source().is_none() {
                        return Err("Fixture export is not PDF or the source remained unavailable");
                    }
                    if pdf_result != Some(true) || browser.pages[&browser.active_id()].printing() {
                        return Err("PDF export failed or the page remained busy");
                    }
                    let page = &browser.pages[&browser.active_id()];
                    if super::windows_platform::print_pdf(
                        &page.view, failed_pdf_path.clone(),
                        super::windows_platform::PdfOptions {
                            header: "", footer: "", captions: false, backgrounds: false,
                            layout: super::PdfLayout::default(),
                        }, page.printing.clone(), browser.proxy.clone(),
                    ).is_err() {
                        // Some runtime versions reject the bad target before registering a callback.
                        pdf_failure_result = Some(false);
                    }
                    browser.sync_toolbar();
                }
                30 if pdf_failure_result.is_some() => {
                    let state: serde_json::Value = serde_json::from_str(&browser.toolbar_state_cache.borrow())
                        .map_err(|_| "Missing toolbar state after export failure")?;
                    let source = browser.print_source().ok_or("Failed PDF export kept the page busy")?;
                    if pdf_failure_result != Some(false) || failed_pdf_path.exists()
                        || state["print_source"].as_str() != Some(source.as_str()) {
                        return Err("Failed PDF export did not restore the active toolbar source");
                    }
                    vpn_tabs = browser.data.tabs.iter().map(|t| t.id).collect();
                    vpn_active = browser.active_id();
                    browser.toolbar.evaluate_script("document.getElementById('vpn-toolbar').click()").map_err(|_| "VPN click failed")?;
                }
                31 if browser.panel.as_deref() == Some("vpn") => {
                    if !browser.vpn_clipped.get() || browser.active_id() != vpn_active || !browser.data.tabs.iter().map(|t| t.id).eq(vpn_tabs.iter().copied()) {
                        return Err("Opening VPN changed tabs or failed to clip the toolbar");
                    }
                    browser.toolbar.evaluate_script("document.getElementById('vpn-toolbar').click()").map_err(|_| "VPN close failed")?;
                }
                32 if !browser.appearance_open => {
                    if browser.vpn_clipped.get() || browser.active_id() != vpn_active || !browser.data.tabs.iter().map(|t| t.id).eq(vpn_tabs.iter().copied()) {
                        return Err("Closing VPN changed tabs or kept the toolbar clipped");
                    }
                    check_bookmarks_and_reopen(&mut browser)?;
                    check_split_service_panel(&mut browser)?;
                    // Keep the existing loopback peer and add one disposable home tab.
                    browser.run_split(Operation::Exit);
                    refresh_site = browser.active_id();
                    if !super::valid_web_url(browser.current_url()) {
                        return Err("Missing loopback peer for home refresh fixture");
                    }
                    browser.new_tab(Some(super::NEW_TAB));
                    refresh_home = browser.active_id();
                    if refresh_home == refresh_site || browser.current_url() != super::NEW_TAB {
                        return Err("Could not create home refresh fixture");
                    }
                    browser.run_split(Operation::Open { tab: refresh_site });
                }
                33 => {
                    // Wait for the real home document, then seed an unsaved widget
                    // title and search field without submitting a query or save.
                    match refresh_probe.load(Ordering::Relaxed) {
                        0 => {
                            probe_home_refresh_draft(&browser, refresh_home, &refresh_probe, true)?;
                            return Ok(false);
                        }
                        1 => {}
                        _ => return Ok(false),
                    }
                    let split = browser.data.split.ok_or("Home split fixture missing")?;
                    browser.focus_split_pane(split.pane(refresh_site).ok_or("Home refresh peer missing")?);
                    let layout = browser.data.split;
                    let site_generation = browser.pages.get(&refresh_site).ok_or("Home refresh peer controller missing")?.generation;
                    let engine = alternate_fixture_engine(browser.data.search_engine);
                    browser.handle(UiCommand::SetSearchEngine { engine });
                    if browser.data.split != layout
                        || browser.active_id() != refresh_site
                        || browser.pages.get(&refresh_site).is_none_or(|page| page.generation != site_generation)
                        || !browser.pages.contains_key(&refresh_home)
                    {
                        return Err("Customization removed a visible home Split pane or changed its site peer");
                    }
                    probe_home_refresh_draft(&browser, refresh_home, &refresh_probe, false)?;
                }
                34 if refresh_probe.load(Ordering::Relaxed) != -1 => {
                    if refresh_probe.load(Ordering::Relaxed) != 2 {
                        return Err("Visible home draft was lost or search provider was not updated during customization refresh");
                    }
                    // Leaving Split makes the same unsaved home document a
                    // background tab; a second refresh must not bypass its guard.
                    browser.run_split(Operation::Exit);
                    let engine = alternate_fixture_engine(browser.data.search_engine);
                    browser.handle(UiCommand::SetSearchEngine { engine });
                    if browser.data.split.is_some()
                        || browser.active_id() != refresh_site
                        || !browser.pages.contains_key(&refresh_home)
                    {
                        return Err("Customization removed a background home tab with an unsaved draft");
                    }
                    probe_home_refresh_draft(&browser, refresh_home, &refresh_probe, false)?;
                }
                35 if refresh_probe.load(Ordering::Relaxed) != -1 => {
                    if refresh_probe.load(Ordering::Relaxed) != 2 {
                        return Err("Background home draft was lost or search provider was not updated during customization refresh");
                    }
                    check_stale_home_commands(&mut browser, refresh_home)?;
                }
                36 => {
                    // Automatic release may exceed its target while a clean
                    // background page is pinned. Removing that protection must
                    // trigger the ordinary guarded release without another click.
                    browser.handle(UiCommand::SetBackgroundPolicy {
                        policy: literust_browser::tab_resources::BackgroundPolicy::Off,
                    });
                    browser.handle(UiCommand::SetResourceMode {
                        mode: literust_browser::tab_resources::Mode::Automatic,
                    });
                }
                37 if browser.release_deadline().is_none() => {
                    let group = browser.data.tabs.iter().find(|tab| tab.id == pinned_tab)
                        .and_then(|tab| tab.group).ok_or("Pinned release fixture group missing")?;
                    if !browser.data.tab_groups.entries().iter().any(|entry| entry.id == group && entry.pinned)
                        || browser.pages.get(&pinned_tab).is_none_or(|page| page.foreground)
                        || browser.pages.len() <= 1
                    {
                        return Err("Automatic release fixture requires a pinned background WebView over budget");
                    }
                    browser.handle(UiCommand::TabGroup {
                        operation: literust_browser::tab_groups::Operation::Pin { id: group },
                    });
                    if browser.pages.contains_key(&pinned_tab) && browser.release_deadline().is_none() {
                        return Err("Unpinning an eligible page did not schedule automatic release");
                    }
                }
                38 if browser.release_deadline().is_none() => {
                    if browser.pages.contains_key(&pinned_tab)
                        || !browser.data.tabs.iter().any(|tab| tab.id == pinned_tab)
                        || !browser.pages.contains_key(&browser.active_id())
                    {
                        return Err("Unpinning did not release only the background controller while preserving its tab");
                    }
                }
                39 | 41 if browser.active_id() == refresh_home && !browser.appearance_open => {
                    // Follow the actual anchors through WebView2's navigation callback,
                    // not a toolbar command or a synthetic click destination.
                    let selector = if stage == 39 { ".customize" } else { ".sign-in" };
                    browser.pages.get(&refresh_home).ok_or("Missing source Home for link")?.view
                        .evaluate_script(&format!("document.querySelector('{selector}').click()"))
                        .map_err(|_| "Could not click the Home service link")?;
                }
                40 | 42 if browser.appearance_open => {
                    let (url, panel) = if stage == 40 {
                        (literust_browser::storage::APPEARANCE, "appearance")
                    } else {
                        (literust_browser::storage::ACCOUNTS, "accounts")
                    };
                    if browser.current_url() != url {
                        return Err("Home service link opened a different destination");
                    }
                    // These panels report only open:true, not their name, to
                    // Rust. Verify the actual visible panel in the toolbar DOM.
                    match link_panel.load(Ordering::Relaxed) {
                        0 => {
                            link_panel.store(-1, Ordering::Relaxed);
                            let result = link_panel.clone();
                            browser.toolbar.evaluate_script_with_callback(
                                &format!("document.getElementById('{panel}')?.hidden === false"),
                                move |json| result.store(if json.trim() == "true" { 1 } else { 2 }, Ordering::Relaxed),
                            ).map_err(|_| "Could not inspect the Home link destination")?;
                            return Ok(false);
                        }
                        -1 => return Ok(false),
                        1 => link_panel.store(0, Ordering::Relaxed),
                        _ => return Err("Home service link did not expose its panel"),
                    }
                    let index = browser.data.tabs.iter().position(|tab| tab.id == refresh_home)
                        .ok_or("Home service link discarded its source tab")?;
                    browser.handle(UiCommand::SelectTab { index, tab_id: Some(refresh_home) });
                }
                43 if browser.active_id() == refresh_home && !browser.appearance_open => {
                    if !private_mode {
                        check_peer_vpn_restart(&browser, target)?;
                    }
                }
                _ => return Ok(false),
            }
            Ok(true)
        };
        match test_stage() {
            Ok(true) => {
                let _ = writeln!(log, "phase {stage}: true");
                stage += 1;
                since = Instant::now();
                if stage == 44 {
                    result = Ok(());
                    *flow = ControlFlow::Exit;
                }
            }
            Ok(false) => {}
            Err(reason) => {
                let _ = writeln!(log, "phase {stage}: {reason}");
                result = Err(reason);
                *flow = ControlFlow::Exit;
            }
        }
    });
    result?;
    writeln!(
        log,
        "PASS: bookmark command and capacity-safe tab restoration"
    )?;
    writeln!(
        log,
        "PASS: Settings reuse, switch, closure and home WebView retention on recolor"
    )?;
    writeln!(log,"PASS: separate native WebViews, navigation, scroll, resize, layout, swap, closure and group state")?;
    writeln!(log, "PASS: service tabs never appear in Split View; direct selection and Back/Forward retain standalone tab identity")?;
    writeln!(
        log,
        "PASS: clearing History refreshes the unfocused Split pane and preserves the peer site"
    )?;
    writeln!(
        log,
        "PASS: customization preserves visible Split and background home drafts"
    )?;
    writeln!(
        log,
        "PASS: stale Home commands cannot mutate the current document"
    )?;
    writeln!(log, "PASS: current Home links open Appearance and Accounts; queued links cannot change the replacement tab or document")?;
    writeln!(
        log,
        "PASS: a parked print or download blocks last-tab close without losing the current tab"
    )?;
    writeln!(log, "PASS: workspace switching retained the original WebViews, selection, groups, Split View and display preferences")?;
    writeln!(
        log,
        "PASS: note editing and page links, native selection capture, and native Save As HTML"
    )?;
    writeln!(log, "PASS: stale translation selection and delayed reply rejected after reload of the same WebView")?;
    writeln!(log, "PASS: print source rejects foreign window and service tab, PDF signature and failed export recovery verified")?;
    writeln!(log, "PASS: process metrics, edited and pinned tab protection, manual release and scroll restoration")?;
    writeln!(
        log,
        "PASS: unpinning schedules guarded automatic release without another tab switch"
    )?;
    writeln!(
        log,
        "PASS: real WebView2 background policy, protected tabs and continued page scripts"
    )?;
    writeln!(
        log,
        "PASS: diagnostic report, private log isolation and exact preview export"
    )?;
    if !private_mode {
        writeln!(log, "PASS: VPN route changes are refused before vault write or restart while another window downloads or prints")?;
        writeln!(log, "PASS: locked VPN vault preserves scope, selection and routing; retry persists only scope")?;
        writeln!(log, "PASS: VPN hub diagnostics retain vault on invalid key and locked import; stale worker ignored; route changes blocked during probe")?;
    }
    Ok(())
}

/// A second native window requests a process-wide VPN restart while the first
/// has synthetic download/print activity. No tunnel starts and no vault changes.
fn check_peer_vpn_restart(
    owner: &super::Browser,
    target: &tao::event_loop::EventLoopWindowTarget<super::WindowMessage>,
) -> Result<(), &'static str> {
    use super::{
        create_browser, dispatch_window_browser_event, AppEvent, UiCommand, WindowOptions,
    };
    let page = owner
        .pages
        .get(&owner.active_id())
        .ok_or("VPN restart fixture requires a live page")?;
    let options = WindowOptions {
        private_mode: false,
        downloads: owner.downloads.clone(),
        local_profiles: owner.local_profiles.clone(),
        vpn_vault: owner.vpn_vault.clone(),
        vpn_port: None,
        vpn_running: false,
        system_vpn_active: false,
    };
    let mut sender = create_browser(
        target,
        &owner.proxy.event_loop,
        literust_browser::storage::BrowserData::default().clean(),
        options,
        Some(owner),
    )
    .map_err(|_| "Create second window for VPN restart fixture")?;
    check_vpn_scope_persistence(&mut sender, owner)?;
    check_vpn_hub_diagnostics(&mut sender, owner)?;
    sender.vpn_vault = std::rc::Rc::new(literust_browser::vpn::Vault {
        enabled: true,
        selected: 0,
        system_scope: false,
        nodes: literust_browser::vpn::import_with_kind(
            "http://127.0.0.1:18081\nhttp://127.0.0.1:18082",
            None,
            literust_browser::vpn::ImportKind::Keys,
        )?,
    });
    sender.vpn_running = true;
    let before = sender.vpn_vault.clone();
    let path = super::profile_root().join("vpn.dpapi");
    let bytes = std::fs::read(&path).ok();
    for (printing, hot) in [(false, false), (true, false), (false, true), (true, true)] {
        page.downloads.set(usize::from(!printing));
        page.printing.set(printing);
        dispatch_window_browser_event(
            &mut sender,
            std::iter::once(owner),
            AppEvent::Ui(UiCommand::VpnApply {
                enabled: hot,
                selected: usize::from(hot),
                system: !hot,
            }),
        );
        page.downloads.set(0);
        page.printing.set(false);
        if sender.restart_requested
            || sender.vpn_hot_request.is_some()
            || !std::rc::Rc::ptr_eq(&before, &sender.vpn_vault)
            || std::fs::read(&path).ok() != bytes
        {
            return Err("Busy peer did not block a process-wide VPN restart and vault write");
        }
    }
    dispatch_window_browser_event(
        &mut sender,
        std::iter::once(owner),
        AppEvent::Ui(UiCommand::VpnApply {
            enabled: true,
            selected: 1,
            system: false,
        }),
    );
    if sender.restart_requested
        || sender.vpn_hot_request.is_none_or(|v| v.selected != 1)
        || std::fs::read(&path).ok() != bytes
    {
        return Err(
            "Idle browser-only switch must stage a route, not restart or save before readiness",
        );
    }
    Ok(())
}

/// Exercise real IPC dispatch and a denied atomic replacement, without starting a tunnel.
fn check_vpn_scope_persistence(
    sender: &mut super::Browser,
    owner: &super::Browser,
) -> Result<(), &'static str> {
    use super::{dispatch_window_browser_event, AppEvent, UiCommand};
    use literust_browser::{vpn, vpn_platform};
    use std::{fs, os::windows::fs::OpenOptionsExt, rc::Rc};

    let root = super::profile_root();
    let path = root.join("vpn.dpapi");
    if path
        .try_exists()
        .map_err(|_| "Check isolated VPN fixture")?
    {
        return Err("VPN scope test requires a fresh fixture");
    }
    let mut expected = vpn::Vault {
        nodes: vpn::import_with_kind(
            "http://127.0.0.1:18081\nhttp://127.0.0.1:18082",
            None,
            vpn::ImportKind::Keys,
        )?,
        selected: 1,
        ..Default::default()
    };
    vpn_platform::save(&root, &expected).map_err(|_| "Seed isolated VPN vault")?;
    sender.vpn_vault = Rc::new(expected.clone());
    for system in [true, false] {
        let previous = sender.vpn_vault.clone();
        let bytes = fs::read(&path).map_err(|_| "Read fixture ciphertext")?;
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .map_err(|_| "Lock fixture vault against replacement")?;
        for command in [
            UiCommand::VpnScope { system },
            UiCommand::VpnApply {
                enabled: true,
                selected: 0,
                system,
            },
        ] {
            dispatch_window_browser_event(sender, std::iter::once(owner), AppEvent::Ui(command));
            if !Rc::ptr_eq(&previous, &sender.vpn_vault)
                || sender.restart_requested
                || sender.vpn_running
                || sender.vpn_hot_request.is_some()
            {
                return Err("Rejected VPN write changed live settings or requested a route");
            }
        }
        drop(lock);
        if fs::read(&path).map_err(|_| "Reread fixture vault")? != bytes {
            return Err("Rejected VPN write replaced fixture ciphertext");
        }
        dispatch_window_browser_event(
            sender,
            std::iter::once(owner),
            AppEvent::Ui(UiCommand::VpnScope { system }),
        );
        expected.system_scope = system;
        let disk = vpn_platform::load(&root).map_err(|_| "Reload committed scope")?;
        let wanted = serde_json::to_value(&expected).map_err(|_| "Encode fixture settings")?;
        let same = |v: &vpn::Vault| serde_json::to_value(v).is_ok_and(|actual| actual == wanted);
        if !same(&disk)
            || !same(&sender.vpn_vault)
            || sender.restart_requested
            || sender.vpn_running
            || sender.vpn_hot_request.is_some()
        {
            return Err("Scope retry did not persist only the new scope while VPN stayed off");
        }
    }
    Ok(())
}

/// Dispatch synthetic worker completions through the production native handlers.
/// No real key, external request, or route is created by this lifecycle fixture.
fn check_vpn_hub_diagnostics(
    sender: &mut super::Browser,
    owner: &super::Browser,
) -> Result<(), &'static str> {
    use super::{dispatch_window_browser_event, next_vpn_worker_id, AppEvent, UiCommand};
    use literust_browser::vpn;
    use std::{fs, os::windows::fs::OpenOptionsExt, rc::Rc};

    let path = super::profile_root().join("vpn.dpapi");
    let bytes = fs::read(&path).map_err(|_| "Read hub fixture ciphertext")?;
    let previous = sender.vpn_vault.clone();
    let invalid = vpn::import_with_kind(
        "vless://synthetic-invalid-uuid@example.test:443",
        None,
        vpn::ImportKind::Keys,
    )
    .expect_err("synthetic invalid key");
    let worker_id = next_vpn_worker_id();
    sender.vpn_importing = true;
    sender.vpn_worker_id = Some(worker_id);
    dispatch_window_browser_event(
        sender,
        std::iter::once(owner),
        AppEvent::VpnImported {
            worker_id: next_vpn_worker_id(),
            result: Err("unexpected stale worker reply"),
        },
    );
    if sender.vpn_worker_id != Some(worker_id)
        || !sender.vpn_importing
        || !sender.vpn_import_error.is_empty()
    {
        return Err("Stale import completion changed hub state");
    }
    dispatch_window_browser_event(
        sender,
        std::iter::once(owner),
        AppEvent::VpnImported {
            worker_id,
            result: Err(invalid),
        },
    );
    if sender.vpn_importing
        || sender.vpn_worker_id.is_some()
        || sender.vpn_import_error != invalid
        || !Rc::ptr_eq(&sender.vpn_vault, &previous)
        || fs::read(&path).ok().as_ref() != Some(&bytes)
    {
        return Err("Invalid import did not preserve vault and reason");
    }

    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .map_err(|_| "Lock hub fixture ciphertext")?;
    let worker_id = next_vpn_worker_id();
    sender.vpn_importing = true;
    sender.vpn_worker_id = Some(worker_id);
    sender.vpn_import_error = "";
    dispatch_window_browser_event(
        sender,
        std::iter::once(owner),
        AppEvent::VpnImported {
            worker_id,
            result: Ok(vpn::import_with_kind(
                "http://127.0.0.1:18083",
                None,
                vpn::ImportKind::Keys,
            )?),
        },
    );
    drop(lock);
    if sender.vpn_importing
        || sender.vpn_worker_id.is_some()
        || sender.vpn_import_error != "Не удалось сохранить VPN-ключи"
        || !Rc::ptr_eq(&sender.vpn_vault, &previous)
        || fs::read(&path).ok().as_ref() != Some(&bytes)
    {
        return Err("Failed encrypted import did not preserve previous vault");
    }
    sender.vpn_import_error = "";

    // No real tunnel; exercise stale identity, route mutation guard and
    // stopped-route result on the native dispatcher only.
    let mut active = (*previous).clone();
    active.enabled = true;
    sender.vpn_vault = Rc::new(active);
    sender.vpn_running = true;
    dispatch_window_browser_event(
        sender,
        std::iter::once(owner),
        AppEvent::Ui(UiCommand::VpnProbe {
            active_server: usize::MAX,
        }),
    );
    if sender.vpn_probing || sender.vpn_worker_id.is_some() {
        return Err("Stale selected server launched a probe");
    }
    let worker_id = next_vpn_worker_id();
    sender.vpn_worker_id = Some(worker_id);
    sender.vpn_probing = true;
    sender.vpn_probe = "Проверяем HTTPS через VPN…".into();
    dispatch_window_browser_event(
        sender,
        std::iter::once(owner),
        AppEvent::Ui(UiCommand::VpnApply {
            enabled: false,
            selected: 0,
            system: false,
        }),
    );
    dispatch_window_browser_event(
        sender,
        std::iter::once(owner),
        AppEvent::VpnProbed {
            worker_id: next_vpn_worker_id(),
            result: Ok(1),
        },
    );
    if !sender.vpn_probing
        || sender.restart_requested
        || !sender.vpn_vault.enabled
        || sender.vpn_worker_id != Some(worker_id)
        || sender.vpn_hot_request.is_some()
    {
        return Err("Pending probe allowed route change or stale reply");
    }
    sender.vpn_running = false;
    dispatch_window_browser_event(
        sender,
        std::iter::once(owner),
        AppEvent::VpnProbed {
            worker_id,
            result: Ok(42),
        },
    );
    if sender.vpn_probe != "VPN остановился"
        || sender.vpn_probing
        || sender.vpn_worker_id.is_some()
        || fs::read(&path).ok().as_ref() != Some(&bytes)
    {
        return Err("A stopped route cannot report successful HTTPS");
    }
    sender.vpn_probe.clear();
    sender.vpn_vault = previous;
    Ok(())
}

/// Exercise the production command and shortcut handlers in the disposable Windows fixture.
fn check_bookmarks_and_reopen(browser: &mut super::Browser) -> Result<(), &'static str> {
    use literust_browser::{
        omnibox::{Action, Command},
        storage::{Tab, BOOKMARKS, MAX_TABS},
    };

    browser.pick_omnibox(
        Action::Command {
            command: Command::Bookmarks,
        },
        None,
    );
    if browser.current_url() != BOOKMARKS {
        return Err("The bookmark command did not select the bookmark manager");
    }
    browser.run_shortcut("close_tab");
    let workspace = browser.workspace_id();
    let pending = browser
        .closed_tabs
        .get(&workspace)
        .cloned()
        .unwrap_or_default();
    if pending.last().map(String::as_str) != Some(BOOKMARKS) {
        return Err("Closing the manager did not add it to the active workspace history");
    }

    // Fill only the model with synthetic tabs; do not launch unnecessary WebViews.
    let before = browser.data.tabs.len();
    if before >= MAX_TABS {
        return Err("Fixture unexpectedly started at the tab limit");
    }
    for offset in 0..MAX_TABS - before {
        let mut tab = Tab::new();
        tab.id = browser.next_tab_id + offset as u64;
        browser.data.tabs.push(tab);
    }
    browser.run_shortcut("reopen_tab");
    let retained = browser.data.tabs.len() == MAX_TABS
        && browser.closed_tabs.get(&workspace) == Some(&pending);
    browser.data.tabs.truncate(before);
    if !retained {
        return Err("A failed restore at the tab limit changed the history");
    }
    browser.run_shortcut("reopen_tab");
    if browser.current_url() != BOOKMARKS
        || browser.data.tabs.len() != before + 1
        || browser.closed_tabs[&workspace] != pending[..pending.len() - 1]
    {
        return Err("Restore after freeing space did not consume exactly the newest entry");
    }
    Ok(())
}

/// Use two existing synthetic web tabs after the original Split and resource
/// fixture has finished. Prefer live controllers, but let normal Select/Open
/// restore an evicted page. Do not rely on asynchronous document loading.
fn check_split_service_panel(browser: &mut super::Browser) -> Result<(), &'static str> {
    use super::UiCommand;
    use literust_browser::{
        split_view::{Operation, Pane, SplitView},
        storage::BOOKMARKS,
    };
    let service = browser.active_id();
    if browser.current_url() != BOOKMARKS {
        return Err("Expected the restored bookmark manager fixture");
    }
    let mut candidates = browser
        .data
        .tabs
        .iter()
        .filter(|tab| super::valid_web_url(&tab.url) && SplitView::supports_tab(tab))
        .map(|tab| tab.id)
        .collect::<Vec<_>>();
    candidates.sort_by_key(|id| !browser.pages.contains_key(id));
    let first = *candidates
        .first()
        .ok_or("Missing first split fixture tab")?;
    let second = *candidates
        .get(1)
        .ok_or("Missing second split fixture tab")?;
    let ids = browser
        .data
        .tabs
        .iter()
        .map(|tab| tab.id)
        .collect::<Vec<_>>();
    let select = |browser: &mut super::Browser, id| -> Result<(), &'static str> {
        let index = browser
            .data
            .tabs
            .iter()
            .position(|tab| tab.id == id)
            .ok_or("Missing service split fixture tab")?;
        browser.handle(UiCommand::SelectTab {
            index,
            tab_id: Some(id),
        });
        if browser.active_id() != id {
            return Err("Selecting the split fixture tab failed");
        }
        Ok(())
    };
    browser.run_split(Operation::Open { tab: first });
    if browser.data.split.is_some() {
        return Err("Opening Split View alongside an active service created a pane");
    }
    select(browser, first)?;
    browser.run_split(Operation::Open { tab: second });
    let before = browser
        .data
        .split
        .ok_or("Expected a two-page split fixture")?;
    browser.run_split(Operation::Choose {
        pane: Pane::Second,
        tab: service,
    });
    if browser.data.split != Some(before) || browser.active_id() != first {
        return Err("Choosing a service tab mutated Split View");
    }
    select(browser, service)?;
    if browser.data.split.is_some() || browser.pages.contains_key(&service) {
        return Err("Selecting a service tab left Split View or created a page controller");
    }
    select(browser, first)?;
    browser.run_split(Operation::Open { tab: second });
    if browser.data.split.is_none() {
        return Err("Failed to restore the normal split fixture");
    }
    let original_url = browser.current_url().to_owned();
    browser.data.tabs[browser.data.active]
        .back
        .push(BOOKMARKS.into());
    browser.handle(UiCommand::Back);
    if browser.data.split.is_some()
        || browser.current_url() != BOOKMARKS
        || browser.active_id() != first
        || browser.pages.contains_key(&first)
    {
        return Err("Navigating back to a service page did not exit Split View");
    }
    browser.handle(UiCommand::Forward);
    if browser.data.split.is_some()
        || browser.current_url() != original_url
        || browser.active_id() != first
        || !browser.pages.contains_key(&first)
        || !browser
            .data
            .tabs
            .iter()
            .map(|tab| tab.id)
            .eq(ids.iter().copied())
    {
        return Err("Forward navigation changed tab identity or created an invalid split");
    }
    // The History page is also a cached internal WebView. Clear from the
    // other focused Split pane and verify only History is reloaded, without
    // waiting for an asynchronous document callback or reopening a site.
    select(browser, second)?;
    browser
        .data
        .record_visit("https://history-fixture.example.test/", "Synthetic visit");
    browser.navigate_internal(super::HISTORY);
    browser.run_split(Operation::Open { tab: first });
    let split = browser.data.split.ok_or("History split fixture missing")?;
    browser.focus_split_pane(split.pane(first).ok_or("History peer missing")?);
    let layout = browser.data.split;
    let history_serial = browser
        .pages
        .get(&second)
        .ok_or("History page missing")?
        .navigation_serial
        .get();
    let site_serial = browser
        .pages
        .get(&first)
        .ok_or("History peer view missing")?
        .navigation_serial
        .get();
    browser.handle(UiCommand::ClearHistory);
    if !browser.data.history.is_empty()
        || !browser.closed_tabs.is_empty()
        || browser
            .data
            .tabs
            .iter()
            .any(|tab| !tab.back.is_empty() || !tab.forward.is_empty())
        || browser.data.split != layout
        || browser.active_id() != first
        || browser
            .pages
            .get(&second)
            .is_none_or(|page| page.navigation_serial.get() == history_serial)
        || browser
            .pages
            .get(&first)
            .is_none_or(|page| page.navigation_serial.get() != site_serial)
    {
        return Err("Clear history retained visit stacks, missed the History pane, or reloaded the peer site");
    }
    Ok(())
}

/// Reuse the same active Home controller with a nonmatching navigation serial.
/// A valid but stale SaveHome or Navigate must stop before any mutation.
fn check_stale_home_commands(browser: &mut super::Browser, id: u64) -> Result<(), &'static str> {
    use super::{dispatch_browser_event, AppEvent, UiCommand};
    let loopback = browser.current_url().to_owned();
    if !loopback.starts_with("http://127.0.0.1:") {
        return Err("Missing isolated loopback destination for stale Home fixture");
    }
    let peer = browser.active_id();
    let parked = browser
        .pages
        .get(&id)
        .ok_or("Background Home link fixture missing")?;
    let parked_key = (parked.generation, parked.navigation_serial.get());
    if peer == id {
        return Err("Expected the active peer of a background Home");
    }
    // A link clicked just before switching to the peer must not steal focus.
    dispatch_browser_event(
        browser,
        AppEvent::InternalCommand {
            tab_id: id,
            generation: parked_key.0,
            navigation_serial: parked_key.1,
            command: UiCommand::ShowAccounts,
        },
    );
    if browser.active_id() != peer || browser.current_url() != loopback {
        return Err("A queued profile link from the old tab stole focus");
    }
    let index = browser
        .data
        .tabs
        .iter()
        .position(|tab| tab.id == id)
        .ok_or("Stale Home fixture tab missing")?;
    browser.handle(UiCommand::SelectTab {
        index,
        tab_id: Some(id),
    });
    let page = browser
        .pages
        .get(&id)
        .ok_or("Stale Home fixture view missing")?;
    if browser.active_id() != id
        || browser.current_url() != super::NEW_TAB
        || !page.allow_internal_navigation.get()
    {
        return Err("Stale Home fixture does not own active trusted Home");
    }
    let generation = page.generation;
    let serial = page.navigation_serial.get();
    let stale = serial.wrapping_sub(1);
    dispatch_browser_event(
        browser,
        AppEvent::InternalCommand {
            tab_id: id,
            generation,
            navigation_serial: stale,
            command: UiCommand::ShowAppearance,
        },
    );
    if browser.active_id() != id || browser.current_url() != super::NEW_TAB {
        return Err("An appearance link from a replaced Home opened a panel");
    }
    let before = literust_browser::home::script_json(&browser.data.active_home());
    let before_changed = browser.shared_home_changed;
    let value = literust_browser::home::Dashboard {
        title_text: "Synthetic stale save must be ignored".into(),
        ..Default::default()
    };
    if !value.valid() || before == literust_browser::home::script_json(&Some(&value)) {
        return Err("Stale Home fixture save must be valid and distinct");
    }
    dispatch_browser_event(
        browser,
        AppEvent::InternalCommand {
            tab_id: id,
            generation,
            navigation_serial: stale,
            command: UiCommand::SaveHome { value },
        },
    );
    if before != literust_browser::home::script_json(&browser.data.active_home())
        || before_changed != browser.shared_home_changed
    {
        return Err("Stale Home SaveHome command mutated the active dashboard");
    }
    dispatch_browser_event(
        browser,
        AppEvent::InternalCommand {
            tab_id: id,
            generation,
            navigation_serial: stale,
            command: UiCommand::Navigate { value: loopback },
        },
    );
    if browser.active_id() != id
        || browser.current_url() != super::NEW_TAB
        || browser.pages.get(&id).is_none_or(|page| {
            page.generation != generation || page.navigation_serial.get() != serial
        })
    {
        return Err("Stale Home Navigate command changed the current document");
    }
    Ok(())
}

fn alternate_fixture_engine(
    engine: literust_browser::navigation::SearchEngine,
) -> literust_browser::navigation::SearchEngine {
    use literust_browser::navigation::SearchEngine;
    if engine == SearchEngine::Google {
        SearchEngine::Bing
    } else {
        SearchEngine::Google
    }
}

/// Observe real WebView2 home DOM after the command. No synthetic text is
/// submitted: changing DOM field values directly does not send IPC or a query.
fn probe_home_refresh_draft(
    browser: &super::Browser,
    id: u64,
    result: &std::sync::Arc<std::sync::atomic::AtomicI32>,
    seed: bool,
) -> Result<(), &'static str> {
    use std::sync::atomic::Ordering;
    let page = browser
        .pages
        .get(&id)
        .ok_or("Home draft controller missing")?;
    let result = result.clone();
    result.store(-1, Ordering::Relaxed);
    let script = if seed {
        r#"(()=>{
          const e=document.getElementById('home-editor'), t=document.getElementById('home-title'),
            q=document.getElementById('q');
          if(document.readyState!=='complete'||!e||!t||!q||typeof window.canReleaseHome!=='function')return false;
          if(e.hidden)document.getElementById('home-edit-toggle').click();
          t.value='Synthetic unsaved fixture';t.dispatchEvent(new Event('change',{bubbles:true}));
          q.value='synthetic local draft';
          return !e.hidden&&t.value==='Synthetic unsaved fixture'&&q.value==='synthetic local draft'&&!window.canReleaseHome();
        })()"#
        .to_owned()
    } else {
        // Both provider changes must update the visible markup without replacing
        // the document. Google/Bing work in either supported UI language.
        let expected = format!(
            "{} · {}",
            browser.ui_language.pick("Поиск", "Search"),
            browser.data.search_engine.name()
        );
        r#"(()=>{
          const e=document.getElementById('home-editor'),t=document.getElementById('home-title'),
            q=document.getElementById('q');
          return Boolean(e&&!e.hidden&&t?.value==='Synthetic unsaved fixture'&&q?.value==='synthetic local draft'&&window.canReleaseHome?.()===false&&document.querySelector('.search-label')?.textContent===__FIXTURE_SEARCH_LABEL__);
        })()"#
        .replace(
            "__FIXTURE_SEARCH_LABEL__",
            &literust_browser::home::script_json(&expected),
        )
    };
    page.view
        .evaluate_script_with_callback(&script, move |json| {
            let passed = json.trim() == "true";
            result.store(
                if seed {
                    if passed {
                        1
                    } else {
                        0
                    }
                } else if passed {
                    2
                } else {
                    -2
                },
                Ordering::Relaxed,
            );
        })
        .map_err(|_| "Could not probe home draft document")
}

fn test_low_hint(view: &wry::WebView) -> bool {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
    };
    use windows::core::Interface;

    let Ok(core) = view.webview().cast::<ICoreWebView2_19>() else {
        return false;
    };
    let mut level = COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL::default();
    unsafe { core.MemoryUsageTargetLevel(&mut level) }.is_ok()
        && level == COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
}

fn set_fixture_save_destination(
    view: &wry::WebView,
    path: &std::path::Path,
) -> windows::core::Result<()> {
    use webview2_com::{
        Microsoft::Web::WebView2::Win32::{ICoreWebView2_25, COREWEBVIEW2_SAVE_AS_KIND_HTML_ONLY},
        SaveAsUIShowingEventHandler,
    };
    use windows::core::{Interface, HSTRING};

    let name = HSTRING::from(path.as_os_str());
    let core: ICoreWebView2_25 = view.webview().cast()?;
    let callback = SaveAsUIShowingEventHandler::create(Box::new(move |_, event| {
        if let Some(event) = event {
            unsafe {
                event.SetSuppressDefaultDialog(true)?;
                event.SetSaveAsFilePath(&name)?;
                event.SetKind(COREWEBVIEW2_SAVE_AS_KIND_HTML_ONLY)?;
            }
        }
        Ok(())
    }));
    let mut token = 0;
    unsafe { core.add_SaveAsUIShowing(&callback, &mut token) }
}

fn log_runtime_memory(view: &wry::WebView, label: &str, log: &mut std::fs::File) {
    use std::collections::BTreeSet;
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment8;
    use windows::{
        core::Interface,
        Win32::{
            Foundation::CloseHandle,
            System::{
                ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
                Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
            },
        },
    };
    let sample = || -> windows::core::Result<_> {
        unsafe {
            let environment: ICoreWebView2Environment8 = view.environment().cast()?;
            let processes = environment.GetProcessInfos()?;
            let mut count = 0;
            processes.Count(&mut count)?;
            let mut pids = BTreeSet::new();
            for index in 0..count {
                let mut id = 0;
                processes.GetValueAtIndex(index)?.ProcessId(&mut id)?;
                if id > 0 {
                    pids.insert(id as u32);
                }
            }
            let mut sampled = 0;
            let mut bytes = 0usize;
            for &id in &pids {
                let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) else {
                    continue;
                };
                let mut counters = PROCESS_MEMORY_COUNTERS_EX {
                    cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
                    ..Default::default()
                };
                if GetProcessMemoryInfo(
                    handle,
                    std::ptr::from_mut(&mut counters).cast(),
                    counters.cb,
                )
                .is_ok()
                {
                    sampled += 1;
                    bytes = bytes.saturating_add(counters.PrivateUsage);
                }
                let _ = CloseHandle(handle);
            }
            Ok((pids.len(), sampled, bytes))
        }
    };
    if let Ok((pids, sampled, bytes)) = sample() {
        let _ = writeln!(
            log,
            "memory {label}: pids={pids} read={sampled} private_bytes={bytes}"
        );
    } else {
        let _ = writeln!(log, "memory {label}: unavailable");
    }
}

/// Probe the runtime API using one generated, permission-free MV3 extension.
pub fn extensions() -> Result<(), Box<dyn std::error::Error>> {
    use std::{cell::RefCell, fs, path::PathBuf, rc::Rc};
    use webview2_com::{
        BrowserExtensionEnableCompletedHandler, BrowserExtensionRemoveCompletedHandler,
        Microsoft::Web::WebView2::Win32::{ICoreWebView2Profile7, ICoreWebView2_13},
        ProfileAddBrowserExtensionCompletedHandler, ProfileGetBrowserExtensionsCompletedHandler,
    };
    use windows::core::{Interface, BOOL, HSTRING};
    let root = PathBuf::from(
        std::env::var_os("LITERUST_SESSION_TEST_ROOT").ok_or("Missing fixture directory")?,
    );
    if !root.is_absolute() || !root.is_dir() || !super::profile_root().starts_with(&root) {
        return Err("Expected an isolated fixture directory".into());
    }
    let fixture = root.join("extension-probe");
    fs::create_dir(&fixture)?;
    let extension_dir = fixture.join("extension");
    fs::create_dir(&extension_dir)?;
    fs::write(
        extension_dir.join("manifest.json"),
        r#"{"manifest_version":3,"name":"LiteRust API probe","version":"1.0"}"#,
    )?;
    let events = EventLoopBuilder::<TestEvent>::with_user_event().build();
    let window = WindowBuilder::new().with_visible(false).build(&events)?;
    let mut context = WebContext::new(Some(fixture.join("runtime")));
    let view = WebViewBuilder::new_with_web_context(&mut context)
        .with_browser_extensions_enabled(true)
        .build_as_child(&window)?;
    let profile: ICoreWebView2Profile7 = unsafe {
        view.webview()
            .cast::<ICoreWebView2_13>()?
            .Profile()?
            .cast()?
    };
    let added = Rc::new(RefCell::new(None));
    let result = added.clone();
    let install = profile.clone();
    ProfileAddBrowserExtensionCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            install
                .AddBrowserExtension(&HSTRING::from(extension_dir.as_path()), &handler)
                .map_err(Into::into)
        }),
        Box::new(move |status, ext| {
            status?;
            *result.borrow_mut() = ext;
            Ok(())
        }),
    )
    .map_err(|error| format!("Install fixture: {error}"))?;
    let ext = added
        .take()
        .ok_or("Runtime did not return the installed extension")?;
    for enabled in [false, true] {
        let item = ext.clone();
        BrowserExtensionEnableCompletedHandler::wait_for_async_operation(
            Box::new(move |handler| unsafe { item.Enable(enabled, &handler).map_err(Into::into) }),
            Box::new(|status| status),
        )
        .map_err(|error| format!("Enable({enabled}): {error}"))?;
        let mut actual = BOOL::default();
        unsafe { ext.IsEnabled(&mut actual)? };
        if actual.as_bool() != enabled {
            return Err("Runtime reported the wrong enabled state".into());
        }
    }
    let mut raw_id = windows::core::PWSTR::null();
    unsafe {
        ext.Id(&mut raw_id)?;
    }
    let fixture_id = webview2_com::take_pwstr(raw_id);
    BrowserExtensionRemoveCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe { ext.Remove(&handler).map_err(Into::into) }),
        Box::new(|status| status),
    )
    .map_err(|error| format!("Remove fixture: {error}"))?;
    ProfileGetBrowserExtensionsCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            profile.GetBrowserExtensions(&handler).map_err(Into::into)
        }),
        Box::new(move |status, list| {
            status?;
            let mut count = 0;
            let list = list.ok_or_else(windows::core::Error::empty)?;
            unsafe {
                list.Count(&mut count)?;
                for index in 0..count {
                    let mut raw = windows::core::PWSTR::null();
                    list.GetValueAtIndex(index)?.Id(&mut raw)?;
                    if webview2_com::take_pwstr(raw) == fixture_id {
                        return Err(windows::core::Error::new(
                            windows::Win32::Foundation::E_FAIL,
                            "Removed extension still present",
                        ));
                    }
                }
            }
            Ok(())
        }),
    )?;
    fs::write(
        fixture.join("result.txt"),
        "PASS: installed, disabled, enabled and removed the local MV3 fixture",
    )?;
    Ok(())
}
