//! Non-shipping native test. Opens only with explicit opt-in. It neither injects
//! global input nor visits sites. This fixture tests the surface in isolation;
//! it does not claim production toolbar/CDP lifecycle integration.
#[cfg(all(windows, feature = "desktop"))]
#[path = "annotation_layer/startup.rs"]
mod startup;
#[cfg(all(windows, feature = "desktop"))]
#[path = "annotation_layer/surface.rs"]
mod surface;

#[cfg(all(windows, feature = "desktop"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::time::{Duration, Instant};
    use std::{io::Write, rc::Rc};
    use tao::{
        dpi::LogicalSize,
        event::{Event, WindowEvent},
        event_loop::{ControlFlow, EventLoopBuilder},
        platform::{run_return::EventLoopExtRunReturn, windows::WindowExtWindows},
        window::WindowBuilder,
    };
    use windows::Win32::Foundation::HWND;
    use wry::{
        dpi::{LogicalPosition, LogicalSize as WrySize},
        NewWindowResponse, PageLoadEvent, PermissionResponse, Rect, WebContext, WebViewBuilder,
        WebViewExtWindows,
    };
    let args: Vec<_> = std::env::args().skip(1).collect();
    let hosted = match args.as_slice() {
        [s] if s == "--interactive-synthetic-window" => false,
        [s] if s == "--hosted-synthetic-window"
            && std::env::var("GITHUB_ACTIONS").as_deref() == Ok("true")
            && std::env::var("RUNNER_ENVIRONMENT").as_deref() == Ok("github-hosted")
            && std::env::var("RUNNER_OS").as_deref() == Ok("Windows") =>
        {
            true
        }
        _ => return Err("Requires explicit disposable manual or hosted test mode".into()),
    };
    #[derive(Debug)]
    enum Op {
        Ready,
        Begin,
        Click(i32, i32),
        Digit(u8),
    }
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Point {
        x: i32,
        y: i32,
    }
    let mut events = EventLoopBuilder::<Op>::with_user_event().build();
    let proxy = events.create_proxy();
    let window = WindowBuilder::new()
        .with_title("LiteRust #27 · isolated input fixture")
        .with_inner_size(LogicalSize::new(620., 360.))
        .build(&events)?;
    let dir = std::env::temp_dir().join(format!(
        "literust-annotation-fixture-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    std::fs::create_dir(&dir)?;
    let mut context = WebContext::new(Some(dir));
    let initial_html = Rc::new(startup::InitialHtml::default());
    let navigation = initial_html.clone();
    eprintln!("fixture startup: creating WebView2");
    let view = WebViewBuilder::new_with_web_context(&mut context)
        .with_incognito(true)
        .with_html(include_str!("annotation_layer/fixture.html"))
        // Wry invokes NavigateToString for with_html. Its startup navigation
        // callback URI is runtime-specific; authorize exactly the first local
        // app-owned HTML request, never arbitrary/repeated navigation.
        .with_navigation_handler(move |url| {
            let allowed = navigation.allow(&url);
            eprintln!(
                "fixture navigation: {} {}",
                startup::source_kind(&url),
                if allowed { "allowed" } else { "rejected" }
            );
            allowed
        })
        .with_on_page_load_handler(|event, url| {
            eprintln!(
                "fixture document: {} {}",
                if matches!(event, PageLoadEvent::Finished) {
                    "finished"
                } else {
                    "started"
                },
                startup::source_kind(&url)
            );
        })
        .with_permission_handler(|_| PermissionResponse::Deny)
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_bounds(Rect {
            position: LogicalPosition::new(0., 0.).into(),
            size: WrySize::new(620., 360.).into(),
        })
        .with_ipc_handler(move |r| {
            // Do NOT broaden IPC sources with the initial navigation rule.
            if r.uri() != "about:blank" || r.body().len() > 80 {
                eprintln!("fixture IPC: rejected source or size");
                return;
            }
            let op = match r.body().as_str() {
                "dom" => {
                    eprintln!("fixture document: script reached");
                    return;
                }
                "ready" => {
                    eprintln!("fixture document: animation-frame readiness");
                    Op::Ready
                }
                "start" => Op::Begin,
                s if matches!(
                    s.as_bytes(),
                    [b'd', b'i', b'g', b'i', b't', b':', b'0'..=b'9']
                ) =>
                {
                    Op::Digit(s.as_bytes()[6])
                }
                s => match serde_json::from_str::<Point>(s) {
                    Ok(p) if (0..16384).contains(&p.x) && (0..16384).contains(&p.y) => {
                        Op::Click(p.x, p.y)
                    }
                    _ => return,
                },
            };
            let _ = proxy.send_event(op);
        })
        .build_as_child(&window)?;
    eprintln!("fixture startup: WebView2 created");
    let root = HWND(window.hwnd() as _);
    let mut container = HWND::default();
    unsafe {
        view.controller().ParentWindow(&mut container)?;
    }
    let mut ready = false;
    let mut layer = None;
    let mut crossed = false;
    let mut random = [0u8; 4];
    getrandom::getrandom(&mut random).map_err(|_| "fixture challenge unavailable")?;
    let digits = random.map(|n| b'0' + n % 10);
    let challenge = std::str::from_utf8(&digits)?;
    let label =
        format!("LiteRust · LOCAL NOTE\r\n«Книга & <b>»\r\nClick here and type {challenge}.");
    let mut entered = 0usize;
    let mut awaiting_close = false;
    let mut outcome = Err("window closed or deadline passed".into());
    let end = Instant::now() + Duration::from_secs(60);
    events.run_return(|event, _, flow| {
        *flow = ControlFlow::WaitUntil(end);
        if Instant::now() >= end {
            layer = None;
            *flow = ControlFlow::Exit;
            return;
        }
        if layer
            .as_ref()
            .is_some_and(|s: &surface::Surface<'_>| !s.owns_foreground())
        {
            layer = None;
            outcome = Err("page lost foreground/focus; layer dismissed".into());
            *flow = ControlFlow::Exit;
            return;
        }
        match event {
            Event::UserEvent(Op::Ready) if !ready => {
                if !initial_html.admitted() || !view.url().is_ok_and(|url| url == "about:blank") {
                    outcome = Err("fixture ready from an unverified local document".into());
                    *flow = ControlFlow::Exit;
                    return;
                }
                ready = true;
                if hosted {
                    println!("READY {} {}", root.0 as usize, container.0 as usize);
                }
            }
            Event::UserEvent(Op::Begin) if ready && !awaiting_close && layer.is_none() => {
                match surface::Surface::open(&view, root, window.scale_factor(), &label) {
                    Ok(s) => {
                        if hosted {
                            println!("SHOWN {} {} {}", s.handle(), s.initial_focus(), challenge);
                        } else {
                            println!("Native child created. Awaiting real input.");
                        }
                        layer = Some(s);
                    }
                    Err(e) => {
                        outcome = Err(e);
                        *flow = ControlFlow::Exit;
                    }
                }
            }
            Event::UserEvent(Op::Click(x, y)) => {
                if let Some(s) = &layer {
                    if matches!(s.click_crossed(x, y), Ok(true)) {
                        crossed = true;
                        if hosted {
                            println!("CROSSED");
                        }
                    } else {
                        layer = None;
                        outcome = Err("click did not cross the native note into the page".into());
                        *flow = ControlFlow::Exit;
                    }
                }
            }
            Event::UserEvent(Op::Digit(d)) if crossed && layer.is_some() => {
                if digits.get(entered) != Some(&d) {
                    layer = None;
                    outcome = Err("not the digits shown on the native note".into());
                    *flow = ControlFlow::Exit;
                } else {
                    entered += 1;
                    if hosted {
                        println!("DIGIT {entered}");
                    }
                    if entered == digits.len() {
                        outcome = layer.take().expect("checked above").dismiss();
                        if hosted && outcome.is_ok() {
                            awaiting_close = true;
                            outcome =
                                Err("waiting for observer to confirm exposed blue page".into());
                            println!("CLEARED");
                        } else {
                            *flow = ControlFlow::Exit;
                        }
                    }
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if awaiting_close {
                    outcome = Ok(());
                }
                layer = None;
                *flow = ControlFlow::Exit;
            }
            Event::WindowEvent {
                event:
                    WindowEvent::Resized(_)
                    | WindowEvent::ScaleFactorChanged { .. }
                    | WindowEvent::Focused(false),
                ..
            } if layer.is_some() => {
                layer = None;
                outcome = Err("layout changed; layer dismissed".into());
                *flow = ControlFlow::Exit;
            }
            _ => {}
        }
        if hosted && std::io::stdout().flush().is_err() {
            layer = None;
            outcome = Err("observer disconnected".into());
            *flow = ControlFlow::Exit;
        }
    });
    drop(layer);
    outcome?;
    println!("PASS native synthetic fixture: exact foreground WebView focus preserved; trusted click reported beneath native card bounds, four challenge digits reached the page, and the owned child was destroyed.");
    Ok(())
}

#[cfg(not(all(windows, feature = "desktop")))]
fn main() {
    eprintln!(
        "UNVERIFIED: requires real Windows desktop/WebView2 and --interactive-synthetic-window."
    );
    std::process::exit(2);
}
