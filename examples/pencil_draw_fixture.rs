//! Standalone acceptance fixture; no real sites, injected script, production
//! browser wiring, page/profile persistence or inputs to unrelated applications.
#[cfg(all(windows, feature = "desktop"))]
#[path = "annotation_layer/startup.rs"]
mod startup;
#[cfg(all(windows, feature = "desktop"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use literust_browser::{
        pencil_drawing::{Color, Width},
        pencil_surface::{self as surface, Notice, Placement, Surface},
        pencil_surface_ink::Style,
    };
    use std::{
        cell::Cell,
        io::Write,
        rc::Rc,
        time::{Duration, Instant},
    };
    use tao::{
        dpi::LogicalSize,
        event::{Event, WindowEvent},
        event_loop::{ControlFlow, EventLoopBuilder},
        platform::{run_return::EventLoopExtRunReturn, windows::WindowExtWindows},
        window::WindowBuilder,
    };
    use windows::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{IsWindow, IsWindowVisible},
    };
    use wry::{
        dpi::{LogicalPosition, LogicalSize as WSize},
        NewWindowResponse, PermissionResponse, Rect, WebContext, WebViewBuilder, WebViewExtWindows,
    };
    if std::env::args().skip(1).collect::<Vec<_>>() != ["--hosted-synthetic-window"]
        || std::env::var("GITHUB_ACTIONS").as_deref() != Ok("true")
        || std::env::var("RUNNER_ENVIRONMENT").as_deref() != Ok("github-hosted")
        || std::env::var("RUNNER_OS").as_deref() != Ok("Windows")
    {
        return Err("fixture restricted to disposable hosted Windows".into());
    }
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Point {
        x: i32,
        y: i32,
    }
    enum Op {
        Ready,
        Begin,
        Undo,
        Done,
        Dismiss,
        Click(Point),
        Digit(u8),
    }
    let mut events = EventLoopBuilder::<Op>::with_user_event().build();
    let proxy = events.create_proxy();
    let window = WindowBuilder::new()
        .with_title("LiteRust · isolated pencil test")
        .with_inner_size(LogicalSize::new(620., 360.))
        .build(&events)?;
    let dir = std::env::temp_dir().join(format!("literust-pencil-{}", std::process::id()));
    std::fs::create_dir(&dir)?;
    let mut ctx = WebContext::new(Some(dir));
    let init = Rc::new(startup::InitialHtml::default());
    let nav = init.clone();
    eprintln!("pencil startup: creating local WebView2");
    let view = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_incognito(true)
        .with_html(include_str!("pencil_draw/fixture.html"))
        .with_navigation_handler(move |url| {
            let ok = nav.allow(&url);
            eprintln!(
                "pencil document: {} {}",
                startup::source_kind(&url),
                if ok { "allowed" } else { "denied" }
            );
            ok
        })
        .with_permission_handler(|_| PermissionResponse::Deny)
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_bounds(Rect {
            position: LogicalPosition::new(0., 0.).into(),
            size: WSize::new(620., 360.).into(),
        })
        .with_ipc_handler(move |r| {
            if r.uri() != "about:blank" || r.body().len() > 80 {
                return;
            }
            let op = match r.body().as_str() {
                "ready" => Op::Ready,
                "begin" => Op::Begin,
                "undo" => Op::Undo,
                "done" => Op::Done,
                "dismiss" => Op::Dismiss,
                s if matches!(
                    s.as_bytes(),
                    [b'd', b'i', b'g', b'i', b't', b':', b'0'..=b'9']
                ) =>
                {
                    Op::Digit(s.as_bytes()[6])
                }
                s => match serde_json::from_str::<Point>(s) {
                    Ok(p) if (0..16384).contains(&p.x) && (0..16384).contains(&p.y) => Op::Click(p),
                    _ => return,
                },
            };
            let _ = proxy.send_event(op);
        })
        .build_as_child(&window)?;
    let root = HWND(window.hwnd() as _);
    let mut parent = HWND::default();
    unsafe {
        view.controller().ParentWindow(&mut parent)?;
    }
    let mut random = [0u8; 4];
    getrandom::getrandom(&mut random).map_err(|_| "challenge unavailable")?;
    let digits = random.map(|n| b'0' + n % 10);
    let challenge = std::str::from_utf8(&digits)?;
    enum Stage {
        Loading,
        Ready,
        Active,
        Undone,
        Passive,
        Typing(usize),
        Dismiss,
        Reopen,
        Revoke,
        Close,
    }
    let permit = Rc::new(Cell::new(true));
    let mut stage = Stage::Loading;
    let mut layer: Option<Surface> = None;
    let mut previous_revoker: Option<surface::Revoker> = None;
    let mut outcome: Result<(), Box<dyn std::error::Error>> =
        Err("pencil fixture ended before completion".into());
    let end = Instant::now() + Duration::from_secs(100);
    events.run_return(|event, _, flow| {
        *flow = ControlFlow::WaitUntil(end);
        if Instant::now() >= end {
            outcome = Err("pencil fixture deadline".into());
            *flow = ControlFlow::Exit;
            return;
        }
        if layer.as_ref().is_some_and(|s| !s.current()) {
            outcome = Err("pencil foreground owner or focus changed".into());
            *flow = ControlFlow::Exit;
            return;
        }
        let res: Result<(), Box<dyn std::error::Error>> = (|| {
            match event {
                Event::UserEvent(op) => match (&stage, op) {
                    (Stage::Loading, Op::Ready)
                        if init.admitted() && view.url().is_ok_and(|s| s == "about:blank") =>
                    {
                        stage = Stage::Ready;
                        println!("READY {} {}", root.0 as usize, parent.0 as usize);
                    }
                    (Stage::Ready | Stage::Reopen, Op::Begin) => {
                        let second = matches!(stage, Stage::Reopen);
                        let px = |n: f64| (n * window.scale_factor()).round() as i32;
                        let place = Placement {
                            x: px(24.),
                            y: px(64.),
                            width: px(320.),
                            height: px(144.),
                        };
                        let viewport = surface::observe_viewport(&view, root, place, 0, 0)?;
                        let local = init.clone();
                        let admitted = permit.clone();
                        let s = Surface::open(
                            &view,
                            None,
                            root,
                            place,
                            viewport,
                            Style {
                                color: Color::Amber,
                                width: Width::Thick,
                            },
                            Rc::new(move || local.admitted() && admitted.get()),
                            Rc::new(|n| match n {
                                Notice::Stroke { count, points } => {
                                    println!("STROKE {count} {points}")
                                }
                                Notice::Cancelled { count } => println!("CANCEL {count}"),
                                Notice::Revoked => {}
                            }),
                        )?;
                        let focus = s.current_focus().ok_or("native focus unavailable")?.0 as usize;
                        if s.stroke_count() != Some(0) {
                            return Err("new surface did not start empty".into());
                        }
                        if second {
                            previous_revoker
                                .take()
                                .ok_or("missing prior weak token")?
                                .revoke();
                            if !s.current() || s.stroke_count() != Some(0) {
                                return Err("prior revoker affected fresh child".into());
                            }
                            println!("REOPENED {} {}", s.handle().0 as usize, focus);
                            stage = Stage::Revoke;
                        } else {
                            println!("SHOWN {} {} {}", s.handle().0 as usize, focus, challenge);
                            stage = Stage::Active;
                        }
                        layer = Some(s);
                    }
                    (Stage::Active, Op::Undo) => {
                        let s = layer.as_ref().ok_or("missing pencil")?;
                        if s.stroke_count() != Some(2) || !s.undo()? || s.stroke_count() != Some(1)
                        {
                            return Err("expected two strokes before Undo and one after".into());
                        }
                        stage = Stage::Undone;
                        println!("UNDO 1");
                    }
                    (Stage::Undone, Op::Done) => {
                        let s = layer.as_ref().ok_or("missing pencil")?;
                        s.done()?;
                        let paths = s.completed()?;
                        if paths.len() != 1
                            || paths[0].points().len() < 3
                            || paths[0].style().color != Color::Amber
                            || paths[0].style().width != Width::Thick
                        {
                            return Err("unexpected passive ink".into());
                        }
                        stage = Stage::Passive;
                        println!("DONE 1");
                    }
                    (Stage::Passive, Op::Click(p))
                        if layer.as_ref().is_some_and(|s| s.crossed(p.x, p.y)) =>
                    {
                        stage = Stage::Typing(0);
                        println!("CROSSED");
                    }
                    (Stage::Typing(i), Op::Digit(d)) if digits.get(*i) == Some(&d) => {
                        let n = *i + 1;
                        println!("DIGIT {n}");
                        stage = if n == 4 {
                            Stage::Dismiss
                        } else {
                            Stage::Typing(n)
                        };
                    }
                    (Stage::Dismiss, Op::Dismiss) => {
                        let s = layer.take().ok_or("missing pencil")?;
                        previous_revoker = Some(s.revoker());
                        s.dismiss()?;
                        stage = Stage::Reopen;
                        println!("CLEARED");
                    }
                    (Stage::Revoke, Op::Dismiss) => {
                        let s = layer.take().ok_or("missing second pencil")?;
                        if s.stroke_count() != Some(1) {
                            return Err("second native stroke missing".into());
                        }
                        let h = s.handle();
                        let revoke = s.revoker();
                        permit.set(false);
                        revoke.revoke();
                        if !unsafe { IsWindow(Some(h)).as_bool() }
                            || unsafe { IsWindowVisible(h).as_bool() }
                        {
                            return Err("revoked child did not hide synchronously".into());
                        }
                        permit.set(true);
                        if s.current() || s.completed().is_ok() || s.undo().is_ok() {
                            return Err("revoked owner resurrected".into());
                        }
                        s.dismiss()?;
                        // The old weak token cannot affect another instance.
                        revoke.revoke();
                        stage = Stage::Close;
                        println!("REVOKED");
                    }
                    _ => return Err("out-of-order or leaked page input".into()),
                },
                Event::WindowEvent {
                    event: WindowEvent::CloseRequested,
                    ..
                } => {
                    if matches!(stage, Stage::Close) {
                        outcome = Ok(())
                    }
                    *flow = ControlFlow::Exit;
                }
                Event::WindowEvent {
                    event:
                        WindowEvent::Resized(_)
                        | WindowEvent::ScaleFactorChanged { .. }
                        | WindowEvent::Focused(false),
                    ..
                } if layer.is_some() => return Err("pencil layout or foreground changed".into()),
                _ => {}
            }
            std::io::stdout().flush()?;
            Ok(())
        })();
        if let Err(e) = res {
            outcome = Err(e);
            *flow = ControlFlow::Exit;
        }
    });
    drop(layer);
    outcome?;
    println!("PASS standalone native pencil");
    Ok(())
}
#[cfg(not(all(windows, feature = "desktop")))]
fn main() {
    eprintln!("UNVERIFIED: needs hosted Windows with real WebView2");
    std::process::exit(2);
}
